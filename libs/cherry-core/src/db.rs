// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Scoped transactions: typed wrappers that apply the RLS session variables
//! (`app.organization_id`) to a held transaction.
//!
//! Three types, one root:
//!
//! - [`ScopedTx`] — the composite root a call holds when it needs more than
//!   one scope. `begin` **always implies org**; [`ScopedTx::as_org`] and
//!   [`ScopedTx::as_admin`] derive org-scoped and admin-scoped views of the
//!   *same* transaction, so a call dips into the admin-only secrets store and
//!   returns to its org reads on one connection with one commit.
//! - [`OrgTx`] / [`AdminTx`] — full-lifecycle scoped transactions (begin,
//!   inner, commit) with **no conversion**: an org transaction can never
//!   become admin, and an admin transaction can never upcast to org. They are
//!   the parameter types services declare (`Option<&mut OrgTx>` /
//!   `Option<&mut AdminTx>`), begun fresh or borrowed from a [`ScopedTx`].
//!
//! Services operate with-or-accept a scoped transaction (`None` lazily begins
//! one, `Some(&mut tx)` runs inside the caller's) via the [`Tx`] guard, which
//! commits only when the call created the transaction. Repositories take the
//! raw `&mut PgTransaction` (via `inner()`) and are scope-agnostic — RLS on
//! the scoped transaction is the containment.

use sea_query::{Alias, Expr, Func, IntoIden, PostgresQueryBuilder, Query, SimpleExpr};
use sea_query_sqlx::{SqlxBinder, SqlxValues};
use sqlx::postgres::PgTransaction;
use sqlx::{AssertSqlSafe, PgPool, Row};
use std::error::Error as StdError;

use crate::auth::PrincipalId;
use crate::error::Error;
use crate::pagination::Keyset;
use crate::utils::uuid;

uuid::newtype! {
    /// An organization's stable identifier.
    OrgId
}

impl Keyset for OrgId {
    const KIND: &'static str = "organizations.by_id";
}

/// A result with the transaction-layer error.
type Result<T> = std::result::Result<T, Error>;

/// Who a transaction's writes are attributed to in the audit columns.
///
/// `System` is the seeded system principal and is used by migrations, seeding,
/// and background work without a requester. `Principal` is the authenticated
/// Cherry principal resolved from the external identity provider. The actor is
/// set in the transaction-local `app.principal_id` session variable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Actor {
    /// The seeded system principal.
    #[default]
    System,
    /// An authenticated Cherry principal.
    Principal(PrincipalId),
}

impl Actor {
    /// The value written to `app.principal_id`; empty selects the system
    /// principal via the audit trigger's `COALESCE`.
    fn session_value(self) -> String {
        match self {
            Actor::System => String::new(),
            Actor::Principal(principal_id) => principal_id.to_string(),
        }
    }
}

/// Transaction-layer errors: unexpected failures of the scoped-transaction
/// machinery (`begin`, `commit`, `apply_session_vars`).
#[derive(Debug, Error)]
pub enum Error {
    /// An unexpected failure.
    #[error("an unexpected error occurred")]
    Unexpected(#[source] Box<dyn StdError + Send + Sync>),
}

impl From<sqlx::Error> for Error {
    fn from(err: sqlx::Error) -> Self {
        Self::Unexpected(Box::new(err))
    }
}

/// A unique constraint rejected the write (`23505`).
pub(crate) fn is_unique_violation(err: &sqlx::Error) -> bool {
    has_sqlstate(err, "23505")
}

/// A referenced row is missing (`23503`).
pub(crate) fn is_fk_violation(err: &sqlx::Error) -> bool {
    has_sqlstate(err, "23503")
}

/// A soft-delete guard refused the write (`23001`).
pub(crate) fn is_restrict_violation(err: &sqlx::Error) -> bool {
    has_sqlstate(err, "23001")
}

/// Whether the driver error carries the given SQLSTATE.
fn has_sqlstate(err: &sqlx::Error, expected: &str) -> bool {
    err.as_database_error()
        .and_then(|db| db.code())
        .is_some_and(|code| code == expected)
}

/// The scope of a database transaction: which RLS session var it applies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Scope {
    /// No vars (`''` sentinel): admin visibility.
    Admin,
    /// `app.organization_id` set; org-level visibility across apps.
    Org(OrgId),
}

/// RLS session variable carrying the tenant (org) scope.
const ORG_VAR: &str = "app.organization_id";
/// RLS session variable carrying the acting principal (the audit triggers' input).
const PRINCIPAL_VAR: &str = "app.principal_id";
/// The admin sentinel value: no scope (matches the RLS policies' `''` check).
const ADMIN_SCOPE: &str = "";

