// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets models: the public secret representation, converted from the
//! `vw_secrets` view's row entities (see [`crate::secrets::v1::schema`]). Secrets
//! are write-only over the API — the databases and models services work with
//! this type internally, and nothing here is ever serialized.

use time::OffsetDateTime;

use crate::secrets::v1::schema::{self, Name, SecretId};

pub use crate::secrets::v1::schema::SecretValue;

/// A decrypted secret as the services work with it: the stored metadata plus
/// the plaintext wrapped in a [`SecretValue`]. The plaintext never leaves this
/// domain unwrapped; consumers expose it only at the point of use.
#[derive(Debug)]
pub struct Secret {
    /// The secret's stable identifier (v7).
    pub id: SecretId,
    /// A name identifying the secret (e.g. `database_url`).
    pub name: Name,
    /// The decrypted plaintext (redacted from `Debug`/`Display`).
    pub value: SecretValue,
    /// Row creation time.
    pub created_at: OffsetDateTime,
    /// Row last-update time.
    pub updated_at: OffsetDateTime,
}

impl Secret {
    /// Build a to-be-encrypted secret: a fresh id, the label, and the wrapped
    /// value.
    pub fn new(id: SecretId, name: Name, value: SecretValue) -> Self {
        Self {
            id,
            name,
            value,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        }
    }
}

impl From<schema::Secret> for Secret {
    fn from(secret: schema::Secret) -> Self {
        Self {
            id: secret.id,
            name: secret.name,
            value: secret.value,
            created_at: secret.created_at,
            updated_at: secret.updated_at,
        }
    }
}
