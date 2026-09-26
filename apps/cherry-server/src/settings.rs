// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Server configuration: the HTTP transport plus cherry-core's shared settings.
//! Values come from the process environment — moon populates it from the
//! workspace `.env` via `options.envFile` on the server tasks (see `moon.yml`);
//! there are no in-code defaults.

use serde::Deserialize;

use crate::error::Context;
use crate::result::Result;

/// The HTTP-only transport settings.
#[derive(Debug, Clone, Deserialize)]
struct Http {
    /// HTTP bind host.
    host: String,
    /// HTTP bind port.
    port: u16,
}

/// Runtime configuration.
#[derive(Debug, Clone)]
pub struct Config {
    /// HTTP bind host.
    pub host: String,
    /// HTTP bind port.
    pub port: u16,
    /// The shared app settings (database, secrets key, AI provider).
    pub core: cherry_core::Settings,
}

/// Load configuration from the (moon-provided) process environment. A missing
/// variable fails boot — config errors are loud.
pub fn load() -> Result<Config> {
    let http: Http = cherry_core::config::from_env().context("invalid HTTP configuration")?;
    let core = cherry_core::config::settings().context("invalid core configuration")?;

    Ok(Config {
        host: http.host,
        port: http.port,
        core,
    })
}