/// The scope and actor currently applied to a transaction's session vars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Applied {
    scope: Scope,
    actor: Actor,
}

/// Apply the scope and actor session vars to the transaction — only when the
/// target differs from what's currently applied, since the session vars are
/// transaction-local (mirrors bitcloak's `ScopableConnection::set_scope`).
async fn apply_session_vars(
    tx: &mut PgTransaction<'_>,
    applied: &mut Option<Applied>,
    scope: Scope,
    actor: Actor,
) -> Result<()> {
    let target = Applied { scope, actor };

    if applied.as_ref() == Some(&target) {
        return Ok(());
    }

    let org = match scope {
        Scope::Admin => ADMIN_SCOPE.to_string(),
        Scope::Org(org) => org.to_string(),
    };

    let principal = actor.session_value();

    // The empty-string org sentinel is what the RLS policies treat as admin
    // scope; the empty principal sentinel selects the seeded system principal
    // in the audit trigger.
    for (var, value) in [(ORG_VAR, org.as_str()), (PRINCIPAL_VAR, principal.as_str())] {
        let (sql, values) = Query::select()
            .expr(Func::cust("set_config").args([
                Expr::val(var),
                Expr::val(value),
                Expr::val(true),
            ]))
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **tx)
            .await?;
    }

    *applied = Some(target);

    Ok(())
}

/// The composite transaction root: an org-scoped transaction that can also
/// dip into admin scope. `begin` **always implies org** — a transaction is
/// never born admin. [`Self::as_org`] and [`Self::as_admin`] derive views of
/// the same transaction for handing to single-scope services; admin is a
/// transient dip, and the next org `inner()` restores the org scope.
pub struct ScopedTx<'c> {
    tx: PgTransaction<'c>,
    org: OrgId,
    actor: Actor,
    applied: Option<Applied>,
}

impl<'c> ScopedTx<'c> {
    /// Begin an org-scoped transaction for the given org. The pool owns its
    /// connections, so the transaction outlives the borrow. Private: the
    /// [`Tx`] guards are the only entry point.
    async fn begin(pool: &PgPool, org: OrgId, actor: Actor) -> Result<ScopedTx<'static>> {
        Ok(ScopedTx {
            tx: pool.begin().await?,
            org,
            actor,
            applied: None,
        })
    }

    /// Apply the org scope, then expose the held transaction for
    /// scope-agnostic repositories. After an [`Self::as_admin`] dip this
    /// restores the org scope.
    pub(crate) async fn inner(&mut self) -> Result<&mut PgTransaction<'c>> {
        apply_session_vars(
            &mut self.tx,
            &mut self.applied,
            Scope::Org(self.org),
            self.actor,
        )
        .await?;

        Ok(&mut self.tx)
    }

    /// Commit the transaction.
    pub(crate) async fn commit(self) -> Result<()> {
        self.tx.commit().await?;
        Ok(())
    }

    /// The org-scoped view of this transaction — the same transaction, for
    /// handing to an org-only service.
    pub(crate) fn as_org<'a>(&'a mut self) -> OrgTx<'c, 'a> {
        OrgTx {
            inner: OrgRef::Borrowed(self),
        }
    }

    /// The admin-scoped view of this transaction — the same transaction, for
    /// handing to an admin-only service (the secrets store). Admin is a
    /// dead-end scope: an admin view can never convert back to org; the next
    /// org `inner()` on this transaction restores the org scope.
    pub(crate) fn as_admin<'a>(&'a mut self) -> AdminTx<'c, 'a> {
        AdminTx {
            inner: AdminRef::Borrowed(self),
        }
    }
}

/// An org-scoped transaction: a full lifecycle (inner, commit) with **no
/// conversion** — an org transaction can never become admin. Created fresh by
/// the [`Tx::org`] guard, or borrowed from a [`ScopedTx`] via
/// [`ScopedTx::as_org`].
pub struct OrgTx<'c, 'a> {
    inner: OrgRef<'c, 'a>,
}

enum OrgRef<'c, 'a> {
    Owned(ScopedTx<'c>),
    Borrowed(&'a mut ScopedTx<'c>),
}

impl<'c, 'a> OrgTx<'c, 'a> {
    /// Apply the org scope, then expose the held transaction for
    /// scope-agnostic repositories.
    pub async fn inner(&mut self) -> Result<&mut PgTransaction<'c>> {
        match &mut self.inner {
            OrgRef::Owned(tx) => tx.inner().await,
            OrgRef::Borrowed(tx) => tx.inner().await,
        }
    }

