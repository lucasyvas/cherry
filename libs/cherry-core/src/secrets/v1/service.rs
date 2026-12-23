// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets service: encrypted writes, decryption reads, and in-place
//! re-encryption — a leaf over the secrets repository (which owns the pool
//! and the encryption key). The databases and models services depend on this
//! service (secrets is the cross-cutting import). Each method operates
//! with-or-accepts an optional admin transaction: `None` lazily begins one,
//! `Some(&mut tx)` runs inside the caller's.

use std::sync::Arc;

use crate::db::{Actor, AdminTx, Tx};
use crate::secrets::v1::error::SecretsError;
use crate::secrets::v1::model;
use crate::secrets::v1::repository::SecretsRepository;
use crate::secrets::v1::schema::{Name, SecretId, SecretValue};

/// The service's result channel: the secrets domain's error.
type Result<T> = std::result::Result<T, SecretsError>;

/// The secrets domain service.
pub struct SecretsService {
    repository: SecretsRepository,
}

impl SecretsService {
    /// Build the service over its repository (which owns the pool and the
    /// encryption key).
    pub(crate) fn new(repository: SecretsRepository) -> Arc<Self> {
        Arc::new(Self { repository })
    }

    /// Upsert an encrypted secret at an explicit id and name (admin scope),
    /// returning the id. The name is the caller's label for the value.
    pub async fn store(
        &self,
        tx: Option<&mut AdminTx<'_, '_>>,
        actor: Actor,
        id: SecretId,
        name: Name,
        value: SecretValue,
    ) -> Result<SecretId> {
        let secret = model::Secret::new(id, name, value);
        let mut tx = Tx::admin(self.repository.pool(), actor, tx).await?;

        self.repository.upsert(tx.inner().await?, &secret).await?;

        tx.commit().await?;

        Ok(id)
    }

    /// Re-encrypt a secret's value in place (admin scope) — used when a
    /// registration updates an existing definition, so `secret_id` stays
    /// stable and no orphaned secret is left behind.
    pub async fn update_value(
        &self,
        tx: Option<&mut AdminTx<'_, '_>>,
        actor: Actor,
        id: SecretId,
        value: SecretValue,
    ) -> Result<()> {
        let mut tx = Tx::admin(self.repository.pool(), actor, tx).await?;

        self.repository
            .update_value(tx.inner().await?, id, value)
            .await?;

        tx.commit().await?;

        Ok(())
    }

    /// Decrypt a secret by id (admin scope). The plaintext comes back wrapped
    /// in a [`SecretValue`].
    pub async fn decrypt_by_id(
        &self,
        tx: Option<&mut AdminTx<'_, '_>>,
        actor: Actor,
        id: SecretId,
    ) -> Result<Option<model::Secret>> {
        let mut tx = Tx::admin(self.repository.pool(), actor, tx).await?;
        let secret = self.repository.decrypt_by_id(tx.inner().await?, id).await?;

        tx.commit().await?;

        Ok(secret)
    }
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;
    use secrecy::SecretString;
    use std::time::Duration;

    #[tokio::test]
    async fn operations_surface_transaction_start_errors() {
        let pool = sqlx::postgres::PgPoolOptions::new()
            .acquire_timeout(Duration::from_millis(50))
            .connect_lazy("postgres://user:pass@127.0.0.1:1/none")
            .unwrap();

        let service = SecretsService::new(SecretsRepository::new(
            pool,
            SecretString::from("test-encryption-key"),
        ));

        let actor = Actor::System;
        let id = SecretId::new();
        let name = Name::try_from("name").unwrap();
        let value = SecretValue::from("value");

        assert!(
            service
                .store(None, actor, id, name, value.clone())
                .await
                .is_err()
        );

        assert!(service.update_value(None, actor, id, value).await.is_err());
        assert!(service.decrypt_by_id(None, actor, id).await.is_err());
    }
}
