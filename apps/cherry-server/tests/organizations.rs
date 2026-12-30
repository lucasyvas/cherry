// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Organizations e2e smoke: status codes through the real router.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "e2e test assertions"
)]

mod utils;

use axum::http::StatusCode;
use cherry_core::OrgId;
use cherry_core::Scope;
use cherry_core::auth::v1::schema::Policies;
use cherry_core::db::{Actor, Tx};
use sea_query::{Expr, ExprTrait, PostgresQueryBuilder, Query};
use sea_query_sqlx::SqlxBinder;
use serde_json::{Value, json};
use sqlx::AssertSqlSafe;
use utils::Harness;

#[tokio::test(flavor = "multi_thread")]
async fn gets_an_organization() {
    let harness = Harness::new().await;
    let session = harness.admin_session().await;

    let response = session.organizations.get(session.org).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn deletes_an_organization_after_its_children_are_removed() {
    let harness = Harness::new().await;
    let session = harness.admin_session().await;

    // Every organization starts with its live system org_admin policy, which
    // is a child of the organization and blocks deletion.
    let response = session.organizations.delete(session.org).send().await;

    assert_eq!(response.status, StatusCode::CONFLICT);

    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    let (sql, values) = Query::delete()
        .from_table(Policies::Table)
        .and_where(
            Expr::col(Policies::OrgId)
                .binary(sea_query::BinOper::Equal, Expr::val(session.org.as_uuid())),
        )
        .build_sqlx(PostgresQueryBuilder);

    sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
        .execute(&mut **tx.inner().await.expect("admin scope"))
        .await
        .expect("delete organization system policy");

    tx.commit().await.expect("commit policy delete");

    let response = session.organizations.delete(session.org).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_duplicate_organization_name() {
    let harness = Harness::new().await;
    let name = format!("duplicate-{}", uuid::Uuid::new_v4().simple());

    harness.admin_create_org_named(&name).await;

    let response = harness
        .admin_client()
        .organizations
        .create(&json!({ "name": name }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}

#[tokio::test(flavor = "multi_thread")]
async fn pages_through_organizations() {
    let harness = Harness::new().await;

    for _ in 0..3 {
        harness.admin_create_org().await;
    }

    let mut after: Option<String> = None;
    let mut pages = 0;

    loop {
        let params: Vec<(&str, &str)> = match &after {
            Some(token) => vec![("limit", "1"), ("after", token)],
            None => vec![("limit", "1")],
        };

        let response = harness
            .admin_client()
            .organizations
            .list()
            .query(&params)
            .send()
            .await;

        assert_eq!(response.status, StatusCode::OK);
        pages += 1;

        let body: Value = response.json();

        match body["meta"]["next_cursor"].as_str() {
            Some(token) => after = Some(token.to_string()),
            None => break,
        }

        assert!(pages <= 100, "pagination did not terminate");
    }

    assert!(pages >= 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_a_malformed_cursor() {
    let harness = Harness::new().await;

    let response = harness
        .admin_client()
        .organizations
        .list()
        .query(&[("after", "not-a-cursor")])
        .send()
        .await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_lists_only_permitted_organizations() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;
    let granted_org = harness.admin_create_org().await;
    let newer_org = harness.admin_create_org().await;
    let unread_org = harness.admin_create_org().await;

    harness
        .grant(&identity.subject, granted_org, &[Scope::OrganizationRead])
        .await;

    harness
        .grant(
            &identity.subject,
            newer_org,
            &[Scope::OrganizationRead, Scope::ComponentsRead],
        )
        .await;

    // Scopes inside an organization do not make the organization itself
    // readable without organization_read.
    harness
        .grant(&identity.subject, unread_org, &[Scope::ViewsRead])
        .await;

    let response = identity.client.organizations.list().send().await;

    assert_eq!(response.status, StatusCode::OK);

    let body: Value = response.json();
    let items = body["data"].as_array().expect("data is an array");

    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], json!(newer_org));
    assert_eq!(items[1]["id"], json!(granted_org));

    assert!(
        !items
            .iter()
            .any(|organization| organization["id"] == json!(unread_org))
    );

    assert_eq!(body["meta"]["next_cursor"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_organization_list_paginates_within_accessible_orgs() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;
    let older_org = harness.admin_create_org().await;
    let newer_org = harness.admin_create_org().await;

    harness
        .grant(&identity.subject, older_org, &[Scope::OrganizationRead])
        .await;

    harness
        .grant(&identity.subject, newer_org, &[Scope::OrganizationRead])
        .await;

    let first = identity
        .client
        .organizations
        .list()
        .query(&[("limit", "1")])
        .send()
        .await;

    assert_eq!(first.status, StatusCode::OK);

    let first_body: Value = first.json();
    let first_items = first_body["data"].as_array().expect("data is an array");

    assert_eq!(first_items.len(), 1);
    assert_eq!(first_items[0]["id"], json!(newer_org));

    let cursor = first_body["meta"]["next_cursor"]
        .as_str()
        .expect("first page has a next cursor");

    let second = identity
        .client
        .organizations
        .list()
        .query(&[("limit", "1"), ("after", cursor)])
        .send()
        .await;

    assert_eq!(second.status, StatusCode::OK);

    let second_body: Value = second.json();
    let second_items = second_body["data"].as_array().expect("data is an array");

    assert_eq!(second_items.len(), 1);
    assert_eq!(second_items[0]["id"], json!(older_org));
    assert_eq!(second_body["meta"]["next_cursor"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_without_grants_lists_no_organizations() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;
    let response = identity.client.organizations.list().send().await;

    assert_eq!(response.status, StatusCode::OK);

    let body: Value = response.json();

    assert_eq!(body["data"], json!([]));
    assert_eq!(body["meta"]["next_cursor"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_lists_an_organization_they_created() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;
    let seed_org = harness.admin_create_org().await;
    let name = format!("self-list-{}", uuid::Uuid::new_v4().simple());

    // Write access on an existing organization permits creating a new one,
    // but does not make the write-only seed organization listed.
    harness
        .grant(&identity.subject, seed_org, &[Scope::OrganizationWrite])
        .await;

    let created = identity
        .client
        .organizations
        .create(&json!({ "name": name }))
        .send()
        .await;

    assert_eq!(created.status, StatusCode::CREATED);

    let created_id = created.id::<OrgId>("id");

    let get = identity.client.organizations.get(created_id).send().await;
    assert_eq!(get.status, StatusCode::OK);

    let response = identity.client.organizations.list().send().await;

    assert_eq!(response.status, StatusCode::OK);

    let body: Value = response.json();
    let items = body["data"].as_array().expect("data is an array");

    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["id"], json!(created_id));
    assert_eq!(body["meta"]["next_cursor"], Value::Null);
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_reads_an_organization_with_organization_read() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;
    let org = harness.admin_create_org().await;

    harness
        .grant(&identity.subject, org, &[Scope::OrganizationRead])
        .await;

    let response = identity.client.organizations.get(org).send().await;

    assert_eq!(response.status, StatusCode::OK);

    let body: Value = response.json();
    assert_eq!(body["data"]["id"], json!(org));
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_without_organization_read_cannot_get_an_organization() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;
    let org = harness.admin_create_org().await;

    harness
        .grant(&identity.subject, org, &[Scope::ViewsRead])
        .await;

    let response = identity.client.organizations.get(org).send().await;

    assert_eq!(response.status, StatusCode::FORBIDDEN);

    let body: Value = response.json();
    assert_eq!(body["error"]["context"]["org_id"], json!(org));
    assert_eq!(
        body["error"]["context"]["required_scopes"],
        json!([Scope::OrganizationRead])
    );
    assert_eq!(
        body["error"]["context"]["current_scopes"],
        json!([Scope::ViewsRead])
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_requires_organization_write_to_rename_an_organization() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;
    let org = harness.admin_create_org().await;

    harness
        .grant(&identity.subject, org, &[Scope::OrganizationRead])
        .await;

    let read_only = identity
        .client
        .organizations
        .update(org, &json!({ "name": "not-allowed" }))
        .send()
        .await;

    assert_eq!(read_only.status, StatusCode::FORBIDDEN);

    harness
        .grant(&identity.subject, org, &[Scope::OrganizationWrite])
        .await;

    let writable = identity
        .client
        .organizations
        .update(org, &json!({ "name": "renamed-by-writer" }))
        .send()
        .await;

    assert_eq!(writable.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn non_admin_with_organization_write_deletes_an_empty_organization() {
    let harness = Harness::new().await;
    let identity = harness.new_principal().await;
    let org = harness.admin_create_org().await;

    harness
        .grant(&identity.subject, org, &[Scope::OrganizationWrite])
        .await;

    // Every organization starts with its live system org_admin policy; remove
    // it as the admin so the organization itself is ready to delete.
    let mut tx = Tx::admin(&harness.pool, Actor::System, None)
        .await
        .expect("admin tx");

    let (sql, values) = Query::delete()
        .from_table(Policies::Table)
        .and_where(
            Expr::col(Policies::OrgId).binary(sea_query::BinOper::Equal, Expr::val(org.as_uuid())),
        )
        .build_sqlx(PostgresQueryBuilder);

    sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
        .execute(&mut **tx.inner().await.expect("admin scope"))
        .await
        .expect("delete organization system policy");

    tx.commit().await.expect("commit policy delete");

    let response = identity.client.organizations.delete(org).send().await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn updates_an_organization() {
    let harness = Harness::new().await;
    let session = harness.admin_session().await;

    let response = session
        .organizations
        .update(session.org, &json!({ "name": "org-renamed" }))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::OK);
}

#[tokio::test(flavor = "multi_thread")]
async fn returns_not_found_for_an_unknown_organization() {
    let harness = Harness::new().await;

    assert_eq!(
        harness
            .admin_client()
            .organizations
            .get(OrgId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    assert_eq!(
        harness
            .admin_client()
            .organizations
            .update(OrgId::new(), &json!({ "name": "ghost" }))
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );

    assert_eq!(
        harness
            .admin_client()
            .organizations
            .delete(OrgId::new())
            .send()
            .await
            .status,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_an_organization_without_a_name() {
    let harness = Harness::new().await;

    let response = harness
        .admin_client()
        .organizations
        .create(&json!({}))
        .send()
        .await;

    assert_eq!(response.status, StatusCode::BAD_REQUEST);
}

#[tokio::test(flavor = "multi_thread")]
async fn rejects_deleting_an_organization_with_dependents() {
    let harness = Harness::new().await;
    let org = harness.admin_create_org().await;
    let scoped = harness.tenant_client(org).await;

    let _: cherry_core::ComponentsId = scoped
        .components
        .create(&utils::catalogue("catalogue"))
        .send()
        .await
        .created("components_id");

    let response = harness
        .admin_client()
        .organizations
        .delete(org)
        .send()
        .await;

    assert_eq!(response.status, StatusCode::CONFLICT);
}
