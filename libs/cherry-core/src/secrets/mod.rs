// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Secrets domain: encrypted credentials, visible only to admin scope.
//!
//! Encryption is done by pgcrypto (`pgp_sym_encrypt`/`pgp_sym_decrypt`) with
//! the encryption key passed as a bind parameter on every operation. The
//! `SecretsService` owns the key and is the dependency the databases and
//! models services use — it has no router of its own (write-only, nothing
//! exposed over the API).

pub mod v1;

pub use v1::{Name, Secret, SecretId, SecretValue, SecretsError, SecretsService};
