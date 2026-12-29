// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases repository: the `vw_databases` view's data access. The boundary
//! is models: models in, models out. The repository owns the pool; services
//! begin their scoped transactions through the
//! [`DatabasesRepository::pool`] getter.

use sea_query::{BinOper, Expr, ExprTrait, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::AssertSqlSafe;
use sqlx::PgPool;
use sqlx::postgres::PgTransaction;
use uuid::Uuid;

use crate::OrgId;
use crate::databases::v1::error::DatabasesError;
use crate::databases::v1::model::Database;
use crate::databases::v1::schema::{self, DATABASES_COLUMNS, DatabaseId, Databases, Name};
use crate::pagination::{Cursor, Page, Pagination};
use crate::views::v1::schema::{ViewLayouts, Views};

/// The repository's result channel: the databases domain's error.
type Result<T> = std::result::Result<T, DatabasesError>;

/// The databases domain repository.
#[derive(Clone)]
pub struct DatabasesRepository {
    pool: PgPool,
}

impl DatabasesRepository {
    /// Connect the repository to the app database.
    pub(crate) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The app database pool (services begin their scoped transactions from
    /// it).
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Upsert a database definition by name, returning the persisted row
    /// (fetched back in the same transaction). The model carries the org,
    /// id, name, schema, dialect, and the secret pin (`secret_id`).
    pub async fn upsert(
        &self,
        tx: &mut PgTransaction<'_>,
        database: &Database,
    ) -> Result<Database> {
        if self
            .find_by_id(tx, database.org_id, database.id)
            .await?
            .is_some()
        {
            return self.update(tx, database.org_id, database).await;
        }

        let dialect = database.dialect.to_string();

        let (sql, values) = Query::insert()
            .into_table(Databases::Table)
            .columns([
                Databases::OrgId,
                Databases::Id,
                Databases::Name,
                Databases::Schema,
                Databases::Dialect,
                Databases::SecretId,
            ])
            .values_panic([
                database.org_id.as_uuid().into(),
                database.id.as_uuid().into(),
                database.name.as_str().into(),
                database.schema.as_str().into(),
                dialect.into(),
                database.secret_id.as_uuid().into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(DatabasesError::from_write(err));
        }

        self.find_by_id(tx, database.org_id, database.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(DatabasesError::from)
    }

    /// Find a database definition by id within an org. The explicit org
    /// filter is the admin seam: `connection` runs admin-scoped (the plaintext
    /// URL comes from the admin-only secrets store), where RLS cannot narrow.
    pub async fn find_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        database_id: DatabaseId,
    ) -> Result<Option<Database>> {
        let (sql, values) = Query::select()
            .columns(DATABASES_COLUMNS)
            .from(Databases::Table)
            .and_where(
                Expr::col(Databases::OrgId).binary(BinOper::Equal, Expr::val(org_id.as_uuid())),
            )
            .and_where(
                Expr::col(Databases::Id).binary(BinOper::Equal, Expr::val(database_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::Database, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// Find a database definition by its name (the registration handle).
    /// Containment is RLS (the scoped transaction): an org-scoped tx returns
    /// only the org's definition.
    pub async fn find_by_name(
        &self,
        tx: &mut PgTransaction<'_>,
        name: &Name,
    ) -> Result<Option<Database>> {
        let (sql, values) = Query::select()
            .columns(DATABASES_COLUMNS)
            .from(Databases::Table)
            .and_where(Expr::col(Databases::Name).binary(BinOper::Equal, Expr::val(name.as_str())))
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::Database, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// The registered database definitions, newest first, keyset-paginated.
    /// Containment is RLS (the scoped transaction): an org-scoped tx returns
    /// only the org's definitions.
    pub async fn list(
        &self,
        tx: &mut PgTransaction<'_>,
        pagination: &Pagination<DatabaseId>,
    ) -> Result<Page<Database>> {
        let mut query = Query::select();

        query.columns(DATABASES_COLUMNS).from(Databases::Table);

        if let Some(after) = pagination.after() {
            query.and_where(
                Expr::col(Databases::Id).binary(BinOper::SmallerThan, Expr::val(after.as_uuid())),
            );
        }

        let (sql, values) = query
            .order_by(Databases::Id, Order::Desc)
            .limit(pagination.fetch_limit())
            .build_sqlx(PostgresQueryBuilder);

        let databases: Vec<Database> =
            sqlx::query_as_with::<_, schema::Database, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **tx)
                .await?
                .into_iter()
                .map(Into::into)
                .collect();

        Ok(Page::from_overfetch(
            databases,
            pagination.limit(),
            |database| Cursor::encode(&database.id),
        )?)
    }

    /// Whether any live view bound to the database has a rendered layout.
    /// Layouts were generated against the database's schema and dialect, so
    /// their presence locks those fields in the service.
    pub async fn has_rendered_views(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        database_id: DatabaseId,
    ) -> Result<bool> {
        let (sql, values) = Query::select()
            .column((Views::Table, Views::Id))
            .from(Views::Table)
            .inner_join(
                ViewLayouts::Table,
                Expr::col((Views::Table, Views::Id))
                    .equals((ViewLayouts::Table, ViewLayouts::ViewId)),
            )
            .and_where(
                Expr::col((Views::Table, Views::OrgId))
                    .binary(BinOper::Equal, Expr::val(org_id.as_uuid())),
            )
            .and_where(
                Expr::col((Views::Table, Views::DatabaseId))
                    .binary(BinOper::Equal, Expr::val(database_id.as_uuid())),
            )
            .and_where(
                Expr::col((ViewLayouts::Table, ViewLayouts::OrgId))
                    .binary(BinOper::Equal, Expr::val(org_id.as_uuid())),
            )
            .limit(1)
            .build_sqlx(PostgresQueryBuilder);

        let found: Option<Uuid> = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_optional(&mut **tx)
            .await?;

        Ok(found.is_some())
    }

    /// Update a definition in place by id, returning the persisted row. A
    /// missing definition is `NotFound`; a duplicate name is `NameConflict`.
    pub async fn update(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        database: &Database,
    ) -> Result<Database> {
        let (sql, values) = crate::db::update(
            Databases::Table,
            vec![
                (Databases::Name, Expr::val(database.name.as_str())),
                (Databases::Schema, Expr::val(database.schema.as_str())),
                (Databases::Dialect, Expr::val(database.dialect.to_string())),
                (Databases::SecretId, Expr::val(database.secret_id.as_uuid())),
            ],
            Expr::col(Databases::Id)
                .binary(BinOper::Equal, Expr::val(database.id.as_uuid()))
                .and(
                    Expr::col(Databases::OrgId).binary(BinOper::Equal, Expr::val(org_id.as_uuid())),
                ),
        );

        let result = match sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            Ok(result) => result,
            Err(err) => return Err(DatabasesError::from_write(err)),
        };

        if result.rows_affected() == 0 {
            return Err(DatabasesError::NotFound);
        }

        self.find_by_id(tx, org_id, database.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(DatabasesError::from)
    }

    /// Soft-delete a definition; the guard rejects it while live views
    /// reference it.
    pub async fn delete(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        database_id: DatabaseId,
    ) -> Result<()> {
        if self.find_by_id(tx, org_id, database_id).await?.is_none() {
            return Err(DatabasesError::NotFound);
        }

        let (sql, values) = Query::delete()
            .from_table(Databases::Table)
            .and_where(
                Expr::col(Databases::Id).binary(BinOper::Equal, Expr::val(database_id.as_uuid())),
            )
            .and_where(
                Expr::col(Databases::OrgId).binary(BinOper::Equal, Expr::val(org_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(DatabasesError::from_delete(err));
        }

        Ok(())
    }
}
