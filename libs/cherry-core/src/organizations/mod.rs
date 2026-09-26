// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations domain: the tenants.

pub mod v1;

pub use v1::{Name, Organization, OrganizationsError, OrganizationsService};