    /// Commit the transaction — only an owned org transaction can be
    /// committed here; a borrowed one belongs to its caller's orchestration
    /// (the `Tx::org` guard commits only what it created).
    pub async fn commit(self) -> Result<()> {
        match self.inner {
            OrgRef::Owned(tx) => tx.commit().await,

            OrgRef::Borrowed(_) => {
                unreachable!("a borrowed org transaction is committed by its owner")
            }
        }
    }

    /// The org view of this transaction, for handing to a sub-service.
    fn reborrow(&mut self) -> OrgTx<'c, '_> {
        let scoped = match &mut self.inner {
            OrgRef::Owned(tx) => &mut *tx,
            OrgRef::Borrowed(tx) => &mut **tx,
        };

        OrgTx {
            inner: OrgRef::Borrowed(scoped),
        }
    }
}

/// An admin-scoped transaction: a full lifecycle (inner, commit) with **no
/// conversion** — admin is a dead-end scope and can never upcast to org.
/// Created fresh by the [`Tx::admin`] guard; the borrowed form comes from
/// [`ScopedTx::as_admin`], a dip into the admin-only secrets store from a
/// composite.
pub struct AdminTx<'c, 'a> {
    inner: AdminRef<'c, 'a>,
}

enum AdminRef<'c, 'a> {
    Owned(AdminRaw<'c>),
    Borrowed(&'a mut ScopedTx<'c>),
}

/// The admin-born owned transaction state: its own transaction (never a
/// [`ScopedTx`], which is org-born by construction) and the applied-scope
/// tracking it shares with the session-var machinery.
struct AdminRaw<'c> {
    tx: PgTransaction<'c>,
    actor: Actor,
    applied: Option<Applied>,
}

impl<'c, 'a> AdminTx<'c, 'a> {
    /// Apply the admin scope, then expose the held transaction for
    /// scope-agnostic repositories.
    pub async fn inner(&mut self) -> Result<&mut PgTransaction<'c>> {
        match &mut self.inner {
            AdminRef::Owned(raw) => {
                apply_session_vars(&mut raw.tx, &mut raw.applied, Scope::Admin, raw.actor).await?;
                Ok(&mut raw.tx)
            }

            AdminRef::Borrowed(scoped) => {
                apply_session_vars(
                    &mut scoped.tx,
                    &mut scoped.applied,
                    Scope::Admin,
                    scoped.actor,
                )
                .await?;

                Ok(&mut scoped.tx)
            }
        }
    }

    /// Commit the transaction — only an owned admin transaction can be
    /// committed here; a borrowed one belongs to its caller's orchestration
    /// (the `Tx::admin` guard commits only what it created).
    pub async fn commit(self) -> Result<()> {
        match self.inner {
            AdminRef::Owned(raw) => {
                raw.tx.commit().await?;
                Ok(())
            }

            AdminRef::Borrowed(_) => {
                unreachable!("a borrowed admin transaction is committed by its owner")
            }
        }
    }
}

/// A transaction this call either borrowed from its caller or created itself.
/// [`Tx::commit`] commits only when this call created it — a borrowed
/// transaction belongs to the caller's orchestration and commits there.
pub enum Tx<'a, T> {
    /// The caller's transaction (the caller commits).
    Provided(&'a mut T),
    /// A transaction this call began itself.
    Created(T),
}

impl<'a, 'c, 'b> Tx<'a, OrgTx<'c, 'b>> {
    /// Materialize an optional org transaction: the caller's when provided,
    /// otherwise a new one begun from the pool for the given org.
    pub async fn org(
        pool: &PgPool,
        org: OrgId,
        actor: Actor,
        provided: Option<&'a mut OrgTx<'c, 'b>>,
    ) -> Result<Self> {
        match provided {
            Some(tx) => Ok(Tx::Provided(tx)),

            None => {
                let created = ScopedTx::begin(pool, org, actor).await?;

                Ok(Tx::Created(OrgTx {
                    inner: OrgRef::Owned(created),
                }))
            }
        }
    }

    /// Apply the org scope, then expose the held transaction for
    /// scope-agnostic repositories.
    pub async fn inner(&mut self) -> Result<&mut PgTransaction<'c>> {
        match self {
            Tx::Provided(tx) => tx.inner().await,
            Tx::Created(tx) => tx.inner().await,
        }
    }

    /// The org view of the held transaction, for handing to a sub-service.
    pub fn as_org(&mut self) -> OrgTx<'c, '_> {
        match self {
            Tx::Provided(tx) => tx.reborrow(),
            Tx::Created(tx) => tx.reborrow(),
        }
    }

    /// Commit the transaction — only when this call created it.
    pub async fn commit(self) -> Result<()> {
        match self {
            Tx::Provided(_) => Ok(()),
            Tx::Created(tx) => tx.commit().await,
        }
    }
}

