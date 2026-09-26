// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Databases domain: an org's reusable database definitions.
//!
//! Each definition is org-scoped metadata (id, name, schema, dialect); the
//! credentials live in the secrets store, referenced via
//! `vw_databases.secret_id`. Views bind the definition their query runs
//! against — there is no app binding and no default database.

pub mod v1;

pub use v1::{
    Connection, ConnectionUrl, Database, DatabaseId, DatabasesError, DatabasesService, Name, Schema,
};
