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
use cherry_core::auth::v1::schema::{Policies, PolicyId, PrincipalPolicies};
use cherry_core::auth::{PolicyDocument, PrincipalId, Subject};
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

async fn effective_scopes(
    harness: &Harness,
    principal: PrincipalId,
    org: OrgId,
) -> std::collections::HashSet<Scope> {
    harness
        .services
        .auth
        .org_access(Actor::System, principal, org)
        .await
        .expect("org access")
        .map(|access| access.scopes)
        .unwrap_or_default()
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
async fn user_principal_creates_own_orgs_without_org_scopes_and_manages_only_own_orgs() {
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
        json!([Scope::ComponentsRead])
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

    // New user principals have no implicit organization access, but may create
    // organizations without holding any org-scoped grants. Organization
    // creation is not governed by organization_write.
    let me_without_orgs: serde_json::Value = non_admin.get("/v1/auth/me").send().await.json();

    assert_eq!(
        me_without_orgs["data"]["can_create_organization"],
        json!(true)
    );

    assert_eq!(me_without_orgs["data"]["organizations"], json!([]));

    let first = non_admin
        .organizations
        .create(&json!({ "name": format!("self-serve-{}", uuid::Uuid::new_v4().simple()) }))
        .send()
        .await;

    assert_eq!(first.status, StatusCode::CREATED);

    let created_org = first.id::<OrgId>("id");

    // Creating an organization does not consume the capability: the same user
    // may create additional organizations.
    let second = non_admin
        .organizations
        .create(&json!({ "name": format!("second-{}", uuid::Uuid::new_v4().simple()) }))
        .send()
        .await;

    assert_eq!(second.status, StatusCode::CREATED);

    let second_org = second.id::<OrgId>("id");
    let me: serde_json::Value = non_admin.get("/v1/auth/me").send().await.json();

    assert_eq!(me["data"]["can_create_organization"], json!(true));

    let organizations = me["data"]["organizations"]
        .as_array()
        .expect("organizations is an array");

    for org_id in [created_org, second_org] {
        let created = organizations
            .iter()
            .find(|organization| organization["organization_id"] == json!(org_id))
            .expect("created organization is accessible");

        assert_eq!(created["org_admin"], json!(true));
        assert_eq!(created["scopes"], json!(Scope::ALL));
    }

    // `/v1/auth/me` reports explicit access, not a synthesized all-org list
    // for global admins. The global admin flag remains a separate bypass.
    let admin_me: serde_json::Value = harness
        .admin_client()
        .get("/v1/auth/me")
        .send()
        .await
        .json();

    let admin_organizations = admin_me["data"]["organizations"]
        .as_array()
        .expect("admin organizations is an array");

    assert!(
        !admin_organizations
            .iter()
            .any(|organization| organization["organization_id"] == json!(created_org))
    );

    // The creator's org_admin policy permits reading and renaming their
    // organization, but not another tenant's.
    let get_own = non_admin.organizations.get(created_org).send().await;
    assert_eq!(get_own.status, StatusCode::OK);

    let get_other = non_admin.organizations.get(other_org_id).send().await;
    assert_eq!(get_other.status, StatusCode::FORBIDDEN);

    let rename_own = non_admin
        .organizations
        .update(
            created_org,
            &json!({ "name": format!("renamed-{}", uuid::Uuid::new_v4().simple()) }),
        )
        .send()
        .await;

    assert_eq!(rename_own.status, StatusCode::OK);

    let rename_other = non_admin
        .organizations
        .update(other_org_id, &json!({ "name": "not-allowed" }))
        .send()
        .await;

    assert_eq!(rename_other.status, StatusCode::FORBIDDEN);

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
        json!([Scope::ComponentsWrite])
    );

    assert_eq!(
        body["error"]["context"]["current_scopes"],
        json!([Scope::ComponentsRead])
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

    // Global admins bypass organization grant lookup entirely, even for an
    // organization with no policy or direct grant rows.
    harness
        .services
        .auth
        .authorize(&admin, OrgId::new(), &[Scope::ComponentsRead])
        .await
        .expect("admins bypass org grant checks");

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

    let scopes = effective_scopes(&harness, resolved.id(), harness.org).await;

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
async fn client_with_read_scope_cannot_create_an_org() {
    let harness = Harness::new().await;
    let machine = harness.new_principal().await;

    let created = harness
        .admin_client()
        .with_org(harness.org)
        .post("/v1/auth/clients")
        .json(&json!({
            "name": format!("no-create-{}", uuid::Uuid::new_v4().simple()),
            "subject": &machine.subject,
            "scopes": [Scope::ViewsRead]
        }))
        .send()
        .await;

    assert_eq!(
        created.status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&created.bytes)
    );

    let denied = machine
        .client
        .organizations
        .create(&json!({
            "name": format!("denied-{}", uuid::Uuid::new_v4().simple())
        }))
        .send()
        .await;

    assert_eq!(denied.status, StatusCode::FORBIDDEN);

    let me: serde_json::Value = machine.client.get("/v1/auth/me").send().await.json();
    assert_eq!(me["data"]["can_create_organization"], json!(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn client_with_organization_write_cannot_create_an_org() {
    let harness = Harness::new().await;
    let machine = harness.new_principal().await;

    let created = harness
        .admin_client()
        .with_org(harness.org)
        .post("/v1/auth/clients")
        .json(&json!({
            "name": format!("writer-{}", uuid::Uuid::new_v4().simple()),
            "subject": &machine.subject,
            "scopes": [Scope::OrganizationWrite]
        }))
        .send()
        .await;

    assert_eq!(
        created.status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&created.bytes)
    );

    // organization_write is an org-scoped permission for an existing
    // organization; it does not allow a client principal to create one.
    let response = machine
        .client
        .organizations
        .create(&json!({
            "name": format!("client-org-{}", uuid::Uuid::new_v4().simple())
        }))
        .send()
        .await;

    assert_eq!(
        response.status,
        StatusCode::FORBIDDEN,
        "{}",
        String::from_utf8_lossy(&response.bytes)
    );

    let me: serde_json::Value = machine.client.get("/v1/auth/me").send().await.json();
    assert_eq!(me["data"]["can_create_organization"], json!(false));
}

#[tokio::test(flavor = "multi_thread")]
async fn auth_me_returns_capabilities_and_accessible_organizations_without_side_effects() {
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

    let response = identity.client.get("/v1/auth/me").send().await;

    assert_eq!(response.status, StatusCode::OK);

    let body: serde_json::Value = response.json();

    assert_eq!(body["data"]["admin"], json!(false));
    assert_eq!(body["data"]["can_create_organization"], json!(true));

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

    // `/v1/auth/me` is side-effect free: an unassigned policy is not attached
    // and an unrelated organization is not reported as accessible.
    create_policy(&harness, org, "me-unassigned", &[Scope::ViewsRead]).await;

    let response = identity.client.get("/v1/auth/me").send().await;
    assert_eq!(response.status, StatusCode::OK);

    let body: serde_json::Value = response.json();
    assert_eq!(body["data"]["organizations"], json!([]));

    assert_eq!(
        effective_scopes(&harness, resolved.id(), org).await,
        std::collections::HashSet::new()
    );

    let admin = harness.admin_client().get("/v1/auth/me").send().await;
    assert_eq!(admin.status, StatusCode::OK);

    let admin_body = admin.json::<serde_json::Value>();
    assert_eq!(admin_body["data"]["admin"], json!(true));
    assert_eq!(admin_body["data"]["can_create_organization"], json!(true));

    // Global admin is a bypass flag, not an enumerated organization list.
    assert_eq!(admin_body["data"]["organizations"], json!([]));
}

#[tokio::test(flavor = "multi_thread")]
async fn assigned_scope_policies_follow_document_edits_and_deletion() {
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

    let policy = create_policy(&harness, org, "test-scoped", &[Scope::ViewsRead]).await;

    // Policies only apply once explicitly assigned.
    let before_assign = identity.client.get("/v1/apps").org(org).send().await;

    assert_eq!(before_assign.status, StatusCode::FORBIDDEN);

    assign_policy(&harness, resolved.id(), policy).await;

    assert_eq!(
        effective_scopes(&harness, resolved.id(), org).await,
        std::collections::HashSet::from([Scope::ViewsRead])
    );

    // Editing a policy document changes effective access for assignees
    // immediately; direct grants are unioned alongside policy scopes.
    update_policy_document(&harness, policy, &[Scope::ViewsRead, Scope::ComponentsRead]).await;

    harness
        .grant(&identity.subject, org, &[Scope::DatabasesRead])
        .await;

    let effective = effective_scopes(&harness, resolved.id(), org).await;

    assert_eq!(
        effective,
        std::collections::HashSet::from([
            Scope::DatabasesRead,
            Scope::ComponentsRead,
            Scope::ViewsRead,
        ])
    );

    let me: serde_json::Value = identity.client.get("/v1/auth/me").send().await.json();

    let organizations = me["data"]["organizations"]
        .as_array()
        .expect("organizations is an array");

    let accessible = organizations
        .iter()
        .find(|organization| organization["organization_id"] == json!(org))
        .expect("granted organization is accessible");

    assert_eq!(accessible["org_admin"], json!(false));

    assert_eq!(
        accessible["scopes"],
        json!([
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
        effective_scopes(&harness, resolved.id(), org).await,
        std::collections::HashSet::from([Scope::DatabasesRead])
    );

    let views = identity.client.get(&views_path).org(org).send().await;

    assert_eq!(views.status, StatusCode::FORBIDDEN);
}

/// Insert a test policy document through the app role's admin scope.
async fn create_policy(harness: &Harness, org: OrgId, name: &str, scopes: &[Scope]) -> PolicyId {
    let policy_id = PolicyId::new();
    let document = PolicyDocument::scopes(scopes.to_vec()).expect("valid test policy scopes");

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
                Policies::Document,
            ])
            .values_panic([
                org.as_uuid().into(),
                policy_id.as_uuid().into(),
                name.into(),
                document.to_json().into(),
            ])
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **raw)
            .await
            .expect("insert policy");
    }

    tx.commit().await.expect("commit policy");

    policy_id
}

/// Replace a test policy's document through the app role's admin scope.
async fn update_policy_document(harness: &Harness, policy_id: PolicyId, scopes: &[Scope]) {
    let document = PolicyDocument::scopes(scopes.to_vec()).expect("valid test policy scopes");

    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    {
        let raw = tx.inner().await.expect("admin scope");

        let (sql, values) = Query::update()
            .table(Policies::Table)
            .value(Policies::Document, document.to_json())
            .and_where(
                Expr::col(Policies::Id).binary(BinOper::Equal, Expr::val(policy_id.as_uuid())),
            )
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **raw)
            .await
            .expect("update policy document");
    }

    tx.commit().await.expect("commit policy document");
}