impl<'a, 'c, 'b> Tx<'a, AdminTx<'c, 'b>> {
    /// Materialize an optional admin transaction: the caller's when provided,
    /// otherwise a new one begun from the pool.
    pub async fn admin(
        pool: &PgPool,
        actor: Actor,
        provided: Option<&'a mut AdminTx<'c, 'b>>,
    ) -> Result<Self> {
        match provided {
            Some(tx) => Ok(Tx::Provided(tx)),

            None => {
                let created = AdminRaw {
                    tx: pool.begin().await?,
                    actor,
                    applied: None,
                };

                Ok(Tx::Created(AdminTx {
                    inner: AdminRef::Owned(created),
                }))
            }
        }
    }

    /// Apply the admin scope, then expose the held transaction for
    /// scope-agnostic repositories.
    pub async fn inner(&mut self) -> Result<&mut PgTransaction<'c>> {
        match self {
            Tx::Provided(tx) => tx.inner().await,
            Tx::Created(tx) => tx.inner().await,
        }
    }

    /// The admin transaction, for handing to an admin-only sub-service.
    pub(crate) fn as_admin(&mut self) -> &mut AdminTx<'c, 'b> {
        match self {
            Tx::Provided(tx) => tx,
            Tx::Created(tx) => tx,
        }
    }

    /// Commit the transaction — only when this call created it.
    pub async fn commit(self) -> Result<()> {
        match self {
            Tx::Provided(_) => Ok(()),
            Tx::Created(tx) => tx.commit().await,
        }
    }
}

impl<'a, 'c> Tx<'a, ScopedTx<'c>> {
    /// Materialize an optional composite transaction: the caller's when
    /// provided, otherwise a new org-born one begun from the pool.
    pub async fn scoped(
        pool: &PgPool,
        org: OrgId,
        actor: Actor,
        provided: Option<&'a mut ScopedTx<'c>>,
    ) -> Result<Self> {
        match provided {
            Some(tx) => Ok(Tx::Provided(tx)),
            None => Ok(Tx::Created(ScopedTx::begin(pool, org, actor).await?)),
        }
    }

    /// Apply the org scope, then expose the held transaction for
    /// scope-agnostic repositories.
    pub async fn inner(&mut self) -> Result<&mut PgTransaction<'c>> {
        match self {
            Tx::Provided(tx) => tx.inner().await,
            Tx::Created(tx) => tx.inner().await,
        }
    }

    /// The held composite transaction, for handing to a service that reads org
    /// rows *and* dips into admin scope.
    pub fn as_scoped(&mut self) -> &mut ScopedTx<'c> {
        match self {
            Tx::Provided(tx) => tx,
            Tx::Created(tx) => tx,
        }
    }

    /// The org view of the held transaction, for handing to an org-only
    /// service.
    pub fn as_org(&mut self) -> OrgTx<'c, '_> {
        match self {
            Tx::Provided(tx) => tx.as_org(),
            Tx::Created(tx) => tx.as_org(),
        }
    }

    /// The admin view of the held transaction, for handing to an admin-only
    /// service (the secrets store) — a dip on the same transaction.
    pub fn as_admin(&mut self) -> AdminTx<'c, '_> {
        match self {
            Tx::Provided(tx) => tx.as_admin(),
            Tx::Created(tx) => tx.as_admin(),
        }
    }

    /// Commit the transaction — only when this call created it.
    pub async fn commit(self) -> Result<()> {
        match self {
            Tx::Provided(_) => Ok(()),
            Tx::Created(tx) => tx.commit().await,
        }
    }
}

/// Build an `UPDATE <table> SET <assignments> WHERE <filter>` statement.
///
/// The shared shape for the repositories' small in-place updates: the caller
/// names its table, the columns to set, and the row filter. Returned as the
/// `(sql, values)` pair `sqlx::query_with` expects.
pub(crate) fn update<T, C>(
    table: T,
    assignments: Vec<(C, SimpleExpr)>,
    filter: SimpleExpr,
) -> (String, SqlxValues)
where
    T: IntoIden,
    C: IntoIden,
{
    Query::update()
        .table(table)
        .values(assignments)
        .and_where(filter)
        .build_sqlx(PostgresQueryBuilder)
}

