// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases service: registration, resolution, and connection. Each method
//! operates with-or-accepts a scoped transaction; `register` and `connection`
//! compose the secrets service (the cross-cutting import) on the **same**
//! transaction — an org read or upsert with an admin-scoped dip into the
//! secrets store, one commit. A database definition is org-scoped and re-used
//! by views — there is no default database, and no app binding.

use cherry_render::Dialect;
use std::sync::Arc;
use time::OffsetDateTime;

use crate::OrgId;
use crate::databases::v1::error::DatabasesError;
use crate::databases::v1::model::{Connection, Database};
use crate::databases::v1::repository::DatabasesRepository;
use crate::databases::v1::schema::{ConnectionUrl, DatabaseId, Name, Schema};
use crate::db::{Actor, OrgTx, ScopedTx, Tx};
use crate::pagination::{Page, Pagination};
use crate::secrets::{Name as SecretName, SecretId, SecretsService};

/// The label under which a database's connection URL is stored.
const DATABASE_URL_NAME: &str = "database_url";

/// The databases domain service.
pub struct DatabasesService {
    repository: DatabasesRepository,
    secrets: Arc<SecretsService>,
}

impl DatabasesService {
    /// Build the service over its repository (which owns the pool) and the
    /// secrets service (the encryption owner).
    pub(crate) fn new(repository: DatabasesRepository, secrets: Arc<SecretsService>) -> Arc<Self> {
        Arc::new(Self {
            repository,
            secrets,
        })
    }

