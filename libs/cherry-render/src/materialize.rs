// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Materialize a stored layout query: run it against the tenant database and
//! parse its JSON result into a typed [`SduiNode`] tree.

use cherry_sdui::{Catalogue, SduiNode};
use secrecy::SecretString;

use crate::error::Error;
use crate::params::Params;
use crate::result::Result;

/// Run a stored, read-only query against a tenant database and parse its
/// single JSON result column into a node tree, type-checked against the
/// catalogue. Any `{{name}}` tokens are bound from `params` (or the declared
/// defaults); a supplied parameter the query does not reference is rejected
/// rather than silently ignored.
///
/// The query runs fresh against the *pinned* catalogue (the version the layout
/// was generated against), so the returned tree is valid by construction; a
/// failure to run or parse it is an internal defect, not a client condition.
///
/// # Errors
///
/// Returns [`Error::Tool`] if the database cannot be reached, a parameter is
/// invalid, or the query does not return exactly one row with one JSON text
/// column, [`Error::UnusedParam`] if a supplied parameter is not referenced by
/// the query, [`Error::Serde`] if the column is not valid JSON, and
/// [`Error::Sdui`] if the result does not satisfy the catalogue.
pub async fn materialize(
    dialect: crate::config::Dialect,
    database_url: &SecretString,
    sql: &str,
    catalogue: &Catalogue,
    params: &Params,
) -> Result<SduiNode> {
    if let Some(param) = crate::params::unused_param(sql, dialect, params).map_err(Error::Tool)? {
        return Err(Error::UnusedParam { param });
    }

    let pool = crate::db::connect(database_url).await?;

    let json = crate::db::fetch_layout(&pool, sql, dialect, catalogue.params(), params)
        .await
        .map_err(Error::Tool)?;

    let value: serde_json::Value = serde_json::from_str(&json)?;

    Ok(catalogue.parse_node(&value)?)
}
