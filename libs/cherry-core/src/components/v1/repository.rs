// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Components repository: data access for `vw_components` and
//! `vw_components_versions`. A version's number is assigned by the base
//! `components_version` trigger and is immutable once written.

use sea_query::{BinOper, Expr, ExprTrait, Func, LockType, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, postgres::PgTransaction};

use crate::OrgId;
use crate::components::v1::error::ComponentsError;
use crate::components::v1::model::{Components, ComponentsVersion, NewComponentsVersion};
use crate::pagination::{Cursor, Page, Pagination};

use crate::components::v1::schema::{
    self, COMPONENTS_COLUMNS, COMPONENTS_INSERT_COLUMNS, COMPONENTS_VERSIONS_COLUMNS,
    COMPONENTS_VERSIONS_INSERT_COLUMNS, ComponentsId, ComponentsIden, ComponentsVersionId,
    ComponentsVersions, Name, Version,
};

/// The repository's result channel: the components domain's error.
type Result<T> = std::result::Result<T, ComponentsError>;

/// The components domain repository.
#[derive(Clone)]
pub struct ComponentsRepository {
    pool: PgPool,
}

impl ComponentsRepository {
    /// Connect to the app database.
    pub(crate) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The app database pool.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Insert a catalogue, returning the persisted row.
    pub async fn insert_components(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        components: &Components,
    ) -> Result<Components> {
        let (sql, values) = Query::insert()
            .into_table(ComponentsIden::Table)
            .columns(COMPONENTS_INSERT_COLUMNS)
            .values_panic([
                org_id.as_uuid().into(),
                components.id.as_uuid().into(),
                components.name.as_str().into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(ComponentsError::from_components_insert(err));
        }

        self.find_components_by_id(tx, components.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(ComponentsError::from)
    }

    /// List catalogues, newest first, keyset-paginated.
    pub async fn list_components(
        &self,
        tx: &mut PgTransaction<'_>,
        pagination: &Pagination<ComponentsId>,
    ) -> Result<Page<Components>> {
        let mut query = Query::select();

        query
            .columns(COMPONENTS_COLUMNS)
            .from(ComponentsIden::Table);

        if let Some(after) = pagination.after() {
            query.and_where(
                Expr::col(ComponentsIden::Id)
                    .binary(BinOper::SmallerThan, Expr::val(after.as_uuid())),
            );
        }

        let (sql, values) = query
            .order_by(ComponentsIden::Id, Order::Desc)
            .limit(pagination.fetch_limit())
            .build_sqlx(PostgresQueryBuilder);

        let components: Vec<Components> =
            sqlx::query_as_with::<_, schema::Components, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **tx)
                .await?
                .into_iter()
                .map(Into::into)
                .collect();

        Ok(Page::from_overfetch(
            components,
            pagination.limit(),
            |components| Cursor::encode(&components.id),
        )?)
    }

    /// Find a catalogue by id.
    pub async fn find_components_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        components_id: ComponentsId,
    ) -> Result<Option<Components>> {
        let (sql, values) = Query::select()
            .columns(COMPONENTS_COLUMNS)
            .from(ComponentsIden::Table)
            .and_where(
                Expr::col(ComponentsIden::Id)
                    .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::Components, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// Find a catalogue by its per-org unique name.
    pub async fn find_components_by_name(
        &self,
        tx: &mut PgTransaction<'_>,
        name: &Name,
    ) -> Result<Option<Components>> {
        let (sql, values) = Query::select()
            .columns(COMPONENTS_COLUMNS)
            .from(ComponentsIden::Table)
            .and_where(
                Expr::col(ComponentsIden::Name).binary(BinOper::Equal, Expr::val(name.as_str())),
            )
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::Components, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// Soft-delete a catalogue; its versions are tombstoned with it.
    pub async fn delete_components(
        &self,
        tx: &mut PgTransaction<'_>,
        components_id: ComponentsId,
    ) -> Result<()> {
        if self
            .find_components_by_id(tx, components_id)
            .await?
            .is_none()
        {
            return Err(ComponentsError::NotFound);
        }

        let (sql, values) = Query::delete()
            .from_table(ComponentsIden::Table)
            .and_where(
                Expr::col(ComponentsIden::Id)
                    .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(ComponentsError::from_delete(err));
        }

        Ok(())
    }

    /// Persist a catalogue's mutable fields in place, returning the persisted
    /// row. A missing catalogue is `NotFound`; a duplicate name is
    /// `NameConflict`.
    pub async fn update(
        &self,
        tx: &mut PgTransaction<'_>,
        components: &Components,
    ) -> Result<Components> {
        let (sql, values) = crate::db::update(
            ComponentsIden::Table,
            vec![(ComponentsIden::Name, Expr::val(components.name.as_str()))],
            Expr::col(ComponentsIden::Id)
                .binary(BinOper::Equal, Expr::val(components.id.as_uuid())),
        );

        let result = match sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            Ok(result) => result,
            Err(err) => return Err(ComponentsError::from_components_insert(err)),
        };

        if result.rows_affected() == 0 {
            return Err(ComponentsError::NotFound);
        }

        self.find_components_by_id(tx, components.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(ComponentsError::from)
    }

    /// Insert a version (`version` is assigned by the trigger), returning the
    /// persisted row.
    pub async fn insert_version(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        version: &NewComponentsVersion,
    ) -> Result<ComponentsVersion> {
        let catalogue = serde_json::to_value(&version.catalogue)?;

        let (sql, values) = Query::insert()
            .into_table(ComponentsVersions::Table)
            .columns(COMPONENTS_VERSIONS_INSERT_COLUMNS)
            .values_panic([
                org_id.as_uuid().into(),
                version.id.as_uuid().into(),
                version.components_id.as_uuid().into(),
                catalogue.into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(ComponentsError::from_version_insert(err));
        }

        self.find_version_by_id(tx, version.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(ComponentsError::from)
    }

    /// List a catalogue's versions, newest first, keyset-paginated.
    pub async fn list_versions(
        &self,
        tx: &mut PgTransaction<'_>,
        components_id: ComponentsId,
        pagination: &Pagination<ComponentsVersionId>,
    ) -> Result<Page<ComponentsVersion>> {
        let mut query = Query::select();

        query
            .columns(COMPONENTS_VERSIONS_COLUMNS)
            .from(ComponentsVersions::Table)
            .and_where(
                Expr::col(ComponentsVersions::ComponentsId)
                    .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
            );

        if let Some(after) = pagination.after() {
            query.and_where(
                Expr::col(ComponentsVersions::Id)
                    .binary(BinOper::SmallerThan, Expr::val(after.as_uuid())),
            );
        }

        let (sql, values) = query
            .order_by(ComponentsVersions::Id, Order::Desc)
            .limit(pagination.fetch_limit())
            .build_sqlx(PostgresQueryBuilder);

        let versions: Vec<ComponentsVersion> =
            sqlx::query_as_with::<_, schema::ComponentsVersion, _>(
                AssertSqlSafe(sql.as_str()),
                values,
            )
            .fetch_all(&mut **tx)
            .await?
            .into_iter()
            .map(ComponentsVersion::try_from)
            .collect::<Result<Vec<_>>>()?;

        Ok(Page::from_overfetch(
            versions,
            pagination.limit(),
            |version| Cursor::encode(&version.id),
        )?)
    }

    /// Find a catalogue version by its per-catalogue number.
    pub async fn find_version(
        &self,
        tx: &mut PgTransaction<'_>,
        components_id: ComponentsId,
        version: Version,
    ) -> Result<Option<ComponentsVersion>> {
        let (sql, values) = Query::select()
            .columns(COMPONENTS_VERSIONS_COLUMNS)
            .from(ComponentsVersions::Table)
            .and_where(
                Expr::col(ComponentsVersions::ComponentsId)
                    .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
            )
            .and_where(
                Expr::col(ComponentsVersions::Version)
                    .binary(BinOper::Equal, Expr::val(version.get())),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_as_with::<_, schema::ComponentsVersion, _>(AssertSqlSafe(sql.as_str()), values)
            .fetch_optional(&mut **tx)
            .await?
            .map(ComponentsVersion::try_from)
            .transpose()
    }

    /// Find a catalogue version by id.
    pub async fn find_version_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        version_id: ComponentsVersionId,
    ) -> Result<Option<ComponentsVersion>> {
        let (sql, values) = Query::select()
            .columns(COMPONENTS_VERSIONS_COLUMNS)
            .from(ComponentsVersions::Table)
            .and_where(
                Expr::col(ComponentsVersions::Id)
                    .binary(BinOper::Equal, Expr::val(version_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_as_with::<_, schema::ComponentsVersion, _>(AssertSqlSafe(sql.as_str()), values)
            .fetch_optional(&mut **tx)
            .await?
            .map(ComponentsVersion::try_from)
            .transpose()
    }

    /// The catalogue's newest version.
    pub async fn latest_version(
        &self,
        tx: &mut PgTransaction<'_>,
        components_id: ComponentsId,
    ) -> Result<Option<ComponentsVersion>> {
        let (sql, values) = Query::select()
            .columns(COMPONENTS_VERSIONS_COLUMNS)
            .from(ComponentsVersions::Table)
            .and_where(
                Expr::col(ComponentsVersions::ComponentsId)
                    .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
            )
            .order_by(ComponentsVersions::Version, Order::Desc)
            .limit(1)
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_as_with::<_, schema::ComponentsVersion, _>(AssertSqlSafe(sql.as_str()), values)
            .fetch_optional(&mut **tx)
            .await?
            .map(ComponentsVersion::try_from)
            .transpose()
    }

    /// Lock a live catalogue row, serializing concurrent version deletes.
    pub async fn lock_components(
        &self,
        tx: &mut PgTransaction<'_>,
        components_id: ComponentsId,
    ) -> Result<()> {
        let (sql, values) = Query::select()
            .columns([ComponentsIden::Id])
            .from(ComponentsIden::Table)
            .and_where(
                Expr::col(ComponentsIden::Id)
                    .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
            )
            .lock(LockType::NoKeyUpdate)
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// The number of the catalogue's live versions.
    pub async fn count_live_versions(
        &self,
        tx: &mut PgTransaction<'_>,
        components_id: ComponentsId,
    ) -> Result<i64> {
        let (sql, values) = Query::select()
            .expr(Func::count(Expr::col(ComponentsVersions::Id)))
            .from(ComponentsVersions::Table)
            .and_where(
                Expr::col(ComponentsVersions::ComponentsId)
                    .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        let count: i64 = sqlx::query_scalar_with::<_, i64, _>(AssertSqlSafe(sql.as_str()), values)
            .fetch_one(&mut **tx)
            .await?;

        Ok(count)
    }

    /// Soft-delete a version; the guard rejects it while a live layout pins it.
    pub async fn delete_version(
        &self,
        tx: &mut PgTransaction<'_>,
        components_id: ComponentsId,
        version: Version,
    ) -> Result<()> {
        if self
            .find_version(tx, components_id, version)
            .await?
            .is_none()
        {
            return Err(ComponentsError::VersionNotFound);
        }

        let (sql, values) = Query::delete()
            .from_table(ComponentsVersions::Table)
            .and_where(
                Expr::col(ComponentsVersions::ComponentsId)
                    .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
            )
            .and_where(
                Expr::col(ComponentsVersions::Version)
                    .binary(BinOper::Equal, Expr::val(version.get())),
            )
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(ComponentsError::from_version_delete(err));
        }

        Ok(())
    }
}
