// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Model binding fixtures.

use cherry_core::db::{Actor, ScopedTx, Tx};
use cherry_core::{Model, ModelName, OpenAiUrl, OrgId, SecretValue, V1Services};

use super::Session;
use super::fixtures::unique;

/// Model binding fixtures over the session's transaction.
pub struct Models<'s, 'h> {
    services: &'h V1Services,
    org: OrgId,
    tx: &'s mut Tx<'h, ScopedTx<'h>>,
}

impl<'h> Session<'h> {
    /// Model binding fixtures.
    pub fn models(&mut self) -> Models<'_, 'h> {
        Models {
            services: self.services,
            org: self.org,
            tx: &mut self.tx,
        }
    }
}

impl Models<'_, '_> {
    /// Create a model binding, with an auto-generated name.
    pub async fn create_model(&mut self) -> Model {
        self.create_model_named(&unique("model")).await
    }

    /// Create a model binding under an explicit name.
    pub async fn create_model_named(&mut self, name: &str) -> Model {
        let services = self.services;
        let org = self.org;

        services
            .models
            .create(
                Some(self.tx.as_scoped()),
                Actor::System,
                org,
                ModelName::try_from(name).unwrap(),
                OpenAiUrl::try_from("http://localhost:8080/v1").unwrap(),
                SecretValue::from("sk-model-key".to_owned()),
            )
            .await
            .unwrap()
    }
}
