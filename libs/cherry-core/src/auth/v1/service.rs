// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth service: resolves verified external subjects to Cherry principals,
//! seeds the configured admin subject, evaluates org access, and creates
//! organization policies and client bindings.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::OrgId;
use crate::auth::v1::error::AuthError;

use crate::auth::v1::model::{
    AccessibleOrganization, AuthenticatedPrincipal, Client, OrgAccess, PolicyDocument,
    PrincipalClaims, StoredPrincipal,
};

use crate::auth::v1::repository::{AuthRepository, merge_org_access};

use crate::auth::v1::schema::{
    CLIENT_POLICY_NAME_PREFIX, ClientId, ClientName, ORG_ADMIN_POLICY_NAME, PolicyId, PrincipalId,
    Scope, Subject,
};

use crate::db::{Actor, AdminTx, Tx};

/// The auth domain service.
pub struct AuthService {
    repository: AuthRepository,
}

impl AuthService {
    /// Build the service over its repository.
    pub(crate) fn new(repository: AuthRepository) -> Arc<Self> {
        Arc::new(Self { repository })
    }

    /// Seed the configured admin subject on startup: ensure its user principal
    /// exists, grant the global `admin` claim, and assign the live default
    /// organization's `org_admin` policy. Idempotent and safe with multiple
    /// admins.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn seed_admin(&self, actor: Actor, subject: &Subject) -> Result<(), AuthError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let principal = self.ensure_user_principal(raw, subject).await?;

        self.repository.grant_admin(raw, principal.id).await?;

