// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth repository: data access for `principals`, `principal_claims`,
//! `principal_grants`, `principal_scopes`, policies, and clients.

use ::uuid::Uuid;
use sea_query::{BinOper, Expr, ExprTrait, Func, OnConflict, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use sqlx::postgres::PgTransaction;
use sqlx::{AssertSqlSafe, PgPool};
use std::collections::{HashMap, HashSet};
use std::str::FromStr;

use crate::OrgId;
use crate::auth::v1::error::AuthError;
use crate::auth::v1::model::{Client, OrgAccess, PolicyDocument, StoredPrincipal};

use crate::auth::v1::schema::{
    ClientId, ClientName, ClientRow, Clients, Policies, PolicyId, PrincipalClaims, PrincipalGrants,
    PrincipalId, PrincipalPolicies, PrincipalScopes, Principals, Scope, Subject,
};

use crate::db::is_unique_violation;
use crate::organizations::v1::schema::Organizations as OrganizationTable;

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

        let id =
            PrincipalId::try_from(id).map_err(|error| AuthError::Unexpected(Box::new(error)))?;

        Ok(Some(StoredPrincipal {
            id,
            subject: Subject::try_from(subject)?,
        }))
    }

    /// Insert a new principal for the subject, ignoring a concurrent insert of
    /// the same subject. Returns whether this call inserted the row.
    pub(crate) async fn insert_principal(
        &self,
        tx: &mut PgTransaction<'_>,
        id: PrincipalId,
        subject: &Subject,
    ) -> Result<bool> {
        let (sql, values) = Query::insert()
            .into_table(Principals::Table)
            .columns([Principals::Id, Principals::Subject])
            .values_panic([id.as_uuid().into(), subject.as_str().into()])
            .on_conflict(OnConflict::new().do_nothing().to_owned())
            .build_sqlx(PostgresQueryBuilder);

        let result = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(result.rows_affected() > 0)
    }

    /// Load a principal's typed admin claim (`None` when no claim row exists).
    pub(crate) async fn find_admin_claim(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
    ) -> Result<Option<bool>> {
        let (sql, values) = Query::select()
            .column(PrincipalClaims::Admin)
            .from(PrincipalClaims::Table)
            .and_where(
                Expr::col(PrincipalClaims::PrincipalId)
                    .binary(BinOper::Equal, Expr::val(principal_id.as_uuid())),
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
        principal_id: PrincipalId,
    ) -> Result<()> {
        let (sql, values) = Query::insert()
            .into_table(PrincipalClaims::Table)
            .columns([PrincipalClaims::PrincipalId, PrincipalClaims::Admin])
            .values_panic([principal_id.as_uuid().into(), true.into()])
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

    /// Ensure a principal administers the live default organization. No-op if
    /// the default organization or its system `org_admin` policy is gone.
    pub(crate) async fn assign_default_org_admin(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
    ) -> Result<()> {
        let select = Query::select()
            .expr(Expr::val(principal_id.as_uuid()))
            .column((Policies::Table, Policies::Id))
            .from(Policies::Table)
            .inner_join(
                OrganizationTable::Table,
                Expr::col((OrganizationTable::Table, OrganizationTable::Id))
                    .equals((Policies::Table, Policies::OrgId)),
            )
            .and_where(Expr::col((Policies::Table, Policies::Id)).binary(
                BinOper::Equal,
                Expr::from(Func::cust("default_org_admin_policy_id")),
            ))
            .and_where(
                Expr::col((Policies::Table, Policies::OrgId))
                    .binary(BinOper::Equal, Expr::from(Func::cust("default_org_id"))),
            )
            .to_owned();

        let (sql, values) = Query::insert()
            .into_table(PrincipalPolicies::Table)
            .columns([PrincipalPolicies::PrincipalId, PrincipalPolicies::PolicyId])
            .select_from(select)
            .map_err(|error| AuthError::Unexpected(Box::new(error)))?
            .on_conflict(
                OnConflict::columns([PrincipalPolicies::PrincipalId, PrincipalPolicies::PolicyId])
                    .do_nothing()
                    .to_owned(),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Load a principal's capability scopes.
    pub(crate) async fn find_principal_scopes(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
    ) -> Result<HashSet<Scope>> {
        let (sql, values) = Query::select()
            .column(PrincipalScopes::Scope)
            .from(PrincipalScopes::Table)
            .and_where(
                Expr::col(PrincipalScopes::PrincipalId)
                    .binary(BinOper::Equal, Expr::val(principal_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        let stored: Vec<String> = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        parse_principal_scopes(stored)
    }

    /// Insert a principal capability idempotently.
    pub(crate) async fn insert_principal_scope(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
        scope: Scope,
    ) -> Result<()> {
        let (sql, values) = Query::insert()
            .into_table(PrincipalScopes::Table)
            .columns([PrincipalScopes::PrincipalId, PrincipalScopes::Scope])
            .values_panic([principal_id.as_uuid().into(), scope.to_string().into()])
            .on_conflict(
                OnConflict::columns([PrincipalScopes::PrincipalId, PrincipalScopes::Scope])
                    .do_nothing()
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
        principal_id: PrincipalId,
        org_id: OrgId,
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
            query.values_panic([
                principal_id.as_uuid().into(),
                org_id.as_uuid().into(),
                scope.to_string().into(),
            ]);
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
        principal_id: PrincipalId,
        org_id: OrgId,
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
                    .binary(BinOper::Equal, Expr::val(principal_id.as_uuid())),
            )
            .and_where(
                Expr::col(PrincipalGrants::OrgId)
                    .binary(BinOper::Equal, Expr::val(org_id.as_uuid())),
            )
            .and_where(Expr::col(PrincipalGrants::Scope).is_in(requested))
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Load the direct grant scopes for one principal in one organization.
    /// Stored values are parsed strictly.
    pub(crate) async fn find_grant_scopes_for_org(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
        org_id: OrgId,
    ) -> Result<HashSet<Scope>> {
        let (sql, values) = Query::select()
            .column(PrincipalGrants::Scope)
            .from(PrincipalGrants::Table)
            .and_where(
                Expr::col(PrincipalGrants::PrincipalId)
                    .binary(BinOper::Equal, Expr::val(principal_id.as_uuid())),
            )
            .and_where(
                Expr::col(PrincipalGrants::OrgId)
                    .binary(BinOper::Equal, Expr::val(org_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        let stored: Vec<String> = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        parse_org_scope_values(stored)
    }

    /// Load every direct grant scope for a principal, grouped by organization,
    /// excluding organizations the caller already knows are org-admin entries.
    /// Stored values are parsed strictly.
    pub(crate) async fn find_grant_scopes_excluding(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
        excluded_org_ids: &[OrgId],
    ) -> Result<HashMap<OrgId, HashSet<Scope>>> {
        let mut query = Query::select();

        query
            .columns([PrincipalGrants::OrgId, PrincipalGrants::Scope])
            .from(PrincipalGrants::Table)
            .and_where(
                Expr::col(PrincipalGrants::PrincipalId)
                    .binary(BinOper::Equal, Expr::val(principal_id.as_uuid())),
            );

        if !excluded_org_ids.is_empty() {
            let ids: Vec<Uuid> = excluded_org_ids.iter().map(OrgId::as_uuid).collect();
            query.and_where(Expr::col(PrincipalGrants::OrgId).is_not_in(ids));
        }

        let (sql, values) = query.build_sqlx(PostgresQueryBuilder);

        let stored: Vec<(Uuid, String)> = sqlx::query_as_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        parse_org_scopes(stored)
    }

    /// Load the raw documents of every live policy assigned to a principal.
    pub(crate) async fn find_policy_assignments(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
    ) -> Result<Vec<(OrgId, PolicyId, serde_json::Value)>> {
        let (sql, values) = Query::select()
            .column((Policies::Table, Policies::OrgId))
            .column((Policies::Table, Policies::Id))
            .column((Policies::Table, Policies::Document))
            .from(PrincipalPolicies::Table)
            .inner_join(
                Policies::Table,
                Expr::col((Policies::Table, Policies::Id))
                    .equals((PrincipalPolicies::Table, PrincipalPolicies::PolicyId)),
            )
            .and_where(
                Expr::col((PrincipalPolicies::Table, PrincipalPolicies::PrincipalId))
                    .binary(BinOper::Equal, Expr::val(principal_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        let rows: Vec<(Uuid, Uuid, serde_json::Value)> =
            sqlx::query_as_with(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **tx)
                .await?;

        rows.into_iter()
            .map(|(org_id, policy_id, document)| {
                let org_id = OrgId::try_from(org_id)
                    .map_err(|error| AuthError::Unexpected(Box::new(error)))?;

                let policy_id = PolicyId::try_from(policy_id)
                    .map_err(|error| AuthError::Unexpected(Box::new(error)))?;

                Ok((org_id, policy_id, document))
            })
            .collect()
    }

    /// Load the raw documents of live policies assigned to a principal in one
    /// organization.
    pub(crate) async fn find_policy_assignments_for_org(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
        org_id: OrgId,
    ) -> Result<Vec<(PolicyId, serde_json::Value)>> {
        let (sql, values) = Query::select()
            .column((Policies::Table, Policies::Id))
            .column((Policies::Table, Policies::Document))
            .from(PrincipalPolicies::Table)
            .inner_join(
                Policies::Table,
                Expr::col((Policies::Table, Policies::Id))
                    .equals((PrincipalPolicies::Table, PrincipalPolicies::PolicyId)),
            )
            .and_where(
                Expr::col((PrincipalPolicies::Table, PrincipalPolicies::PrincipalId))
                    .binary(BinOper::Equal, Expr::val(principal_id.as_uuid())),
            )
            .and_where(
                Expr::col((Policies::Table, Policies::OrgId))
                    .binary(BinOper::Equal, Expr::val(org_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        let rows: Vec<(Uuid, serde_json::Value)> =
            sqlx::query_as_with(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **tx)
                .await?;

        rows.into_iter()
            .map(|(policy_id, document)| {
                let policy_id = PolicyId::try_from(policy_id)
                    .map_err(|error| AuthError::Unexpected(Box::new(error)))?;

                Ok((policy_id, document))
            })
            .collect()
    }

    /// Insert a policy row with its strictly validated document.
    pub(crate) async fn insert_policy(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        policy_id: PolicyId,
        name: &str,
        document: &PolicyDocument,
    ) -> Result<()> {
        let document_json = document.to_json();

        let (sql, values) = Query::insert()
            .into_table(Policies::Table)
            .columns([
                Policies::OrgId,
                Policies::Id,
                Policies::Name,
                Policies::Document,
            ])
            .values_panic([
                org_id.as_uuid().into(),
                policy_id.as_uuid().into(),
                name.into(),
                document_json.into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        if let Err(error) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            if is_unique_violation(&error) {
                return Err(AuthError::Conflict);
            }

            return Err(error.into());
        }

        Ok(())
    }

    /// Assign a policy to a principal idempotently.
    pub(crate) async fn assign_policy(
        &self,
        tx: &mut PgTransaction<'_>,
        principal_id: PrincipalId,
        policy_id: PolicyId,
    ) -> Result<()> {
        let (sql, values) = Query::insert()
            .into_table(PrincipalPolicies::Table)
            .columns([PrincipalPolicies::PrincipalId, PrincipalPolicies::PolicyId])
            .values_panic([principal_id.as_uuid().into(), policy_id.as_uuid().into()])
            .on_conflict(
                OnConflict::columns([PrincipalPolicies::PrincipalId, PrincipalPolicies::PolicyId])
                    .do_nothing()
                    .to_owned(),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;

        Ok(())
    }

    /// Insert an org-scoped client binding.
    pub(crate) async fn insert_client(
        &self,
        tx: &mut PgTransaction<'_>,
        org_id: OrgId,
        client_id: ClientId,
        name: &ClientName,
        principal_id: PrincipalId,
        policy_id: Option<PolicyId>,
    ) -> Result<()> {
        let (sql, values) = Query::insert()
            .into_table(Clients::Table)
            .columns([
                Clients::OrgId,
                Clients::Id,
                Clients::Name,
                Clients::PrincipalId,
                Clients::PolicyId,
            ])
            .values_panic([
                org_id.as_uuid().into(),
                client_id.as_uuid().into(),
                name.as_str().into(),
                principal_id.as_uuid().into(),
                policy_id.map(|id| id.as_uuid()).into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        if let Err(error) = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await
        {
            if is_unique_violation(&error) {
                return Err(AuthError::Conflict);
            }

            return Err(error.into());
        }

        Ok(())
    }

    /// Load a live client by Cherry's client id.
    pub(crate) async fn find_client_by_id(
        &self,
        tx: &mut PgTransaction<'_>,
        client_id: ClientId,
    ) -> Result<Option<Client>> {
        let (sql, values) = Query::select()
            .column((Clients::Table, Clients::OrgId))
            .column((Clients::Table, Clients::Id))
            .column((Clients::Table, Clients::Name))
            .column((Clients::Table, Clients::PrincipalId))
            .column((Principals::Table, Principals::Subject))
            .column((Policies::Table, Policies::Document))
            .column((Clients::Table, Clients::CreatedAt))
            .column((Clients::Table, Clients::UpdatedAt))
            .from(Clients::Table)
            .inner_join(
                Principals::Table,
                Expr::col((Principals::Table, Principals::Id))
                    .equals((Clients::Table, Clients::PrincipalId)),
            )
            .left_join(
                Policies::Table,
                Expr::col((Policies::Table, Policies::Id))
                    .equals((Clients::Table, Clients::PolicyId)),
            )
            .and_where(
                Expr::col((Clients::Table, Clients::Id))
                    .binary(BinOper::Equal, Expr::val(client_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        let row = sqlx::query_as_with::<_, ClientRow, _>(AssertSqlSafe(sql.as_str()), values)
            .fetch_optional(&mut **tx)
            .await?;

        let Some(row) = row else {
            return Ok(None);
        };

        let mut scopes = match row.document {
            Some(document) => match PolicyDocument::from_json(&document)? {
                PolicyDocument::Scopes(scopes) => scopes,
                PolicyDocument::OrgAdmin => return Err(AuthError::InvalidClientPolicy),
            },
            None => Vec::new(),
        };

        // Principal-level capabilities selected for the client live in
        // `principal_scopes`, separate from its org-scoped managed policy.
        let principal_scopes = self.find_principal_scopes(tx, row.principal_id).await?;
        scopes.extend(principal_scopes);
        scopes.sort();

        Ok(Some(Client {
            org_id: row.org_id,
            id: row.id,
            name: row.name,
            principal_id: row.principal_id,
            subject: row.subject,
            scopes,
            created_at: row.created_at,
            updated_at: row.updated_at,
        }))
    }

    /// Live organizations for the requested ids, as `(id, name)`.
    ///
    /// Callers pass only the organizations they already know the principal
    /// can access, so this never scans the full organization table.
    pub(crate) async fn find_live_organizations_by_ids(
        &self,
        tx: &mut PgTransaction<'_>,
        org_ids: &[OrgId],
    ) -> Result<HashMap<OrgId, String>> {
        if org_ids.is_empty() {
            return Ok(HashMap::new());
        }

        let ids: Vec<Uuid> = org_ids.iter().map(OrgId::as_uuid).collect();

        let (sql, values) = Query::select()
            .columns([OrganizationTable::Id, OrganizationTable::Name])
            .from(OrganizationTable::Table)
            .and_where(Expr::col(OrganizationTable::Id).is_in(ids))
            .build_sqlx(PostgresQueryBuilder);

        let rows: Vec<(Uuid, String)> = sqlx::query_as_with(AssertSqlSafe(sql.as_str()), values)
            .fetch_all(&mut **tx)
            .await?;

        let mut organizations = HashMap::with_capacity(rows.len());

        for (id, name) in rows {
            let id = OrgId::try_from(id).map_err(|error| AuthError::Unexpected(Box::new(error)))?;
            organizations.insert(id, name);
        }

        Ok(organizations)
    }
}

/// Parse stored principal capability strings strictly, rejecting org scopes.
fn parse_principal_scopes(stored: Vec<String>) -> Result<HashSet<Scope>> {
    let mut scopes = HashSet::with_capacity(stored.len());

    for value in stored {
        let scope = Scope::from_str(&value)?;

        if !scope.is_principal_scope() {
            return Err(AuthError::InvalidScopes);
        }

        scopes.insert(scope);
    }

    Ok(scopes)
}

/// Parse stored org-scope strings strictly, rejecting principal capabilities.
fn parse_org_scope_values(stored: Vec<String>) -> Result<HashSet<Scope>> {
    let mut scopes = HashSet::with_capacity(stored.len());

    for value in stored {
        let scope = Scope::from_str(&value)?;

        if !scope.is_org_scope() {
            return Err(AuthError::InvalidScopes);
        }

        scopes.insert(scope);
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

        if !scope.is_org_scope() {
            return Err(AuthError::InvalidScopes);
        }

        orgs.entry(org_id).or_default().insert(scope);
    }

    Ok(orgs)
}

/// Merge direct grants and assigned policy documents into effective org access.
pub(crate) fn merge_org_access(
    direct: HashMap<OrgId, HashSet<Scope>>,
    policies: Vec<(OrgId, PolicyId, serde_json::Value)>,
) -> HashMap<OrgId, OrgAccess> {
    let mut access: HashMap<OrgId, OrgAccess> = direct
        .into_iter()
        .map(|(org_id, scopes)| {
            (
                org_id,
                OrgAccess {
                    org_admin: false,
                    scopes,
                },
            )
        })
        .collect();

    for (org_id, policy_id, document) in policies {
        match PolicyDocument::from_json(&document) {
            Ok(PolicyDocument::Scopes(scopes)) => {
                access.entry(org_id).or_default().scopes.extend(scopes);
            }

            Ok(PolicyDocument::OrgAdmin) => {
                let entry = access.entry(org_id).or_default();
                entry.org_admin = true;
                entry.scopes.extend(Scope::org_scopes());
            }

            Err(error) => {
                tracing::warn!(
                    %org_id,
                    %policy_id,
                    %error,
                    "ignoring invalid or unsupported stored policy document"
                );
            }
        }
    }

    access
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    #[test]
    fn parse_principal_scopes_accepts_only_principal_capabilities() {
        let parsed = parse_principal_scopes(vec!["organization_create".to_string()]).unwrap();

        assert_eq!(parsed, HashSet::from([Scope::OrganizationCreate]));
        assert!(parse_principal_scopes(vec!["views_read".to_string()]).is_err());
        assert!(parse_principal_scopes(vec!["not_a_scope".to_string()]).is_err());
    }

    #[test]
    fn parse_org_scopes_groups_rows_and_rejects_invalid_values() {
        let org = OrgId::new();
        let other = OrgId::new();

        let parsed = parse_org_scopes(vec![
            (org.as_uuid(), Scope::AppsRead.to_string()),
            (org.as_uuid(), Scope::ViewsRead.to_string()),
            (other.as_uuid(), Scope::AppsRead.to_string()),
        ])
        .unwrap();

        assert_eq!(
            parsed.get(&org),
            Some(&HashSet::from([Scope::AppsRead, Scope::ViewsRead]))
        );

        assert_eq!(parsed.get(&other), Some(&HashSet::from([Scope::AppsRead])));
        assert!(parse_org_scopes(vec![(org.as_uuid(), "not_a_scope".to_string())]).is_err());
        assert!(parse_org_scopes(vec![(Uuid::nil(), Scope::AppsRead.to_string())]).is_err());
    }

    #[test]
    fn merge_org_access_applies_org_admin_only_to_its_org() {
        let admin_org = OrgId::new();
        let scoped_org = OrgId::new();

        let merged = merge_org_access(
            HashMap::from([(scoped_org, HashSet::from([Scope::AppsRead]))]),
            vec![
                (
                    admin_org,
                    PolicyId::new(),
                    PolicyDocument::org_admin().to_json(),
                ),
                (
                    scoped_org,
                    PolicyId::new(),
                    PolicyDocument::scopes(vec![Scope::ViewsRead])
                        .unwrap()
                        .to_json(),
                ),
            ],
        );

        assert!(merged[&admin_org].org_admin);
        assert!(merged[&admin_org].has_scope(Scope::ViewsWrite));
        assert!(!merged[&scoped_org].org_admin);
        assert!(merged[&scoped_org].has_scope(Scope::AppsRead));
        assert!(merged[&scoped_org].has_scope(Scope::ViewsRead));
        assert!(!merged[&scoped_org].has_scope(Scope::ViewsWrite));
    }

    #[test]
    fn merge_org_access_ignores_invalid_policy_documents_fail_closed() {
        let invalid_only_org = OrgId::new();
        let direct_org = OrgId::new();

        let merged = merge_org_access(
            HashMap::from([(direct_org, HashSet::from([Scope::AppsRead]))]),
            vec![
                (
                    invalid_only_org,
                    PolicyId::new(),
                    serde_json::json!({
                        "version": 1,
                        "type": "org_admin",
                        "scopes": ["views_read"]
                    }),
                ),
                (
                    direct_org,
                    PolicyId::new(),
                    serde_json::json!({
                        "version": 99,
                        "type": "org_admin"
                    }),
                ),
            ],
        );

        assert!(!merged.contains_key(&invalid_only_org));
        assert!(!merged[&direct_org].org_admin);
        assert_eq!(merged[&direct_org].scopes, HashSet::from([Scope::AppsRead]));
    }
}