/// Assign a test policy to a principal through the admin scope.
async fn assign_policy(harness: &Harness, principal_id: PrincipalId, policy_id: PolicyId) {
    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    {
        let raw = tx.inner().await.expect("admin scope");

        let (sql, values) = Query::insert()
            .into_table(PrincipalPolicies::Table)
            .columns([PrincipalPolicies::PrincipalId, PrincipalPolicies::PolicyId])
            .values_panic([principal_id.as_uuid().into(), policy_id.as_uuid().into()])
            .build_sqlx(PostgresQueryBuilder);

        sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
            .execute(&mut **raw)
            .await
            .expect("assign policy");
    }

    tx.commit().await.expect("commit policy assignment");
}

/// Soft-delete a test policy through the public view's delete trigger.
async fn delete_policy(harness: &Harness, policy_id: PolicyId) {
    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    let (sql, values) = Query::delete()
        .from_table(Policies::Table)
        .and_where(Expr::col(Policies::Id).binary(BinOper::Equal, Expr::val(policy_id.as_uuid())))
        .build_sqlx(PostgresQueryBuilder);

    sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
        .execute(&mut **tx.inner().await.expect("admin scope"))
        .await
        .expect("delete policy");

    tx.commit().await.expect("commit policy delete");
}

#[tokio::test(flavor = "multi_thread")]
async fn auth_scopes_and_client_bindings_are_guarded_and_atomic() {
    let harness = Harness::new().await;
    let org = harness.admin_create_org().await;
    let admin = harness.admin_client().with_org(org);
    let non_admin = harness.non_admin_client().with_org(org);
    let subject = format!("client-{}", uuid::Uuid::new_v4().simple());
    let client_name = format!("client-{}", uuid::Uuid::new_v4().simple());

    let anonymous = harness
        .anonymous_client()
        .get("/v1/auth/scopes")
        .send()
        .await;

    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);

    let scopes = non_admin.get("/v1/auth/scopes").send().await;
    assert_eq!(scopes.status, StatusCode::OK);

    let scopes: serde_json::Value = scopes.json();
    let scopes = scopes["data"].as_array().expect("scopes is an array");

    let names: Vec<&str> = scopes
        .iter()
        .map(|scope| scope["name"].as_str().expect("scope name"))
        .collect();

    assert_eq!(names, Scope::ALL.map(|scope| scope.to_string()));

    assert!(scopes.iter().all(|scope| {
        scope["description"]
            .as_str()
            .is_some_and(|text| !text.is_empty())
    }));

    // A non-admin with no org_admin assignment cannot create a client binding.
    let forbidden = non_admin
        .post("/v1/auth/clients")
        .json(&json!({
            "name": "forbidden-client",
            "subject": format!("forbidden-{}", uuid::Uuid::new_v4().simple()),
            "scopes": [Scope::AppsRead]
        }))
        .send()
        .await;

    assert_eq!(forbidden.status, StatusCode::FORBIDDEN);

    let created = admin
        .post("/v1/auth/clients")
        .json(&json!({
            "name": client_name,
            "subject": subject,
            "scopes": [Scope::ViewsRead, Scope::AppsRead, Scope::OrganizationWrite]
        }))
        .send()
        .await;

    assert_eq!(
        created.status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&created.bytes)
    );

    let created: serde_json::Value = created.json();
    let client = &created["data"];

    assert_eq!(client["org_id"], json!(org));
    assert_eq!(client["name"], json!(client_name));
    assert_eq!(client["subject"], json!(subject));

    assert_eq!(
        client["scopes"],
        json!([Scope::AppsRead, Scope::ViewsRead, Scope::OrganizationWrite])
    );

    assert!(client["principal_id"].as_str().is_some());

    // The dedicated client principal resolves with exactly its selected org
    // scopes, and cannot create organizations even with organization_write.
    let resolved = harness
        .services
        .auth
        .resolve(Actor::System, &parsed_subject(&subject))
        .await
        .expect("client principal resolves");

    assert!(!resolved.is_admin());

    assert!(
        !harness
            .services
            .auth
            .can_create_organization(Actor::System, &resolved)
            .await
            .expect("client capability check")
    );

    assert_eq!(client["principal_id"], json!(resolved.id().to_string()));

    let access = harness
        .services
        .auth
        .org_access(Actor::System, resolved.id(), org)
        .await
        .expect("client org access")
        .expect("client has an organization access entry");

    assert!(!access.org_admin);

    assert_eq!(
        access.scopes,
        std::collections::HashSet::from([
            Scope::AppsRead,
            Scope::ViewsRead,
            Scope::OrganizationWrite
        ])
    );

    // organization_write is opt-in for clients, just like any other scope.
    let without_write = admin
        .post("/v1/auth/clients")
        .json(&json!({
            "name": format!("plain-{}", uuid::Uuid::new_v4().simple()),
            "subject": format!("plain-{}@example.com", uuid::Uuid::new_v4().simple()),
            "scopes": [Scope::ViewsRead]
        }))
        .send()
        .await;

    assert_eq!(without_write.status, StatusCode::CREATED);

    let without_write: serde_json::Value = without_write.json();

    let plain_subject = without_write["data"]["subject"]
        .as_str()
        .expect("plain client subject");

    let plain = harness
        .services
        .auth
        .resolve(Actor::System, &parsed_subject(plain_subject))
        .await
        .expect("plain client principal resolves");

    assert!(
        !harness
            .services
            .auth
            .can_create_organization(Actor::System, &plain)
            .await
            .expect("plain client capability check")
    );

    // Duplicate subjects and duplicate client names are conflicts.
    let duplicate_subject = admin
        .post("/v1/auth/clients")
        .json(&json!({
            "name": format!("other-{}", uuid::Uuid::new_v4().simple()),
            "subject": subject,
            "scopes": [Scope::AppsRead]
        }))
        .send()
        .await;

    assert_eq!(duplicate_subject.status, StatusCode::CONFLICT);

    let duplicate_name = admin
        .post("/v1/auth/clients")
        .json(&json!({
            "name": client_name,
            "subject": format!("other-{}", uuid::Uuid::new_v4().simple()),
            "scopes": [Scope::AppsRead]
        }))
        .send()
        .await;

    assert_eq!(duplicate_name.status, StatusCode::CONFLICT);

    // Empty, duplicate, and unknown scope sets are rejected without side effects.
    for scopes in [
        json!([]),
        json!([Scope::AppsRead, Scope::AppsRead]),
        json!(["not_a_scope"]),
    ] {
        let invalid = admin
            .post("/v1/auth/clients")
            .json(&json!({
                "name": format!("invalid-{}", uuid::Uuid::new_v4().simple()),
                "subject": format!("invalid-{}", uuid::Uuid::new_v4().simple()),
                "scopes": scopes
            }))
            .send()
            .await;

        assert_eq!(invalid.status, StatusCode::BAD_REQUEST);
    }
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

    let remaining = effective_scopes(&harness, resolved.id(), harness.org).await;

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
        effective_scopes(&harness, resolved.id(), harness.org)
            .await
            .is_empty()
    );
}