/// The system org id from the database's SQL helper.
///
/// The initial migration seeds the system principal and the cherry org; the org id
/// is fixed by the SQL helper (`cherry.default_org_id()`), so callers resolve
/// it here rather than duplicating a constant in Rust.
///
/// # Errors
///
/// Returns the driver error if the query fails, or a decode error if the
/// helper returns something that is not a uuid v7.
pub async fn default_org_id(pool: &PgPool) -> Result<OrgId> {
    let (sql, values) = Query::select()
        .expr_as(Func::cust("cherry.default_org_id"), Alias::new("org_id"))
        .build_sqlx(PostgresQueryBuilder);

    let row = sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
        .fetch_one(pool)
        .await?;

    let org = row.try_get::<::uuid::Uuid, _>("org_id")?;

    OrgId::try_from(org).map_err(|err| Error::Unexpected(Box::new(err)))
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use std::str::FromStr;

    use ::uuid::Uuid;

    use super::*;

    #[test]
    fn scope_compares_by_org() {
        let org = OrgId::new();
        assert_eq!(Scope::Org(org), Scope::Org(org));
        assert_ne!(Scope::Org(org), Scope::Org(OrgId::new()));
        assert_ne!(Scope::Org(org), Scope::Admin);
        assert_eq!(Scope::Admin, Scope::Admin);
    }

    #[test]
    fn org_id_is_uuid_v7_by_construction() {
        let v7 = Uuid::now_v7();
        let org = OrgId::from_str(&v7.to_string()).unwrap();
        assert_eq!(org.as_uuid(), v7);

        let v4 = Uuid::new_v4();
        assert!(OrgId::from_str(&v4.to_string()).is_err());
        assert!(OrgId::try_from(v4).is_err());
    }

    #[test]
    fn a_driver_error_becomes_an_unexpected_error() {
        let error = Error::from(sqlx::Error::RowNotFound);

        assert!(matches!(error, Error::Unexpected(_)));
    }
}

/// Test-only mocks, so the domain error mappers' SQLSTATE branches can be
/// exercised without a database. Never part of the product build.
#[cfg(test)]
pub(crate) mod mocks {
    /// A mock Postgres driver error.
    pub(crate) mod driver {
        use std::borrow::Cow;
        use std::fmt;

        /// A driver error carrying a SQLSTATE.
        #[derive(Debug)]
        struct PgError {
            code: String,
        }

        impl fmt::Display for PgError {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(formatter, "postgres error {}", self.code)
            }
        }

        impl std::error::Error for PgError {}

        impl sqlx::error::DatabaseError for PgError {
            fn kind(&self) -> sqlx::error::ErrorKind {
                sqlx::error::ErrorKind::Other
            }

            fn code(&self) -> Option<Cow<'_, str>> {
                Some(Cow::Borrowed(&self.code))
            }

            fn message(&self) -> &str {
                "test database error"
            }

            fn as_error(&self) -> &(dyn std::error::Error + Send + Sync + 'static) {
                self
            }

            fn as_error_mut(&mut self) -> &mut (dyn std::error::Error + Send + Sync + 'static) {
                self
            }

            fn into_error(self: Box<Self>) -> Box<dyn std::error::Error + Send + Sync + 'static> {
                self
            }
        }

        /// A database error carrying the given SQLSTATE (e.g. `"23505"`).
        pub(crate) fn sqlstate(code: &str) -> sqlx::Error {
            sqlx::Error::Database(Box::new(PgError {
                code: code.to_owned(),
            }))
        }

        /// A non-database driver error (never a constraint violation).
        pub(crate) fn no_sqlstate() -> sqlx::Error {
            sqlx::Error::RowNotFound
        }

        #[cfg(test)]
        mod tests {
            use sqlx::error::DatabaseError;

            use super::*;

            #[test]
            fn the_mock_implements_the_database_error_contract() {
                let mut error = PgError {
                    code: "23505".into(),
                };

                assert_eq!(error.kind(), sqlx::error::ErrorKind::Other);
                assert_eq!(error.code().as_deref(), Some("23505"));
                assert_eq!(error.message(), "test database error");
                assert_eq!(error.to_string(), "postgres error 23505");
                assert!(error.as_error().downcast_ref::<PgError>().is_some());
                assert!(error.as_error_mut().downcast_ref::<PgError>().is_some());

                let boxed = Box::new(PgError {
                    code: "23505".into(),
                });

                assert!(boxed.into_error().downcast_ref::<PgError>().is_some());
            }
        }
    }

    /// A transaction-layer error.
    pub(crate) fn tx() -> super::Error {
        super::Error::Unexpected(Box::new(std::io::Error::other("boom")))
    }
}
