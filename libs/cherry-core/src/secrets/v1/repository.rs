// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets repository: encrypted writes, decryption reads, and in-place
//! re-encryption, all admin-scoped by the caller's transaction. Secrets is a
//! leaf dependency of the domains — it never joins their tables; the domains
//! resolve their own secret ids and delegate here. The boundary is models:
//! models in, models out. The repository owns the pool and the encryption
//! key; services begin their scoped transactions through the
//! [`SecretsRepository::pool`] getter.

use sea_query::{Alias, BinOper, Expr, ExprTrait, Func, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use secrecy::ExposeSecret;
use sqlx::{AssertSqlSafe, PgPool, postgres::PgTransaction};

use crate::secrets::v1::error::SecretsError;
use crate::secrets::v1::model::Secret;
use crate::secrets::v1::schema::{self, SECRETS_COLUMNS, SecretId, SecretValue, Secrets};

/// The repository's result channel: the secrets domain's error.
type Result<T> = std::result::Result<T, SecretsError>;

/// The secrets domain repository.
#[derive(Clone)]
pub struct SecretsRepository {
    pool: PgPool,
    encryption_key: SecretValue,
}

impl SecretsRepository {
    /// Connect the repository to the app database, owning the encryption key.
    pub(crate) fn new(pool: PgPool, encryption_key: SecretValue) -> Self {
        Self {
            pool,
            encryption_key,
        }
    }

    /// The app database pool (services begin their scoped transactions from
    /// it).
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Insert a secret, or re-encrypt it in place when the id already exists
    /// (admin scope). The id is explicit so the value keeps a stable
    /// reference.
    pub async fn upsert(&self, tx: &mut PgTransaction<'_>, secret: &Secret) -> Result<()> {
        let (sql, values) = Query::insert()
            .into_table(Secrets::Table)
            .columns(SECRETS_COLUMNS)
            .values_panic([
                Expr::val(secret.id.as_uuid()),
                Expr::val(secret.name.as_str()),
                Expr::from(Func::cust("pgp_sym_encrypt").args([
                    Expr::val(secret.value.expose_secret()),
                    Expr::val(self.encryption_key.expose_secret()),
                ])),
            ])
            .on_conflict(
                OnConflict::column(Secrets::Id)
                    .update_columns([Secrets::Name, Secrets::EncryptedValue])
                    .to_owned(),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Decrypt a secret by id, returning the stored metadata and the plaintext
    /// wrapped in a [`SecretValue`] on the model.
    pub async fn decrypt_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        id: SecretId,
    ) -> Result<Option<Secret>> {
        let (sql, values) = Query::select()
            .column((Secrets::Table, Secrets::Id))
            .column((Secrets::Table, Secrets::Name))
            .column((Secrets::Table, Secrets::CreatedAt))
            .column((Secrets::Table, Secrets::UpdatedAt))
            .expr_as(
                decrypt_expr(
                    self.encryption_key.expose_secret(),
                    (Secrets::Table, Secrets::EncryptedValue),
                ),
                Alias::new("value"),
            )
            .from(Secrets::Table)
            .and_where(Expr::col(Secrets::Id).binary(BinOper::Equal, Expr::val(id.as_uuid())))
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::Secret, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// Re-encrypt a secret's value in place (admin scope). The audit
    /// trigger fills `updated_at` / `updated_by`; a missing secret surfaces
    /// as a loud [`sqlx::Error::RowNotFound`].
    pub async fn update_value(
        &self,
        tx: &mut PgTransaction<'_>,
        id: SecretId,
        value: SecretValue,
    ) -> Result<()> {
        let (sql, values) = crate::db::update(
            Secrets::Table,
            vec![(
                Secrets::EncryptedValue,
                Expr::from(Func::cust("pgp_sym_encrypt").args([
                    Expr::val(value.expose_secret()),
                    Expr::val(self.encryption_key.expose_secret()),
                ])),
            )],
            Expr::col(Secrets::Id).binary(BinOper::Equal, Expr::val(id.as_uuid())),
        );

        let result = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        if result.rows_affected() == 0 {
            return Err(sqlx::Error::RowNotFound.into());
        }

        Ok(())
    }
}

/// `CAST(pgp_sym_decrypt(<column>, $key) AS text)`.
fn decrypt_expr(encryption_key: &str, column: (Secrets, Secrets)) -> Expr {
    Expr::from(Func::cast_as(
        Expr::from(
            Func::cust("pgp_sym_decrypt").args([Expr::col(column), Expr::val(encryption_key)]),
        ),
        Alias::new("text"),
    ))
}
