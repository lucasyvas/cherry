// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Materialize a stored A2UI layout: run its read-only data query against the
//! tenant database, compose the data model (`/data` + `/ui`), validate the
//! pinned surface, and return a complete rendered surface.

use cherry_a2ui::{Catalog, RenderedSurface, SurfaceLayout};
use secrecy::SecretString;

use crate::error::Error;
use crate::params::Params;
use crate::result::Result;

/// Run a stored, read-only query against a tenant database, parse its single
/// JSON result column, and combine it with the stored A2UI surface and the
/// current filter values into a complete [`RenderedSurface`].
///
/// Any `{{name}}` tokens are bound from `params` (or the declared defaults); a
/// supplied parameter the query does not reference is rejected rather than
/// silently ignored. The surface is validated against the *pinned* catalog (the
/// version it was generated against), so a malformed stored layout is an
/// internal defect, not a client condition.
///
/// # Errors
///
/// Returns [`Error::Tool`] if the database cannot be reached, a parameter is
/// invalid, or the query does not return exactly one row with one JSON text
/// column, [`Error::UnusedParam`] if a supplied parameter is not referenced by
/// the query, [`Error::Serde`] if the column is not valid JSON, and
/// [`Error::A2ui`] if the query values or stored surface do not satisfy the
/// catalog.
pub async fn materialize(
    dialect: crate::config::Dialect,
    database_url: &SecretString,
    sql: &str,
    layout: &SurfaceLayout,
    catalog: &Catalog,
    params: &Params,
) -> Result<RenderedSurface> {
    if let Some(param) = crate::params::unused_param(sql, dialect, params).map_err(Error::Tool)? {
        return Err(Error::UnusedParam { param });
    }

    catalog.validate_surface(layout)?;

    let pool = crate::db::connect(database_url).await?;

    let json = crate::db::fetch_data(&pool, sql, dialect, catalog.params(), params)
        .await
        .map_err(Error::Tool)?;

    let data: serde_json::Value = serde_json::from_str(&json)?;
    let data_model = layout.compose_data_model(catalog, Some(data), params)?;

    Ok(RenderedSurface::new(
        catalog.catalog_id(),
        layout.components.clone(),
        data_model,
    ))
}
