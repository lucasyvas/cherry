// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Models repository: the `vw_models` view's data access. The boundary is
//! models: models in, models out. The repository owns the pool; services begin
//! their scoped transactions through the [`ModelsRepository::pool`] getter.

use sea_query::{BinOper, Expr, ExprTrait, OnConflict, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, postgres::PgTransaction};

use crate::OrgId;
use crate::models::v1::error::ModelsError;
use crate::models::v1::model::Model;
use crate::models::v1::schema::{self, MODELS_COLUMNS, ModelId, Models};
use crate::pagination::{Cursor, Page, Pagination};

/// The repository's result channel: the models domain's error.
type Result<T> = std::result::Result<T, ModelsError>;

/// The models domain repository.
#[derive(Clone)]
pub struct ModelsRepository {
    pool: PgPool,
}

impl ModelsRepository {
    /// Connect the repository to the app database.
    pub(crate) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The app database pool (services begin their scoped transactions from
    /// it).
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Find a model by id within an org, in the caller's scope.
    pub async fn find_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        id: ModelId,
    ) -> Result<Option<Model>> {
        let (sql, values) = Query::select()
            .columns(MODELS_COLUMNS)
            .from(Models::Table)
            .and_where(Expr::col(Models::OrgId).binary(BinOper::Equal, Expr::val(org_id.as_uuid())))
            .and_where(Expr::col(Models::Id).binary(BinOper::Equal, Expr::val(id.as_uuid())))
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::Model, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// Insert a model, or update its provider binding in place when the id
    /// already exists (org scope).
    pub async fn upsert(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        model: &Model,
    ) -> Result<()> {
        let (sql, values) = Query::insert()
            .into_table(Models::Table)
            .columns([
                Models::OrgId,
                Models::Id,
                Models::Model,
                Models::OpenAiUrl,
                Models::OpenAiKey,
            ])
            .values_panic([
                Expr::val(org_id.as_uuid()),
                Expr::val(model.id.as_uuid()),
                Expr::val(model.model.as_str()),
                Expr::val(model.open_ai_url.as_str()),
                Expr::val(model.open_ai_key.as_uuid()),
            ])
            .on_conflict(
                OnConflict::column(Models::Id)
                    .update_columns([Models::Model, Models::OpenAiUrl, Models::OpenAiKey])
                    .to_owned(),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// The org's models, newest first, keyset-paginated.
    pub async fn list(
        &self,
        tx: &mut PgTransaction<'_>,
        pagination: &Pagination<ModelId>,
    ) -> Result<Page<Model>> {
        let mut query = Query::select();

        query.columns(MODELS_COLUMNS).from(Models::Table);

        if let Some(after) = pagination.after() {
            query.and_where(
                Expr::col(Models::Id).binary(BinOper::SmallerThan, Expr::val(after.as_uuid())),
            );
        }

        let (sql, values) = query
            .order_by(Models::Id, Order::Desc)
            .limit(pagination.fetch_limit())
            .build_sqlx(PostgresQueryBuilder);

        let models: Vec<Model> =
            sqlx::query_as_with::<_, schema::Model, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **tx)
                .await?
                .into_iter()
                .map(Into::into)
                .collect();

        Ok(Page::from_overfetch(models, pagination.limit(), |model| {
            Cursor::encode(&model.id)
        })?)
    }

    /// Soft-delete a model; the guard rejects it while a live app binds it.
    pub async fn delete(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        id: ModelId,
    ) -> Result<()> {
        if self.find_by_id(tx, org_id, id).await?.is_none() {
            return Err(ModelsError::NotFound);
        }

        let (sql, values) = Query::delete()
            .from_table(Models::Table)
            .and_where(Expr::col(Models::Id).binary(BinOper::Equal, Expr::val(id.as_uuid())))
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(ModelsError::from_delete(err));
        }

        Ok(())
    }
}
