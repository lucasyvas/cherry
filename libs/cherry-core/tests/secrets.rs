// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets service integration, inside a scoped transaction that is never
//! committed.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "integration test assertions"
)]

mod utils;

use cherry_core::db::Actor;
use cherry_core::secrets::Name;
use cherry_core::{SecretId, SecretValue};
use secrecy::ExposeSecret;
use utils::Harness;

#[tokio::test]
async fn decrypts_a_stored_secret() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let id = SecretId::new();
    let name = Name::try_from("stored-secret").unwrap();
    let value = SecretValue::from("secret-value".to_owned());

    let services = session.services;
    let tx = &mut session.tx;

    {
        let mut admin = tx.as_admin();

        services
            .secrets
            .store(Some(&mut admin), Actor::System, id, name, value)
            .await
            .unwrap();
    }

    let mut admin = tx.as_admin();

    let stored = services
        .secrets
        .decrypt_by_id(Some(&mut admin), Actor::System, id)
        .await
        .unwrap()
        .expect("the secret is readable inside the transaction");

    assert_eq!(stored.value.expose_secret(), "secret-value");
}

#[tokio::test]
async fn updates_a_secret_value() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let id = SecretId::new();

    let services = session.services;
    let tx = &mut session.tx;

    {
        let mut admin = tx.as_admin();

        services
            .secrets
            .store(
                Some(&mut admin),
                Actor::System,
                id,
                Name::try_from("updated-secret").unwrap(),
                SecretValue::from("old-value".to_owned()),
            )
            .await
            .unwrap();
    }

    {
        let mut admin = tx.as_admin();

        services
            .secrets
            .update_value(
                Some(&mut admin),
                Actor::System,
                id,
                SecretValue::from("new-value".to_owned()),
            )
            .await
            .unwrap();
    }

    let mut admin = tx.as_admin();

    let stored = services
        .secrets
        .decrypt_by_id(Some(&mut admin), Actor::System, id)
        .await
        .unwrap()
        .expect("the secret is readable inside the transaction");

    assert_eq!(stored.value.expose_secret(), "new-value");
}

#[tokio::test]
async fn rejects_updating_an_unknown_secret() {
    let harness = Harness::new().await;
    let mut session = harness.session().await;

    let services = session.services;
    let tx = &mut session.tx;
    let mut admin = tx.as_admin();

    let missing = services
        .secrets
        .update_value(
            Some(&mut admin),
            Actor::System,
            SecretId::new(),
            SecretValue::from("value".to_owned()),
        )
        .await;

    assert!(missing.is_err());
}