        self.repository
            .assign_default_org_admin(raw, principal.id)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Resolve the user principal for a verified subject, provisioning it with
    /// the default `organization_create` capability on first authentication.
    /// Only identity and the admin claim are loaded; principal capabilities are
    /// fetched on demand. Client principals are provisioned separately with
    /// exactly their selected scopes.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn resolve(
        &self,
        actor: Actor,
        subject: &Subject,
    ) -> Result<AuthenticatedPrincipal, AuthError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let principal = self.ensure_user_principal(raw, subject).await?;
        let admin = self.repository.find_admin_claim(raw, principal.id).await?;
        let claims = PrincipalClaims { admin };

        tx.commit().await?;

        Ok(AuthenticatedPrincipal::new(
            principal.id,
            principal.subject,
            claims,
        ))
    }

    /// Whether the principal can create organizations. Global admins bypass
    /// the capability lookup; everyone else is checked against their stored
    /// principal capabilities.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn can_create_organization(
        &self,
        actor: Actor,
        principal: &AuthenticatedPrincipal,
    ) -> Result<bool, AuthError> {
        if principal.is_admin() {
            return Ok(true);
        }

        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let scopes = self
            .repository
            .find_principal_scopes(raw, principal.id())
            .await?;

        tx.commit().await?;

        Ok(scopes.contains(&Scope::OrganizationCreate))
    }

    /// Add `scopes` to a principal's grant for `org_id`. The operation is
    /// additive and idempotent: existing scopes are preserved.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn grant_scopes(
        &self,
        actor: Actor,
        principal_id: PrincipalId,
        org_id: OrgId,
        scopes: &HashSet<Scope>,
    ) -> Result<(), AuthError> {
        if scopes.iter().any(|scope| !scope.is_org_scope()) {
            return Err(AuthError::InvalidScopes);
        }

        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        self.repository
            .insert_grant_scopes(raw, principal_id, org_id, scopes)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Remove `scopes` from a principal's grant for `org_id`. Other scopes
    /// are preserved.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn revoke_scopes(
        &self,
        actor: Actor,
        principal_id: PrincipalId,
        org_id: OrgId,
        scopes: &HashSet<Scope>,
    ) -> Result<(), AuthError> {
        if scopes.iter().any(|scope| !scope.is_org_scope()) {
            return Err(AuthError::InvalidScopes);
        }

        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        self.repository
            .delete_grant_scopes(raw, principal_id, org_id, scopes)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Load a principal's effective access for one organization.
    ///
    /// An assigned live `org_admin` policy short-circuits to wildcard access
    /// without loading direct grant scopes. Otherwise only direct grants and
    /// assigned policy documents for this organization are evaluated; invalid
    /// stored policy documents fail closed for that policy and are logged.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn org_access(
        &self,
        actor: Actor,
        principal_id: PrincipalId,
        org_id: OrgId,
    ) -> Result<Option<OrgAccess>, AuthError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let policies = self
            .repository
            .find_policy_assignments_for_org(raw, principal_id, org_id)
            .await?;

        let mut scoped_policies = Vec::new();

        for (policy_id, document) in policies {
            match PolicyDocument::from_json(&document) {
                Ok(PolicyDocument::OrgAdmin) => {
                    tx.commit().await?;

                    return Ok(Some(OrgAccess::admin()));
                }

                Ok(PolicyDocument::Scopes(_)) => {
                    scoped_policies.push((org_id, policy_id, document));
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

        let direct_scopes = self
            .repository
            .find_grant_scopes_for_org(raw, principal_id, org_id)
            .await?;

        let mut direct = HashMap::new();

        if !direct_scopes.is_empty() {
            direct.insert(org_id, direct_scopes);
        }

        let mut access = merge_org_access(direct, scoped_policies);

        tx.commit().await?;

        Ok(access.remove(&org_id))
    }

    /// Whether an authenticated principal may administer an organization:
    /// global admins always may, and other principals may when assigned the
    /// organization's `org_admin` policy.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn can_administer_org(
        &self,
        actor: Actor,
        principal: &AuthenticatedPrincipal,
        org_id: OrgId,
    ) -> Result<bool, AuthError> {
        if principal.is_admin() {
            return Ok(true);
        }

        Ok(self
            .org_access(actor, principal.id(), org_id)
            .await?
            .is_some_and(|access| access.org_admin))
    }

    /// Organizations where the principal has explicit effective access, with
    /// their names, `org_admin` flags, and scopes.
    ///
    /// Global admins get no organizations here: their global flag is a
    /// separate bypass, so `/v1/auth/me` does not load or synthesize an
    /// all-tenant list. Org-admin organizations are loaded without loading
    /// their direct grant scopes; only scoped organization entries load scope
    /// rows. Organization names are loaded only for the resulting accessible
    /// ids.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn accessible_organizations(
        &self,
        actor: Actor,
        principal: &AuthenticatedPrincipal,
    ) -> Result<Vec<AccessibleOrganization>, AuthError> {
        if principal.is_admin() {
            return Ok(Vec::new());
        }

        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let policies = self
            .repository
            .find_policy_assignments(raw, principal.id())
            .await?;

        let mut admin_orgs = HashSet::new();
        let mut scoped_policies = Vec::new();

        for (org_id, policy_id, document) in policies {
            match PolicyDocument::from_json(&document) {
                Ok(PolicyDocument::OrgAdmin) => {
                    admin_orgs.insert(org_id);
                }

                Ok(PolicyDocument::Scopes(_)) => {
                    scoped_policies.push((org_id, policy_id, document));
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

        let admin_org_ids: Vec<OrgId> = admin_orgs.iter().copied().collect();

        let direct = self
            .repository
            .find_grant_scopes_excluding(raw, principal.id(), &admin_org_ids)
            .await?;

        let mut access = merge_org_access(direct, scoped_policies);

        for org_id in &admin_orgs {
            access.insert(*org_id, OrgAccess::admin());
        }

        let org_ids: Vec<OrgId> = access
            .iter()
            .filter(|(_, access)| access.org_admin || !access.scopes.is_empty())
            .map(|(org_id, _)| *org_id)
            .collect();

        let organizations = self
            .repository
            .find_live_organizations_by_ids(raw, &org_ids)
            .await?;

        let mut accessible = Vec::with_capacity(organizations.len());

        for (organization_id, access) in access {
            if !access.org_admin && access.scopes.is_empty() {
                continue;
            }

            let Some(name) = organizations.get(&organization_id) else {
                continue;
            };

            let mut scopes: Vec<Scope> = access.scopes.into_iter().collect();

            scopes.sort();

            accessible.push(AccessibleOrganization {
                organization_id,
                name: name.clone(),
                org_admin: access.org_admin,
                scopes,
            });
        }

        tx.commit().await?;

        accessible.sort_by(|left, right| {
            right
                .organization_id
                .as_uuid()
                .cmp(&left.organization_id.as_uuid())
        });

        Ok(accessible)
    }

    /// Create an organization's system `org_admin` policy and assign it to
    /// the creator, optionally inside a caller's admin transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn create_org_admin_policy(
        &self,
        tx: Option<&mut AdminTx<'_, '_>>,
        actor: Actor,
        org_id: OrgId,
        creator: PrincipalId,
    ) -> Result<PolicyId, AuthError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, tx).await?;
        let raw = tx.inner().await?;

        let policy_id = PolicyId::new();

        self.repository
            .insert_policy(
                raw,
                org_id,
                policy_id,
                ORG_ADMIN_POLICY_NAME,
                &PolicyDocument::org_admin(),
            )
            .await?;

        self.repository
            .assign_policy(raw, creator, policy_id)
            .await?;

        tx.commit().await?;

        Ok(policy_id)
    }

    /// Create a client binding with exactly the caller-selected `scopes`:
    /// insert its dedicated principal and selected principal capabilities,
    /// create an org `scopes` policy only for selected org scopes, and insert
    /// the client record in one transaction.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::InvalidScopes`] for an empty, duplicate, or
    /// non-assignable scope set; [`AuthError::Conflict`] when the external
    /// subject or client name is already bound; [`AuthError::Unexpected`] on
    /// database failure.
    pub async fn create_client(
        &self,
        actor: Actor,
        org_id: OrgId,
        name: ClientName,
        subject: Subject,
        scopes: Vec<Scope>,
    ) -> Result<Client, AuthError> {
        let mut seen = HashSet::with_capacity(scopes.len());

        for &scope in &scopes {
            if !Scope::client_assignable().contains(&scope) || !seen.insert(scope) {
                return Err(AuthError::InvalidScopes);
            }
        }

        if scopes.is_empty() {
            return Err(AuthError::InvalidScopes);
        }

        let (principal_scopes, org_scopes): (Vec<Scope>, Vec<Scope>) = scopes
            .into_iter()
            .partition(|scope| scope.is_principal_scope());

        let document = if org_scopes.is_empty() {
            None
        } else {
            Some(PolicyDocument::scopes(org_scopes).map_err(|_| AuthError::InvalidScopes)?)
        };

        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let principal_id = PrincipalId::new();

        let inserted = self
            .repository
            .insert_principal(raw, principal_id, &subject)
            .await?;

        if !inserted {
            return Err(AuthError::Conflict);
        }

        for scope in principal_scopes {
            self.repository
                .insert_principal_scope(raw, principal_id, scope)
                .await?;
        }

        let client_id = ClientId::new();

        let policy_id = if let Some(document) = document {
            let policy_id = PolicyId::new();
            let policy_name = format!("{CLIENT_POLICY_NAME_PREFIX}{client_id}");

            self.repository
                .insert_policy(raw, org_id, policy_id, &policy_name, &document)
                .await?;

            self.repository
                .assign_policy(raw, principal_id, policy_id)
                .await?;

            Some(policy_id)
        } else {
            None
        };

        self.repository
            .insert_client(raw, org_id, client_id, &name, principal_id, policy_id)
            .await?;

        let client = self
            .repository
            .find_client_by_id(raw, client_id)
            .await?
            .ok_or(sqlx::Error::RowNotFound)?;

        tx.commit().await?;

        Ok(client)
    }

    /// Ensure a user principal exists for `subject`, granting the default
    /// `organization_create` capability when this call created it. Client
    /// creation inserts its principal directly with only selected scopes.
    async fn ensure_user_principal(
        &self,
        tx: &mut sqlx::postgres::PgTransaction<'_>,
        subject: &Subject,
    ) -> Result<StoredPrincipal, AuthError> {
        if let Some(principal) = self.repository.find_live_by_subject(tx, subject).await? {
            return Ok(principal);
        }

        let id = PrincipalId::new();
        let inserted = self.repository.insert_principal(tx, id, subject).await?;

        if inserted {
            self.repository
                .insert_principal_scope(tx, id, Scope::OrganizationCreate)
                .await?;
        }

        self.repository
            .find_live_by_subject(tx, subject)
            .await?
            .ok_or(sqlx::Error::RowNotFound)
            .map_err(AuthError::from)
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn operations_surface_transaction_start_errors() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
            .unwrap();

        let service = AuthService::new(AuthRepository::new(pool));
        let actor = Actor::System;
        let subject = Subject::try_from("subject").unwrap();
        let principal_id = PrincipalId::new();
        let org_id = OrgId::new();
        let scopes = HashSet::new();
        let principal_only = HashSet::from([Scope::OrganizationCreate]);

        assert!(service.seed_admin(actor, &subject).await.is_err());

        assert!(matches!(
            service
                .grant_scopes(actor, principal_id, org_id, &principal_only)
                .await,
            Err(AuthError::InvalidScopes)
        ));

        assert!(matches!(
            service
                .revoke_scopes(actor, principal_id, org_id, &principal_only)
                .await,
            Err(AuthError::InvalidScopes)
        ));

        assert!(service.resolve(actor, &subject).await.is_err());

        assert!(
            service
                .grant_scopes(actor, principal_id, org_id, &scopes)
                .await
                .is_err()
        );

        assert!(
            service
                .revoke_scopes(actor, principal_id, org_id, &scopes)
                .await
                .is_err()
        );

        assert!(
            service
                .org_access(actor, principal_id, org_id)
                .await
                .is_err()
        );

        let principal =
            AuthenticatedPrincipal::new(principal_id, subject.clone(), PrincipalClaims::default());

        let admin = AuthenticatedPrincipal::new(
            principal_id,
            subject.clone(),
            PrincipalClaims { admin: Some(true) },
        );

        assert!(
            service
                .can_administer_org(actor, &admin, org_id)
                .await
                .unwrap()
        );

        assert!(
            service
                .accessible_organizations(actor, &admin)
                .await
                .unwrap()
                .is_empty()
        );

        assert!(
            service
                .accessible_organizations(actor, &principal)
                .await
                .is_err()
        );

        assert!(
            service
                .create_org_admin_policy(None, actor, org_id, principal_id)
                .await
                .is_err()
        );

        assert!(
            service
                .create_client(
                    actor,
                    org_id,
                    ClientName::try_from("client").unwrap(),
                    subject.clone(),
                    vec![Scope::AppsRead],
                )
                .await
                .is_err()
        );

        for scopes in [vec![], vec![Scope::AppsRead, Scope::AppsRead]] {
            assert!(matches!(
                service
                    .create_client(
                        actor,
                        org_id,
                        ClientName::try_from("invalid-client").unwrap(),
                        subject.clone(),
                        scopes,
                    )
                    .await,
                Err(AuthError::InvalidScopes)
            ));
        }
    }
}
