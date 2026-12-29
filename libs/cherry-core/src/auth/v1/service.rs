// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Auth service: resolves verified external subjects to Cherry principals,
//! seeds the configured admin subject, assigns default policies, and manages
//! org-scoped grants.

use ::uuid::Uuid;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::OrgId;
use crate::auth::v1::error::AuthError;
use crate::auth::v1::model::{AuthenticatedPrincipal, PrincipalClaims, StoredPrincipal};
use crate::auth::v1::repository::AuthRepository;
use crate::auth::v1::schema::{PrincipalId, Scope, Subject};
use crate::db::{Actor, Tx};

/// The auth domain service.
pub struct AuthService {
    repository: AuthRepository,
}

impl AuthService {
    /// Build the service over its repository.
    pub(crate) fn new(repository: AuthRepository) -> Arc<Self> {
        Arc::new(Self { repository })
    }

    /// Seed the configured admin subject on startup: ensure its principal row
    /// exists and grant the global `admin` claim. Idempotent for the same
    /// subject and safe with other admins present; multiple principals may
    /// hold the admin claim.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn seed_admin(&self, actor: Actor, subject: &Subject) -> Result<(), AuthError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let principal = self.ensure_principal(raw, subject).await?;
        self.repository.grant_admin(raw, principal.id).await?;

        tx.commit().await?;

        Ok(())
    }

    /// Resolve the principal for a verified subject, provisioning the
    /// principal row when this is its first authentication. Claims are always
    /// loaded from the database exactly as for every other principal.
    ///
    /// Policy attachment is not implicit in authentication: callers that want
    /// default policies applied (such as `/v1/auth/me` during sign-in) invoke
    /// [`Self::assign_default_policies`] explicitly.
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

        let principal = self.ensure_principal(raw, subject).await?;
        let admin = self.repository.find_admin_claim(raw, principal.id).await?;
        let claims = PrincipalClaims { admin };

        tx.commit().await?;

        let id = PrincipalId::try_from(principal.id)
            .map_err(|err| AuthError::Unexpected(Box::new(err)))?;

        Ok(AuthenticatedPrincipal::new(id, principal.subject, claims))
    }

    /// Idempotently assign every live default policy to a principal.
    ///
    /// Callers are responsible for invoking this only for non-admin principals
    /// that are establishing access, such as the `/v1/auth/me` bootstrap.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure.
    pub async fn assign_default_policies(
        &self,
        actor: Actor,
        principal_id: PrincipalId,
    ) -> Result<(), AuthError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        self.repository
            .assign_default_policies(raw, principal_id.as_uuid())
            .await?;

        tx.commit().await?;

        Ok(())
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
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        self.repository
            .insert_grant_scopes(raw, principal_id.as_uuid(), org_id.as_uuid(), scopes)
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
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        self.repository
            .delete_grant_scopes(raw, principal_id.as_uuid(), org_id.as_uuid(), scopes)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Load a principal's effective scopes for an organization: direct grants
    /// unioned with scopes from assigned live policies.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure or a malformed
    /// stored scope.
    pub async fn org_scopes(
        &self,
        actor: Actor,
        principal_id: PrincipalId,
        org_id: OrgId,
    ) -> Result<HashSet<Scope>, AuthError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let mut scopes = self
            .repository
            .find_grant_scopes(raw, principal_id.as_uuid(), org_id.as_uuid())
            .await?;

        scopes.extend(
            self.repository
                .find_policy_scopes(raw, principal_id.as_uuid(), org_id.as_uuid())
                .await?,
        );

        tx.commit().await?;

        Ok(scopes)
    }

    /// Load every organization's effective scopes for a principal: direct
    /// grants unioned with scopes from assigned live policies, grouped by
    /// organization.
    ///
    /// # Errors
    ///
    /// Returns [`AuthError::Unexpected`] on database failure or a malformed
    /// stored scope.
    pub async fn all_org_scopes(
        &self,
        actor: Actor,
        principal_id: PrincipalId,
    ) -> Result<HashMap<OrgId, HashSet<Scope>>, AuthError> {
        let mut tx = Tx::admin(self.repository.pool(), actor, None).await?;
        let raw = tx.inner().await?;

        let mut orgs = self
            .repository
            .find_all_grant_scopes(raw, principal_id.as_uuid())
            .await?;

        for (org_id, scopes) in self
            .repository
            .find_all_policy_scopes(raw, principal_id.as_uuid())
            .await?
        {
            orgs.entry(org_id).or_default().extend(scopes);
        }

        tx.commit().await?;

        Ok(orgs)
    }

    /// Find the live principal for `subject`, inserting and re-reading it when
    /// absent. A concurrent first insert may win; the second read returns the
    /// winning row so both requests resolve to the same principal.
    async fn ensure_principal(
        &self,
        tx: &mut sqlx::postgres::PgTransaction<'_>,
        subject: &Subject,
    ) -> Result<StoredPrincipal, AuthError> {
        if let Some(principal) = self.repository.find_live_by_subject(tx, subject).await? {
            return Ok(principal);
        }

        self.repository
            .insert_principal(tx, Uuid::now_v7(), subject)
            .await?;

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

        assert!(service.seed_admin(actor, &subject).await.is_err());
        assert!(service.resolve(actor, &subject).await.is_err());

        assert!(
            service
                .assign_default_policies(actor, principal_id)
                .await
                .is_err()
        );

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
                .org_scopes(actor, principal_id, org_id)
                .await
                .is_err()
        );

        assert!(service.all_org_scopes(actor, principal_id).await.is_err());
    }
}