    /// Register (or update, by name) a database definition for the org: the
    /// URL is encrypted into the secrets store and the definition upserted to
    /// reference it. Registering an existing name re-encrypts the current
    /// secret in place (so its id — and any views referencing it — stay
    /// stable) instead of churning a new row. Changing `schema` or `dialect`
    /// is rejected (`HasRenderedViews`) once any view bound to the database
    /// has a rendered layout.
    ///
    /// One org-born transaction carries the whole flow: the definition row is
    /// org-scoped (RLS contains the read + upsert), and the secret ops are an
    /// admin-scoped dip on the same transaction — a fresh secret is visible to
    /// the upsert's `secret_id` FK check without ordering or a second
    /// connection. One commit.
    #[expect(
        clippy::too_many_arguments,
        reason = "request actor plus routing/resource identifiers mirror the scoped call"
    )]
    pub async fn register(
        &self,
        tx: Option<&mut ScopedTx<'_>>,
        actor: Actor,
        org_id: OrgId,
        name: Name,
        url: ConnectionUrl,
        schema: Schema,
        dialect: Dialect,
    ) -> Result<Database, DatabasesError> {
        // Org-born: RLS contains the read and the upsert to the org's rows.
        let mut tx = Tx::scoped(self.repository.pool(), org_id, actor, tx).await?;

        let existing = self
            .repository
            .find_by_name(tx.inner().await?, &name)
            .await?;

        if let Some(existing) = &existing
            && definition_changed(existing, Some(&schema), Some(dialect))
            && self
                .repository
                .has_rendered_views(tx.inner().await?, org_id, existing.id)
                .await?
        {
            return Err(DatabasesError::HasRenderedViews(existing.id));
        }

        // Admin-scoped dip: store a new secret, or re-encrypt the existing one
        // in place.
        let secret_id = {
            let mut admin = tx.as_admin();

            match existing.as_ref() {
                Some(database) => {
                    self.secrets
                        .update_value(Some(&mut admin), actor, database.secret_id, url.into())
                        .await?;

                    database.secret_id
                }

                None => {
                    let name: SecretName = DATABASE_URL_NAME
                        .try_into()
                        .map_err(|error| DatabasesError::Error(Box::new(error)))?;

                    self.secrets
                        .store(Some(&mut admin), actor, SecretId::new(), name, url.into())
                        .await?
                }
            }
        };

        // A re-registration keeps the existing definition's id — views
        // reference `databases.id`, and the upsert updates the row in place.
        let mut database = Database::new(org_id, name, schema, dialect, secret_id);

        if let Some(existing) = existing {
            database.id = existing.id;
        }

        let database = self.repository.upsert(tx.inner().await?, &database).await?;

        tx.commit().await?;

        Ok(database)
    }

    /// Resolve a database definition by name within the org.
    pub async fn by_name(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        name: &Name,
    ) -> Result<Option<Database>, DatabasesError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let database = self
            .repository
            .find_by_name(tx.inner().await?, name)
            .await?;

        tx.commit().await?;

        Ok(database)
    }

    /// The connection a render needs for a database definition: the dialect,
    /// the decrypted URL, and the schema. The definition row is the org's (read
    /// RLS-contained on the transaction's org scope); the plaintext URL comes
    /// from the admin-only secrets store, via an admin-scoped dip.
    pub async fn connection(
        &self,
        tx: &mut ScopedTx<'_>,
        actor: Actor,
        org_id: OrgId,
        database_id: DatabaseId,
    ) -> Result<Connection, DatabasesError> {
        let database = self
            .repository
            .find_by_id(tx.inner().await?, org_id, database_id)
            .await?
            .ok_or(DatabasesError::NotFound)?;

        let secret = {
            let mut admin = tx.as_admin();

            self.secrets
                .decrypt_by_id(Some(&mut admin), actor, database.secret_id)
                .await?
                .ok_or(DatabasesError::NotFound)?
        };

        Ok(Connection {
            dialect: database.dialect,
            url: secret.value,
            schema: database.schema,
        })
    }

    /// The org's registered database definitions, newest first (org scope).
    pub async fn list(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        pagination: Pagination<DatabaseId>,
    ) -> Result<Page<Database>, DatabasesError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let databases = self.repository.list(tx.inner().await?, &pagination).await?;
        tx.commit().await?;

        Ok(databases)
    }

    /// A database definition by id (org scope).
    pub async fn get(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        database_id: DatabaseId,
    ) -> Result<Option<Database>, DatabasesError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        let database = self
            .repository
            .find_by_id(tx.inner().await?, org_id, database_id)
            .await?;

        tx.commit().await?;

        Ok(database)
    }

    /// Update a database definition's mutable fields; `None` leaves a field
    /// unchanged. The URL, when present, is re-encrypted into the existing
    /// secret (so `secret_id` — and any views referencing the definition — stay
    /// stable) and the row updated in place. A missing definition is
    /// `NotFound`; a name already taken is `NameConflict`; changing `schema`
    /// or `dialect` after a view has a rendered layout is `HasRenderedViews`.
    #[expect(
        clippy::too_many_arguments,
        reason = "the optional fields mirror the database's mutable columns"
    )]
    pub async fn update(
        &self,
        tx: Option<&mut ScopedTx<'_>>,
        actor: Actor,
        org_id: OrgId,
        database_id: DatabaseId,
        name: Option<Name>,
        url: Option<ConnectionUrl>,
        schema: Option<Schema>,
        dialect: Option<Dialect>,
    ) -> Result<Database, DatabasesError> {
        let mut tx = Tx::scoped(self.repository.pool(), org_id, actor, tx).await?;

        let existing = self
            .repository
            .find_by_id(tx.inner().await?, org_id, database_id)
            .await?
            .ok_or(DatabasesError::NotFound)?;

        if definition_changed(&existing, schema.as_ref(), dialect)
            && self
                .repository
                .has_rendered_views(tx.inner().await?, org_id, database_id)
                .await?
        {
            return Err(DatabasesError::HasRenderedViews(database_id));
        }

        if let Some(url) = url {
            let mut admin = tx.as_admin();

            self.secrets
                .update_value(Some(&mut admin), actor, existing.secret_id, url.into())
                .await?;
        }

        let database = Database {
            org_id: existing.org_id,
            id: existing.id,
            name: name.unwrap_or(existing.name),
            schema: schema.unwrap_or(existing.schema),
            dialect: dialect.unwrap_or(existing.dialect),
            secret_id: existing.secret_id,
            created_at: existing.created_at,
            updated_at: OffsetDateTime::now_utc(),
        };

        let database = self
            .repository
            .update(tx.inner().await?, org_id, &database)
            .await?;

        tx.commit().await?;

        Ok(database)
    }

    /// Soft-delete a database definition. A missing definition is `NotFound`;
    /// live views referencing it block the delete (`HasViews`).
    pub async fn delete(
        &self,
        tx: Option<&mut OrgTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        database_id: DatabaseId,
    ) -> Result<(), DatabasesError> {
        let mut tx = Tx::org(self.repository.pool(), org_id, actor, tx).await?;

        self.repository
            .delete(tx.inner().await?, org_id, database_id)
            .await?;

        tx.commit().await?;

        Ok(())
    }
}

/// Whether a registration or update would change the persisted schema or
/// dialect. Omitted fields are not changes.
fn definition_changed(
    existing: &Database,
    schema: Option<&Schema>,
    dialect: Option<Dialect>,
) -> bool {
    schema.is_some_and(|schema| schema != &existing.schema)
        || dialect.is_some_and(|dialect| dialect != existing.dialect)
}
