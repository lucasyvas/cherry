// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth repository: data access for `principals`, `principal_claims`,
//! `principal_grants`, and policies.

use ::uuid::Uuid;
use sea_query::{BinOper, Expr, ExprTrait, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::postgres::PgTransaction;
use sqlx::{AssertSqlSafe, PgPool};
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use crate::OrgId;
use crate::auth::v1::error::AuthError;
use crate::auth::v1::model::StoredPrincipal;

use crate::auth::v1::schema::{
    Policies, PolicyScopes, PrincipalClaims, PrincipalGrants, PrincipalPolicies, Principals, Scope,
    Subject,
};

type Result<T> = std::result::Result<T, AuthError>;

/// The auth domain repository.
#[derive(Clone)]
pub struct AuthRepository {
    pool: PgPool,
}

impl AuthRepository {
    /// Build the repository over the app database pool.
    pub(crate) fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// The app database pool.
    pub(crate) fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// Find the live principal with the given external subject.
    pub(crate) async fn find_live_by_subject(
        &self,
        tx: &mut PgTransaction<'_>,
        subject: &Subject,
    ) -> Result<Option<StoredPrincipal>> {
        let (sql, values) = Query::select()
            .columns([Principals::Id, Principals::Subject])
            .from(Principals::Table)
            .and_where(
                Expr::col(Principals::Subject).binary(BinOper::Equal, Expr::val(subject.as_str())),
            )
            .build_sqlx(PostgresQueryBuilder);

        let row = sqlx::query_as_with::<_, (Uuid, String), _>(AssertSqlSafe(sql.as_str()), values)
            .fetch_optional(&mut **tx)
            .await?;

        let Some((id, subject)) = row else {
            return Ok(None);
        };

        Ok(Some(StoredPrincipal {
            id,
            subject: Subject::try_from(subject)?,
        }))
    }

    /// Insert a new principal, ignoring a concurrent insert of the same
    /// subject.
    pub(crate) async fn insert_principal(
        &self,
        tx: &mut PgTransaction<'_>,
        id: Uuid,
        subject: &Subject,
    ) -> Result<()> {
        let (sql, values) = Query::insert()
            .into_table(Principals::Table)
            .columns([Principals::Id, Principals::Subject])
            .values_panic([id.into(), subject.as_str().into()])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Load a principal's typed admin claim (`None` when no claim row exists).
    pub(crate) async fn find_admin_claim(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
    ) -> Result<Option<bool>> {
        let (sql, values) = Query::select()
            .column(PrincipalClaims::Admin)
            .from(PrincipalClaims::Table)
            .and_where(
                Expr::col(PrincipalClaims::PrincipalId)
                    .binary(BinOper::Equal, Expr::val(principal_id)),
            )
            .build_sqlx(PostgresQueryBuilder);

        let admin =
            sqlx::query_scalar_with::<_, Option<bool>, _>(AssertSqlSafe(sql.as_str()), values)
                .fetch_optional(&mut **tx)
                .await?
                .flatten();

        Ok(admin)
    }

    /// Ensure a principal holds the global admin claim.
    ///
    /// Multiple principals may be admins. Re-seeding an existing principal is
    /// idempotent and upgrades a claim row whose admin value is not true.
    pub(crate) async fn grant_admin(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
    ) -> Result<()> {
        let (sql, values) = Query::insert()
            .into_table(PrincipalClaims::Table)
            .columns([PrincipalClaims::PrincipalId, PrincipalClaims::Admin])
            .values_panic([principal_id.into(), true.into()])
            .on_conflict(
                OnConflict::column(PrincipalClaims::PrincipalId)
                    .update_column(PrincipalClaims::Admin)
                    .to_owned(),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Add scopes to a principal's grant for an organization. Missing rows are
    /// inserted; existing grants (including broader ones) are untouched.
    pub(crate) async fn insert_grant_scopes(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
        org_id: Uuid,
        scopes: &HashSet<Scope>,
    ) -> Result<()> {
        if scopes.is_empty() {
            return Ok(());
        }

        let mut query = Query::insert();

        query.into_table(PrincipalGrants::Table).columns([
            PrincipalGrants::PrincipalId,
            PrincipalGrants::OrgId,
            PrincipalGrants::Scope,
        ]);

        for scope in scopes {
            query.values_panic([principal_id.into(), org_id.into(), scope.to_string().into()]);
        }

        query.on_conflict(
            OnConflict::columns([
                PrincipalGrants::PrincipalId,
                PrincipalGrants::OrgId,
                PrincipalGrants::Scope,
            ])
            .do_nothing()
            .to_owned(),
        );

        let (sql, values) = query.build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Remove the named scopes from a principal's grant for an organization.
    /// Other scopes are left untouched.
    pub(crate) async fn delete_grant_scopes(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
        org_id: Uuid,
        scopes: &HashSet<Scope>,
    ) -> Result<()> {
        if scopes.is_empty() {
            return Ok(());
        }

        let requested: Vec<String> = scopes.iter().map(ToString::to_string).collect();

        let (sql, values) = Query::delete()
            .from_table(PrincipalGrants::Table)
            .and_where(
                Expr::col(PrincipalGrants::PrincipalId)
                    .binary(BinOper::Equal, Expr::val(principal_id)),
            )
            .and_where(Expr::col(PrincipalGrants::OrgId).binary(BinOper::Equal, Expr::val(org_id)))
            .and_where(Expr::col(PrincipalGrants::Scope).is_in(requested))
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Load the scopes granted to a principal for an organization.
    ///
    /// Stored values are parsed strictly: a malformed or unknown scope is an
    /// internal error rather than a silently dropped grant.
    pub(crate) async fn find_grant_scopes(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
        org_id: Uuid,
    ) -> Result<HashSet<Scope>> {
        let (sql, values) = Query::select()
            .column(PrincipalGrants::Scope)
            .from(PrincipalGrants::Table)
            .and_where(
                Expr::col(PrincipalGrants::PrincipalId)
                    .binary(BinOper::Equal, Expr::val(principal_id)),
            )
            .and_where(Expr::col(PrincipalGrants::OrgId).binary(BinOper::Equal, Expr::val(org_id)))
            .build_sqlx(PostgresQueryBuilder);

        let stored: Vec<String> = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        parse_scopes(stored)
    }

    /// Load every scope granted directly to a principal, grouped by
    /// organization. Stored values are parsed strictly.
    pub(crate) async fn find_all_grant_scopes(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
    ) -> Result<HashMap<OrgId, HashSet<Scope>>> {
        let (sql, values) = Query::select()
            .columns([PrincipalGrants::OrgId, PrincipalGrants::Scope])
            .from(PrincipalGrants::Table)
            .and_where(
                Expr::col(PrincipalGrants::PrincipalId)
                    .binary(BinOper::Equal, Expr::val(principal_id)),
            )
            .build_sqlx(PostgresQueryBuilder);

        let stored: Vec<(Uuid, String)> = sqlx::query_as_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        parse_org_scopes(stored)
    }

    /// Assign every live default policy to a principal. Existing assignments
    /// are preserved, so calling repeatedly is idempotent.
    pub(crate) async fn assign_default_policies(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
    ) -> Result<()> {
        let (sql, values) = Query::select()
            .column(Policies::Id)
            .from(Policies::Table)
            .and_where(Expr::col(Policies::IsDefault).binary(BinOper::Equal, Expr::val(true)))
            .build_sqlx(PostgresQueryBuilder);

        let policy_ids: Vec<Uuid> = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        if policy_ids.is_empty() {
            return Ok(());
        }

        let mut query = Query::insert();

        query
            .into_table(PrincipalPolicies::Table)
            .columns([PrincipalPolicies::PrincipalId, PrincipalPolicies::PolicyId]);

        for policy_id in policy_ids {
            query.values_panic([principal_id.into(), policy_id.into()]);
        }

        query.on_conflict(
            OnConflict::columns([PrincipalPolicies::PrincipalId, PrincipalPolicies::PolicyId])
                .do_nothing()
                .to_owned(),
        );

        let (sql, values) = query.build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Load every scope a principal receives from its assigned live policies,
    /// grouped by organization. Stored scope values are parsed strictly.
    pub(crate) async fn find_all_policy_scopes(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
    ) -> Result<HashMap<OrgId, HashSet<Scope>>> {
        let (sql, values) = Query::select()
            .column((PolicyScopes::Table, PolicyScopes::OrgId))
            .column((PolicyScopes::Table, PolicyScopes::Scope))
            .from(PrincipalPolicies::Table)
            .inner_join(
                Policies::Table,
                Expr::col((Policies::Table, Policies::Id))
                    .equals((PrincipalPolicies::Table, PrincipalPolicies::PolicyId)),
            )
            .inner_join(
                PolicyScopes::Table,
                Expr::col((PolicyScopes::Table, PolicyScopes::PolicyId))
                    .equals((Policies::Table, Policies::Id)),
            )
            .and_where(
                Expr::col((PrincipalPolicies::Table, PrincipalPolicies::PrincipalId))
                    .binary(BinOper::Equal, Expr::val(principal_id)),
            )
            .build_sqlx(PostgresQueryBuilder);

        let stored: Vec<(Uuid, String)> = sqlx::query_as_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        parse_org_scopes(stored)
    }

    /// Load the scopes a principal receives from its assigned live policies
    /// for an organization. Stored scope values are parsed strictly.
    pub(crate) async fn find_policy_scopes(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: Uuid,
        org_id: Uuid,
    ) -> Result<HashSet<Scope>> {
        let (sql, values) = Query::select()
            .column((PolicyScopes::Table, PolicyScopes::Scope))
            .from(PrincipalPolicies::Table)
            .inner_join(
                Policies::Table,
                Expr::col((Policies::Table, Policies::Id))
                    .equals((PrincipalPolicies::Table, PrincipalPolicies::PolicyId)),
            )
            .inner_join(
                PolicyScopes::Table,
                Expr::col((PolicyScopes::Table, PolicyScopes::PolicyId))
                    .equals((Policies::Table, Policies::Id)),
            )
            .and_where(
                Expr::col((PrincipalPolicies::Table, PrincipalPolicies::PrincipalId))
                    .binary(BinOper::Equal, Expr::val(principal_id)),
            )
            .and_where(
                Expr::col((Policies::Table, Policies::OrgId))
                    .binary(BinOper::Equal, Expr::val(org_id)),
            )
            .and_where(
                Expr::col((PolicyScopes::Table, PolicyScopes::OrgId))
                    .binary(BinOper::Equal, Expr::val(org_id)),
            )
            .build_sqlx(PostgresQueryBuilder);

        let stored: Vec<String> = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        parse_scopes(stored)
    }
}

/// Parse stored scope strings strictly, failing on malformed or unknown values.
fn parse_scopes(stored: Vec<String>) -> Result<HashSet<Scope>> {
    let mut scopes = HashSet::with_capacity(stored.len());

    for value in stored {
        scopes.insert(Scope::from_str(&value)?);
    }

    Ok(scopes)
}

/// Parse stored `(org_id, scope)` rows strictly into per-organization scopes.
fn parse_org_scopes(stored: Vec<(Uuid, String)>) -> Result<HashMap<OrgId, HashSet<Scope>>> {
    let mut orgs: HashMap<OrgId, HashSet<Scope>> = HashMap::new();

    for (org_id, value) in stored {
        let org_id =
            OrgId::try_from(org_id).map_err(|error| AuthError::Unexpected(Box::new(error)))?;

        let scope = Scope::from_str(&value)?;

        orgs.entry(org_id).or_default().insert(scope);
    }

    Ok(orgs)
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn parse_org_scopes_groups_rows_and_rejects_invalid_values() {
        let org = OrgId::new();
        let other = OrgId::new();

        let parsed = parse_org_scopes(vec![
            (org.as_uuid(), "apps_read".to_string()),
            (org.as_uuid(), "views_read".to_string()),
            (other.as_uuid(), "apps_read".to_string()),
        ])
        .unwrap();

        assert_eq!(
            parsed.get(&org),
            Some(&HashSet::from([Scope::AppsRead, Scope::ViewsRead]))
        );

        assert_eq!(parsed.get(&other), Some(&HashSet::from([Scope::AppsRead])));
        assert!(parse_org_scopes(vec![(org.as_uuid(), "not_a_scope".to_string())]).is_err());
        assert!(parse_org_scopes(vec![(Uuid::nil(), "apps_read".to_string())]).is_err());
    }
}
