// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Apps repository: data access for `vw_apps`. Row containment is RLS, so the
//! repository does not filter by `org_id`; `org_id` appears only as data on
//! inserts.

use sea_query::{BinOper, Expr, ExprTrait, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, postgres::PgTransaction};

use crate::apps::v1::error::AppsError;
use crate::apps::v1::model::App;
use crate::apps::v1::schema::{self, APPS_COLUMNS, APPS_INSERT_COLUMNS, AppId, Apps, Name};
use crate::pagination::{Cursor, Page, Pagination};

/// The repository's result channel: the apps domain's error.
type Result<T> = std::result::Result<T, AppsError>;

/// The apps domain repository.
#[derive(Clone)]
pub struct AppsRepository {
    pool: PgPool,
}

impl AppsRepository {
    /// Connect to the app database.
    pub(crate) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The app database pool.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Insert an app, returning the persisted row. A missing catalogue is
    /// `ComponentsNotFound`.
    pub async fn insert(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: crate::OrgId,
        app: &App,
    ) -> Result<App> {
        let (sql, values) = Query::insert()
            .into_table(Apps::Table)
            .columns(APPS_INSERT_COLUMNS)
            .values_panic([
                org_id.as_uuid().into(),
                app.id.as_uuid().into(),
                app.name.as_str().into(),
                app.components_id.as_uuid().into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(AppsError::from((err, app.components_id)));
        }

        self.find_by_id(tx, app.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(AppsError::from)
    }

    /// Find an app by id.
    pub async fn find_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        app_id: AppId,
    ) -> Result<Option<App>> {
        let (sql, values) = Query::select()
            .columns(APPS_COLUMNS)
            .from(Apps::Table)
            .and_where(Expr::col(Apps::Id).binary(BinOper::Equal, Expr::val(app_id.as_uuid())))
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::App, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// Find an app by unique name in the current org.
    pub async fn find_by_name(
        &self,
        tx: &mut PgTransaction<'_>,
        name: &Name,
    ) -> Result<Option<App>> {
        let (sql, values) = Query::select()
            .columns(APPS_COLUMNS)
            .from(Apps::Table)
            .and_where(Expr::col(Apps::Name).binary(BinOper::Equal, Expr::val(name.as_str())))
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::App, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// List apps, newest first, keyset-paginated.
    pub async fn list(
        &self,
        tx: &mut PgTransaction<'_>,
        pagination: &Pagination<AppId>,
    ) -> Result<Page<App>> {
        let mut query = Query::select();
        query.columns(APPS_COLUMNS).from(Apps::Table);

        if let Some(after) = pagination.after() {
            query.and_where(
                Expr::col(Apps::Id).binary(BinOper::SmallerThan, Expr::val(after.as_uuid())),
            );
        }

        let (sql, values) = query
            .order_by(Apps::Id, Order::Desc)
            .limit(pagination.fetch_limit())
            .build_sqlx(PostgresQueryBuilder);

        let apps: Vec<App> =
            sqlx::query_as_with::<_, schema::App, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **tx)
                .await?
                .into_iter()
                .map(Into::into)
                .collect();

        Ok(Page::from_overfetch(apps, pagination.limit(), |app| {
            Cursor::encode(&app.id)
        })?)
    }

    /// Persist an app's mutable fields (`name`, `model_id`) in place, returning
    /// the persisted row. A missing app is `AppNotFound`; a missing model is
    /// `ModelNotFound`.
    pub async fn update(&self, tx: &mut PgTransaction<'_>, app: &App) -> Result<App> {
        let (sql, values) = crate::db::update(
            Apps::Table,
            vec![
                (Apps::Name, Expr::val(app.name.as_str())),
                (
                    Apps::ModelId,
                    Expr::val(app.model_id.map(|model_id| model_id.as_uuid())),
                ),
            ],
            Expr::col(Apps::Id).binary(BinOper::Equal, Expr::val(app.id.as_uuid())),
        );

        let result = match sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            Ok(result) => result,

            Err(err) => {
                return Err(match app.model_id {
                    Some(model_id) => AppsError::from((err, model_id)),
                    None => AppsError::from(err),
                });
            }
        };

        if result.rows_affected() == 0 {
            return Err(AppsError::AppNotFound(app.id));
        }

        self.find_by_id(tx, app.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(AppsError::from)
    }

    /// Soft-delete an app; the guard rejects it while it owns live views.
    pub async fn delete(&self, tx: &mut PgTransaction<'_>, app_id: AppId) -> Result<()> {
        if self.find_by_id(tx, app_id).await?.is_none() {
            return Err(AppsError::AppNotFound(app_id));
        }

        let (sql, values) = Query::delete()
            .from_table(Apps::Table)
            .and_where(Expr::col(Apps::Id).binary(BinOper::Equal, Expr::val(app_id.as_uuid())))
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(AppsError::from_delete(err));
        }

        Ok(())
    }
}
