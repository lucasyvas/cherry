// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Views repository: data access for `vw_views` and `vw_view_layouts`. A view
//! is an app-owned intent; its compiled artifacts are `view_layouts` rows.

use sea_query::{BinOper, Expr, ExprTrait, OnConflict, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, postgres::PgTransaction};

use crate::OrgId;
use crate::apps::AppId;
use crate::components::ComponentsVersionId;
use crate::components::v1::schema::ComponentsVersions;
use crate::pagination::{Cursor, Page, Pagination};
use crate::views::v1::error::ViewsError;
use crate::views::v1::model::{View, ViewLayout};

use crate::views::v1::schema::{
    self, VIEW_LAYOUTS_COLUMNS, VIEW_LAYOUTS_INSERT_COLUMNS, VIEWS_COLUMNS, VIEWS_INSERT_COLUMNS,
    ViewId, ViewLayouts, Views,
};

/// The repository's result channel: the views domain's error.
type Result<T> = std::result::Result<T, ViewsError>;

/// The views domain repository.
#[derive(Clone)]
pub struct ViewsRepository {
    pool: PgPool,
}

impl ViewsRepository {
    /// Connect to the app database.
    pub(crate) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The app database pool.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Insert a view, returning the persisted row.
    pub async fn insert(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        view: &View,
    ) -> Result<View> {
        let (sql, values) = Query::insert()
            .into_table(Views::Table)
            .columns(VIEWS_INSERT_COLUMNS)
            .values_panic([
                org_id.as_uuid().into(),
                view.id.as_uuid().into(),
                view.app_id.as_uuid().into(),
                view.components_id.as_uuid().into(),
                view.prompt.as_str().into(),
                view.database_id.as_uuid().into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(ViewsError::from((err, view.app_id)));
        }

        Ok(self
            .find_by_id(tx, view.app_id, view.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?)
    }

    /// Find an app's view by id.
    pub async fn find_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        app_id: AppId,
        id: ViewId,
    ) -> Result<Option<View>> {
        let (sql, values) = Query::select()
            .columns(VIEWS_COLUMNS)
            .from(Views::Table)
            .and_where(Expr::col(Views::AppId).binary(BinOper::Equal, Expr::val(app_id.as_uuid())))
            .and_where(Expr::col(Views::Id).binary(BinOper::Equal, Expr::val(id.as_uuid())))
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::View, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// List an app's views, newest first, keyset-paginated.
    pub async fn list(
        &self,
        tx: &mut PgTransaction<'_>,
        app_id: AppId,
        pagination: &Pagination<ViewId>,
    ) -> Result<Page<View>> {
        let mut query = Query::select();

        query
            .columns(VIEWS_COLUMNS)
            .from(Views::Table)
            .and_where(Expr::col(Views::AppId).binary(BinOper::Equal, Expr::val(app_id.as_uuid())));

        if let Some(after) = pagination.after() {
            query.and_where(
                Expr::col(Views::Id).binary(BinOper::SmallerThan, Expr::val(after.as_uuid())),
            );
        }

        let (sql, values) = query
            .order_by(Views::Id, Order::Desc)
            .limit(pagination.fetch_limit())
            .build_sqlx(PostgresQueryBuilder);

        let views: Vec<View> =
            sqlx::query_as_with::<_, schema::View, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **tx)
                .await?
                .into_iter()
                .map(Into::into)
                .collect();

        Ok(Page::from_overfetch(views, pagination.limit(), |view| {
            Cursor::encode(&view.id)
        })?)
    }

    /// Upsert a view's layout for its pinned components version — one row per
    /// `(view, components version)`, with the query and A2UI layout replaced on
    /// a re-render. The target view exposes only live rows, so the conflict set
    /// touches only `query` and `layout` (a tombstoned layout is only reachable
    /// with a tombstoned view, which cannot be re-rendered).
    pub async fn upsert_layout(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        layout: &ViewLayout,
    ) -> Result<ViewLayout> {
        let (sql, values) = Query::insert()
            .into_table(ViewLayouts::Table)
            .columns(VIEW_LAYOUTS_INSERT_COLUMNS)
            .values_panic([
                org_id.as_uuid().into(),
                layout.id.as_uuid().into(),
                layout.view_id.as_uuid().into(),
                layout.components_id.as_uuid().into(),
                layout.components_version_id.as_uuid().into(),
                layout.query.clone().into(),
                serde_json::to_value(&layout.layout)?.into(),
            ])
            .on_conflict(
                OnConflict::columns([
                    ViewLayouts::OrgId,
                    ViewLayouts::ViewId,
                    ViewLayouts::ComponentsVersionId,
                ])
                .update_columns([ViewLayouts::Query, ViewLayouts::Layout])
                .to_owned(),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        self.find_layout(tx, layout.view_id, layout.components_version_id)
            .await?
            .ok_or_else(|| sqlx::Error::RowNotFound.into())
    }

    /// Find a view's layout for a components version.
    pub async fn find_layout(
        &self,
        tx: &mut PgTransaction<'_>,
        view_id: ViewId,
        components_version_id: ComponentsVersionId,
    ) -> Result<Option<ViewLayout>> {
        let (sql, values) = Query::select()
            .columns(VIEW_LAYOUTS_COLUMNS)
            .from(ViewLayouts::Table)
            .and_where(
                Expr::col(ViewLayouts::ViewId).binary(BinOper::Equal, Expr::val(view_id.as_uuid())),
            )
            .and_where(
                Expr::col(ViewLayouts::ComponentsVersionId)
                    .binary(BinOper::Equal, Expr::val(components_version_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::ViewLayout, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// A view's newest layout: the layout whose pinned catalogue version is
    /// highest, or `None` when the view has never been rendered. The join reads
    /// the catalogue version number purely to order the layouts — the view's own
    /// layouts are the rows returned.
    pub async fn latest_layout(
        &self,
        tx: &mut PgTransaction<'_>,
        view_id: ViewId,
    ) -> Result<Option<ViewLayout>> {
        let (sql, values) = Query::select()
            .columns(
                VIEW_LAYOUTS_COLUMNS
                    .into_iter()
                    .map(|column| (ViewLayouts::Table, column)),
            )
            .from(ViewLayouts::Table)
            .inner_join(
                ComponentsVersions::Table,
                Expr::col((ComponentsVersions::Table, ComponentsVersions::Id))
                    .equals((ViewLayouts::Table, ViewLayouts::ComponentsVersionId)),
            )
            .and_where(
                Expr::col((ViewLayouts::Table, ViewLayouts::ViewId))
                    .binary(BinOper::Equal, Expr::val(view_id.as_uuid())),
            )
            .order_by(
                (ComponentsVersions::Table, ComponentsVersions::Version),
                Order::Desc,
            )
            .limit(1)
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::ViewLayout, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// Persist a view's mutable fields (`prompt`, `database_id`) in place,
    /// returning the persisted row.
    pub async fn update(&self, tx: &mut PgTransaction<'_>, view: &View) -> Result<View> {
        let (sql, values) = crate::db::update(
            Views::Table,
            vec![
                (Views::Prompt, Expr::val(view.prompt.as_str())),
                (Views::DatabaseId, Expr::val(view.database_id.as_uuid())),
            ],
            Expr::col(Views::Id)
                .binary(BinOper::Equal, Expr::val(view.id.as_uuid()))
                .and(
                    Expr::col(Views::AppId)
                        .binary(BinOper::Equal, Expr::val(view.app_id.as_uuid())),
                ),
        );

        let result = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        if result.rows_affected() == 0 {
            return Err(ViewsError::NotFound);
        }

        self.find_by_id(tx, view.app_id, view.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(ViewsError::from)
    }

    /// Soft-delete a view; its layouts are tombstoned with it.
    pub async fn delete(
        &self,
        tx: &mut PgTransaction<'_>,
        app_id: AppId,
        view_id: ViewId,
    ) -> Result<()> {
        if self.find_by_id(tx, app_id, view_id).await?.is_none() {
            return Err(ViewsError::NotFound);
        }

        let (sql, values) = Query::delete()
            .from_table(Views::Table)
            .and_where(Expr::col(Views::Id).binary(BinOper::Equal, Expr::val(view_id.as_uuid())))
            .and_where(Expr::col(Views::AppId).binary(BinOper::Equal, Expr::val(app_id.as_uuid())))
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }
}
