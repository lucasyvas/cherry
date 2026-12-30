// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations repository: data access for `vw_organizations`.

use sea_query::{BinOper, Expr, ExprTrait, Order, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::{AssertSqlSafe, PgPool, postgres::PgTransaction};
use uuid::Uuid;

use crate::OrgId;
use crate::organizations::v1::error::OrganizationsError;
use crate::organizations::v1::model::Organization;
use crate::pagination::{Cursor, Page, Pagination};

use crate::organizations::v1::schema::{
    self, ORGANIZATIONS_COLUMNS, ORGANIZATIONS_INSERT_COLUMNS, Organizations,
};

type Result<T> = std::result::Result<T, OrganizationsError>;

/// The organizations domain repository.
#[derive(Clone)]
pub struct OrganizationsRepository {
    pool: PgPool,
}

impl OrganizationsRepository {
    /// Connect to the app database.
    pub(crate) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The app database pool.
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Insert an organization, returning the persisted row.
    pub async fn insert(
        &self,
        tx: &mut PgTransaction<'_>,
        organization: &Organization,
    ) -> Result<Organization> {
        let (sql, values) = Query::insert()
            .into_table(Organizations::Table)
            .columns(ORGANIZATIONS_INSERT_COLUMNS)
            .values_panic([
                organization.id.as_uuid().into(),
                organization.name.as_str().into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(OrganizationsError::from_insert(err));
        }

        self.find_by_id(tx, organization.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(OrganizationsError::from)
    }

    /// Find an organization by id.
    pub async fn find_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        organization_id: OrgId,
    ) -> Result<Option<Organization>> {
        let (sql, values) = Query::select()
            .columns(ORGANIZATIONS_COLUMNS)
            .from(Organizations::Table)
            .and_where(
                Expr::col(Organizations::Id)
                    .binary(BinOper::Equal, Expr::val(organization_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        Ok(
            sqlx::query_as_with::<_, schema::Organization, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .map(Into::into),
        )
    }

    /// List the organizations, newest first, keyset-paginated. A non-empty
    /// `filter` restricts the listing to those organization ids; an empty
    /// filter lists every organization.
    pub async fn list(
        &self,
        tx: &mut PgTransaction<'_>,
        filter: &[OrgId],
        pagination: &Pagination<OrgId>,
    ) -> Result<Page<Organization>> {
        let mut query = Query::select();

        query
            .columns(ORGANIZATIONS_COLUMNS)
            .from(Organizations::Table);

        if !filter.is_empty() {
            let ids: Vec<Uuid> = filter.iter().map(OrgId::as_uuid).collect();
            query.and_where(Expr::col(Organizations::Id).is_in(ids));
        }

        if let Some(after) = pagination.after() {
            query.and_where(
                Expr::col(Organizations::Id)
                    .binary(BinOper::SmallerThan, Expr::val(after.as_uuid())),
            );
        }

        let (sql, values) = query
            .order_by(Organizations::Id, Order::Desc)
            .limit(pagination.fetch_limit())
            .build_sqlx(PostgresQueryBuilder);

        let organizations: Vec<Organization> =
            sqlx::query_as_with::<_, schema::Organization, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **tx)
                .await?
                .into_iter()
                .map(Into::into)
                .collect();

        Ok(Page::from_overfetch(
            organizations,
            pagination.limit(),
            |organization| Cursor::encode(&organization.id),
        )?)
    }

    /// Persist an organization's name, returning the persisted row. A missing
    /// organization is `NotFound`.
    pub async fn update(
        &self,
        tx: &mut PgTransaction<'_>,
        organization: &Organization,
    ) -> Result<Organization> {
        let (sql, values) = crate::db::update(
            Organizations::Table,
            vec![(Organizations::Name, Expr::val(organization.name.as_str()))],
            Expr::col(Organizations::Id)
                .binary(BinOper::Equal, Expr::val(organization.id.as_uuid())),
        );

        let result = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        if result.rows_affected() == 0 {
            return Err(OrganizationsError::NotFound);
        }

        self.find_by_id(tx, organization.id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(OrganizationsError::from)
    }

    /// Soft-delete an organization.
    pub async fn delete(&self, tx: &mut PgTransaction<'_>, organization_id: OrgId) -> Result<()> {
        if self.find_by_id(tx, organization_id).await?.is_none() {
            return Err(OrganizationsError::NotFound);
        }

        let (sql, values) = Query::delete()
            .from_table(Organizations::Table)
            .and_where(
                Expr::col(Organizations::Id)
                    .binary(BinOper::Equal, Expr::val(organization_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        if let Err(err) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            return Err(OrganizationsError::from_delete(err));
        }

        Ok(())
    }
}
