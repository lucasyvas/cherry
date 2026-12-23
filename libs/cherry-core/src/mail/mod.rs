// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Local development mail infrastructure.
//!
//! Mail is a shared concern of the dev stack, not part of authentication. The
//! CLI bootstrap configures the local Zitadel instance to deliver its messages
//! to the Mailpit container.

#[cfg(feature = "cli")]
pub mod bootstrap;
