// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Authentication/authorization e2e against local Zitadel: real
//! client-credentials JWT verification, DB-backed principals and claims,
//! organization-scoped grants, admin bootstrap, and audit attribution.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "e2e test assertions"
)]

mod utils;

use axum::http::StatusCode;
use axum::http::header::WWW_AUTHENTICATE;
use cherry_core::auth::Subject;
use cherry_core::auth::v1::schema::{Policies, PolicyScopes};
use cherry_core::components::v1::schema::ComponentsIden;
use cherry_core::db::{Actor, Tx};
use cherry_core::{OrgId, Scope};
use sea_query::{BinOper, Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde_json::json;
use sqlx::AssertSqlSafe;
use utils::Harness;

fn parsed_subject(subject: &str) -> Subject {
    Subject::try_from(subject).expect("valid test subject")
}

#[tokio::test(flavor = "multi_thread")]
async fn health_and_docs_are_public_but_v1_requires_a_bearer_token() {
    let harness = Harness::new().await;
    let anonymous = harness.anonymous_client();

    assert_eq!(anonymous.get("/health").send().await.status, StatusCode::OK);

    assert_eq!(
        anonymous.get("/api/docs").send().await.status,
        StatusCode::OK
    );

    let missing = anonymous.get("/v1/components").send().await;

    assert_eq!(missing.status, StatusCode::UNAUTHORIZED);
    assert_eq!(missing.headers[WWW_AUTHENTICATE], "Bearer");
    assert!(missing.json::<serde_json::Value>()["error"]["message"].is_string());

    let malformed = anonymous
        .with_bearer("not-a-jwt")
        .get("/v1/components")
        .send()
        .await;

    assert_eq!(malformed.status, StatusCode::UNAUTHORIZED);
    assert_eq!(malformed.headers[WWW_AUTHENTICATE], "Bearer");
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_without_grants_is_forbidden_and_cannot_manage_orgs() {
    let harness = Harness::new().await;
    let non_admin = harness.non_admin_client();
    let org = harness.admin_create_org().await;
    let other_org_id = harness.admin_create_org().await;

    let ungranted = non_admin.get("/v1/components").org(org).send().await;

    assert_eq!(ungranted.status, StatusCode::FORBIDDEN);

    let body: serde_json::Value = ungranted.json();

    assert_eq!(body["error"]["context"]["org_id"], json!(org));

    assert_eq!(
        body["error"]["context"]["required_scopes"],
        json!(["components_read"])
    );

    assert_eq!(body["error"]["context"]["current_scopes"], json!([]));

    let other_org = non_admin
        .get("/v1/components")
        .org(other_org_id)
        .send()
        .await;

    assert_eq!(other_org.status, StatusCode::FORBIDDEN);

    let other_org_body: serde_json::Value = other_org.json();

    assert_eq!(
        other_org_body["error"]["context"]["org_id"],
        json!(other_org_id)
    );

    let create_org = non_admin
        .organizations
        .create(&json!({ "name": "not-allowed" }))
        .send()
        .await;

    assert_eq!(create_org.status, StatusCode::FORBIDDEN);

    let delete_org = non_admin.organizations.delete(other_org_id).send().await;
    assert_eq!(delete_org.status, StatusCode::FORBIDDEN);
}

#[tokio::test(flavor = "multi_thread")]
async fn scoped_grants_are_org_and_scope_specific() {
    let harness = Harness::new().await;
    let principal = harness.new_principal().await;
    let org = harness.admin_create_org().await;
    let other_org = harness.admin_create_org().await;

    harness
        .grant(&principal.subject, org, &[Scope::ComponentsRead])
        .await;

    let read = principal.client.get("/v1/components").org(org).send().await;

    assert_eq!(read.status, StatusCode::OK);

    let other_org_read = principal
        .client
        .get("/v1/components")
        .org(other_org)
        .send()
        .await;

    assert_eq!(other_org_read.status, StatusCode::FORBIDDEN);

    let other_org_body: serde_json::Value = other_org_read.json();

    assert_eq!(
        other_org_body["error"]["context"]["org_id"],
        json!(other_org)
    );

    let write = principal
        .client
        .components
        .create(&json!({
            "name": format!("auth-write-{}", uuid::Uuid::new_v4().simple()),
            "catalogue": utils::catalogue_document(),
        }))
        .org(org)
        .send()
        .await;

    assert_eq!(write.status, StatusCode::FORBIDDEN);

    let body: serde_json::Value = write.json();

    assert_eq!(body["error"]["context"]["org_id"], json!(org));

    assert_eq!(
        body["error"]["context"]["required_scopes"],
        json!(["components_write"])
    );

    assert_eq!(
        body["error"]["context"]["current_scopes"],
        json!(["components_read"])
    );

    harness
        .grant(&principal.subject, org, &[Scope::ComponentsWrite])
        .await;

    let write = principal
        .client
        .components
        .create(&json!({
            "name": format!("auth-write-{}", uuid::Uuid::new_v4().simple()),
            "catalogue": utils::catalogue_document(),
        }))
        .org(org)
        .send()
        .await;

    assert_eq!(write.status, StatusCode::CREATED);
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_with_grants_in_multiple_orgs_can_use_either_header() {
    let harness = Harness::new().await;
    let principal = harness.new_principal().await;
    let org = harness.admin_create_org().await;
    let other_org = harness.admin_create_org().await;

    harness
        .grant(&principal.subject, org, &[Scope::ComponentsRead])
        .await;

    harness
        .grant(&principal.subject, other_org, &[Scope::ComponentsRead])
        .await;

    for org in [org, other_org] {
        let response = principal.client.get("/v1/components").org(org).send().await;
        assert_eq!(response.status, StatusCode::OK);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_can_access_any_org_without_grants() {
    let harness = Harness::new().await;
    let org = harness.admin_create_org().await;

    let admin = harness
        .services
        .auth
        .resolve(
            Actor::System,
            &parsed_subject(harness.configured_admin_subject()),
        )
        .await
        .expect("admin resolves");

    assert!(admin.is_admin());

    assert!(
        harness
            .services
            .auth
            .org_scopes(Actor::System, admin.id(), harness.org)
            .await
            .expect("scopes")
            .is_empty()
    );

    let response = harness
        .admin_client()
        .get("/v1/components")
        .org(org)
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);

    let seeded_org = harness
        .admin_client()
        .get("/v1/components")
        .org(harness.org)
        .send()
        .await;

    assert_eq!(seeded_org.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn admin_seeding_is_idempotent_and_allows_multiple_admins() {
    let harness = Harness::new().await;
    let configured = parsed_subject(harness.configured_admin_subject());

    let admin = harness
        .services
        .auth
        .resolve(Actor::System, &configured)
        .await
        .expect("configured admin resolves");

    assert!(admin.is_admin());

    // Re-seeding the same subject is idempotent.
    harness
        .services
        .auth
        .seed_admin(Actor::System, &configured)
        .await
        .expect("same admin subject can be re-seeded");

    // Dynamic clients and other principals can also hold the admin claim.
    let other = parsed_subject(harness.non_admin_subject());

    let before = harness
        .services
        .auth
        .resolve(Actor::System, &other)
        .await
        .expect("dynamic principal resolves");

    assert!(!before.is_admin());

    harness
        .services
        .auth
        .seed_admin(Actor::System, &other)
        .await
        .expect("another admin subject can be seeded");

    let after = harness
        .services
        .auth
        .resolve(Actor::System, &other)
        .await
        .expect("dynamic principal resolves after seeding");

    assert!(after.is_admin());
}

#[tokio::test(flavor = "multi_thread")]
async fn grant_scopes_is_additive_and_idempotent() {
    let harness = Harness::new().await;
    let principal = harness.new_principal().await;

    let resolved = harness
        .services
        .auth
        .resolve(Actor::System, &parsed_subject(&principal.subject))
        .await
        .expect("principal resolves");

    assert!(!resolved.is_admin());

    harness
        .grant(&principal.subject, harness.org, &[Scope::DatabasesRead])
        .await;

    // Repeating an existing grant and adding another scope preserves broader
    // grants instead of replacing them.
    harness
        .grant(
            &principal.subject,
            harness.org,
            &[Scope::DatabasesRead, Scope::ViewsRead, Scope::ViewsWrite],
        )
        .await;

    let scopes = harness
        .services
        .auth
        .org_scopes(Actor::System, resolved.id(), harness.org)
        .await
        .expect("scopes");

    assert_eq!(
        scopes,
        std::collections::HashSet::from([
            Scope::DatabasesRead,
            Scope::ViewsRead,
            Scope::ViewsWrite,
        ])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn writes_are_attributed_to_the_authenticated_principal() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;

    let resolved = harness
        .services
        .auth
        .resolve(Actor::System, &parsed_subject(&identity.subject))
        .await
        .expect("resolved principal");

    harness
        .grant(&identity.subject, harness.org, &[Scope::ComponentsWrite])
        .await;

    let catalogue = identity
        .client
        .components
        .create(&json!({
            "name": format!("auth-audit-{}", uuid::Uuid::new_v4().simple()),
            "catalogue": utils::catalogue_document(),
        }))
        .org(harness.org)
        .send()
        .await;

    assert_eq!(
        catalogue.status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&catalogue.bytes)
    );

    let components_id: cherry_core::ComponentsId = catalogue.id("components_id");

    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    let (sql, values) = Query::select()
        .column(ComponentsIden::CreatedBy)
        .from(ComponentsIden::Table)
        .and_where(
            Expr::col(ComponentsIden::Id)
                .binary(BinOper::Equal, Expr::val(components_id.as_uuid())),
        )
        .build_sqlx(PostgresQueryBuilder);

    let created_by: uuid::Uuid = sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
        .fetch_one(&mut **tx.inner().await.expect("inner"))
        .await
        .expect("components row");

    assert_eq!(created_by, resolved.id().as_uuid());

    tx.commit().await.expect("commit");
}

#[tokio::test(flavor = "multi_thread")]
async fn auth_me_returns_the_principal_and_attaches_default_policies() {
    let harness = Harness::new().await;
    let org = harness.admin_create_org().await;
    let identity = harness.new_principal().await;

    assert_eq!(
        harness
            .anonymous_client()
            .get("/v1/auth/me")
            .send()
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );

    // Default policies are attached explicitly by `/v1/auth/me`, not by the
    // generic auth middleware.
    create_policy(&harness, org, "me-default", true, &[Scope::ViewsRead]).await;

    let response = identity.client.get("/v1/auth/me").send().await;

    assert_eq!(response.status, StatusCode::OK);

    let body: serde_json::Value = response.json();

    assert_eq!(body["data"]["admin"], json!(false));

    let resolved = harness
        .services
        .auth
        .resolve(Actor::System, &parsed_subject(&identity.subject))
        .await
        .expect("principal resolves");

    assert_eq!(
        body["data"]["principal_id"],
        json!(resolved.id().to_string())
    );

    assert_eq!(
        harness
            .services
            .auth
            .org_scopes(Actor::System, resolved.id(), org)
            .await
            .expect("effective scopes"),
        std::collections::HashSet::from([Scope::ViewsRead])
    );

    let admin = harness.admin_client().get("/v1/auth/me").send().await;

    assert_eq!(admin.status, StatusCode::OK);

    assert_eq!(
        admin.json::<serde_json::Value>()["data"]["admin"],
        json!(true)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn default_policies_apply_to_existing_principals_and_follow_policy_edits() {
    let harness = Harness::new().await;
    let org = harness.admin_create_org().await;
    let identity = harness.new_principal().await;
    let subject = parsed_subject(&identity.subject);

    let resolved = harness
        .services
        .auth
        .resolve(Actor::System, &subject)
        .await
        .expect("principal resolves");

    assert!(!resolved.is_admin());

    let policy = create_policy(&harness, org, "test-default", true, &[Scope::ViewsRead]).await;

    // Non-default policies are never assigned automatically.
    create_policy(&harness, org, "test-opt-in", false, &[Scope::AppsRead]).await;

    // The generic auth middleware resolves the principal but does not attach
    // defaults; a normal authenticated route still sees no scopes yet.
    let before_me = identity.client.get("/v1/apps").org(org).send().await;

    assert_eq!(before_me.status, StatusCode::FORBIDDEN);

    let before_me_body: serde_json::Value = before_me.json();

    assert_eq!(before_me_body["error"]["context"]["org_id"], json!(org));

    assert_eq!(
        before_me_body["error"]["context"]["current_scopes"],
        json!([])
    );

    // `/v1/auth/me` explicitly attaches the live default policy to the
    // existing principal, not only to first-time sign-ins.
    let me = identity.client.get("/v1/auth/me").send().await;

    assert_eq!(me.status, StatusCode::OK);

    assert_eq!(
        harness
            .services
            .auth
            .org_scopes(Actor::System, resolved.id(), org)
            .await
            .expect("effective scopes"),
        std::collections::HashSet::from([Scope::ViewsRead])
    );

    // Editing a policy's scopes changes effective access for assignees
    // immediately; direct grants are unioned alongside policy scopes.
    replace_policy_scopes(
        &harness,
        org,
        policy,
        &[Scope::ViewsRead, Scope::ComponentsRead],
    )
    .await;

    harness
        .grant(&identity.subject, org, &[Scope::DatabasesRead])
        .await;

    assert_eq!(
        harness
            .services
            .auth
            .org_scopes(Actor::System, resolved.id(), org)
            .await
            .expect("effective scopes after edit"),
        std::collections::HashSet::from([
            Scope::DatabasesRead,
            Scope::ComponentsRead,
            Scope::ViewsRead,
        ])
    );

    let views_path = format!("/v1/apps/{}/views", cherry_core::AppId::new());
    let views = identity.client.get(&views_path).org(org).send().await;

    // Authorized: the route is reached and reports the missing app.
    assert_eq!(views.status, StatusCode::NOT_FOUND);

    let apps = identity.client.get("/v1/apps").org(org).send().await;

    assert_eq!(apps.status, StatusCode::FORBIDDEN);

    // Deleting the policy revokes its scopes while preserving direct grants.
    delete_policy(&harness, policy).await;

    assert_eq!(
        harness
            .services
            .auth
            .org_scopes(Actor::System, resolved.id(), org)
            .await
            .expect("effective scopes after policy deletion"),
        std::collections::HashSet::from([Scope::DatabasesRead])
    );

    let views = identity.client.get(&views_path).org(org).send().await;

    assert_eq!(views.status, StatusCode::FORBIDDEN);
}

/// Insert a test policy and its scopes through the app role's admin scope.
async fn create_policy(
    harness: &Harness,
    org: OrgId,
    name: &str,
    is_default: bool,
    scopes: &[Scope],
) -> uuid::Uuid {
    let policy_id = uuid::Uuid::now_v7();
    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    {
        let raw = tx.inner().await.expect("admin scope");

        let (sql, values) = Query::insert()
            .into_table(Policies::Table)
            .columns([
                Policies::OrgId,
                Policies::Id,
                Policies::Name,
                Policies::IsDefault,
            ])
            .values_panic([
                org.as_uuid().into(),
                policy_id.into(),
                name.into(),
                is_default.into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **raw)
            .await
            .expect("insert policy");

        insert_policy_scopes(raw, org, policy_id, scopes).await;
    }

    tx.commit().await.expect("commit policy");

    policy_id
}

/// Replace a test policy's scope set.
async fn replace_policy_scopes(
    harness: &Harness,
    org: OrgId,
    policy_id: uuid::Uuid,
    scopes: &[Scope],
) {
    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    {
        let raw = tx.inner().await.expect("admin scope");

        let (sql, values) = Query::delete()
            .from_table(PolicyScopes::Table)
            .and_where(
                Expr::col(PolicyScopes::OrgId).binary(BinOper::Equal, Expr::val(org.as_uuid())),
            )
            .and_where(
                Expr::col(PolicyScopes::PolicyId).binary(BinOper::Equal, Expr::val(policy_id)),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **raw)
            .await
            .expect("delete policy scopes");

        insert_policy_scopes(raw, org, policy_id, scopes).await;
    }

    tx.commit().await.expect("commit policy scopes");
}

/// Insert a policy's scope rows through the app role's admin scope.
async fn insert_policy_scopes(
    raw: &mut sqlx::postgres::PgTransaction<'_>,
    org: OrgId,
    policy_id: uuid::Uuid,
    scopes: &[Scope],
) {
    for scope in scopes {
        let (sql, values) = Query::insert()
            .into_table(PolicyScopes::Table)
            .columns([
                PolicyScopes::OrgId,
                PolicyScopes::PolicyId,
                PolicyScopes::Scope,
            ])
            .values_panic([
                org.as_uuid().into(),
                policy_id.into(),
                scope.to_string().into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **raw)
            .await
            .expect("insert policy scope");
    }
}

/// Soft-delete a test policy through the public view's delete trigger.
async fn delete_policy(harness: &Harness, policy_id: uuid::Uuid) {
    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    let (sql, values) = Query::delete()
        .from_table(Policies::Table)
        .and_where(Expr::col(Policies::Id).binary(BinOper::Equal, Expr::val(policy_id)))
        .build_sqlx(PostgresQueryBuilder);

    sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
        .execute(&mut **tx.inner().await.expect("admin scope"))
        .await
        .expect("delete policy");

    tx.commit().await.expect("commit policy delete");
}

#[tokio::test(flavor = "multi_thread")]
async fn invalid_org_header_is_still_bad_request_for_authenticated_principals() {
    let harness = Harness::new().await;

    let response = harness
        .non_admin_client()
        .get("/v1/components")
        .header("x-cherry-org-id", "not-a-uuid")
        .send()
        .await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn revoke_scopes_removes_only_requested_scopes() {
    let harness = Harness::new().await;
    let principal = harness.new_principal().await;

    let resolved = harness
        .services
        .auth
        .resolve(Actor::System, &parsed_subject(&principal.subject))
        .await
        .expect("principal resolves");

    harness
        .grant(
            &principal.subject,
            harness.org,
            &[Scope::DatabasesRead, Scope::ViewsRead],
        )
        .await;

    harness
        .services
        .auth
        .grant_scopes(
            Actor::System,
            resolved.id(),
            harness.org,
            &std::collections::HashSet::new(),
        )
        .await
        .expect("empty grant is a no-op");

    harness
        .services
        .auth
        .revoke_scopes(
            Actor::System,
            resolved.id(),
            harness.org,
            &std::collections::HashSet::from([Scope::DatabasesRead]),
        )
        .await
        .expect("revoke one scope");

    let remaining = harness
        .services
        .auth
        .org_scopes(Actor::System, resolved.id(), harness.org)
        .await
        .expect("scopes");

    assert_eq!(
        remaining,
        std::collections::HashSet::from([Scope::ViewsRead])
    );

    harness
        .services
        .auth
        .revoke_scopes(
            Actor::System,
            resolved.id(),
            harness.org,
            &std::collections::HashSet::new(),
        )
        .await
        .expect("empty revoke is a no-op");

    harness
        .services
        .auth
        .revoke_scopes(
            Actor::System,
            resolved.id(),
            harness.org,
            &std::collections::HashSet::from([Scope::ViewsRead]),
        )
        .await
        .expect("revoke remaining scope");

    assert!(
        harness
            .services
            .auth
            .org_scopes(Actor::System, resolved.id(), harness.org)
            .await
            .expect("scopes")
            .is_empty()
    );
}
