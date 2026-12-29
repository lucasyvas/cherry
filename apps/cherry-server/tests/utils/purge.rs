// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Soft-delete teardown for the orgs a test minted. One admin transaction runs
//! the same `DELETE FROM vw_*` statements the API runs, so teardown has the
//! API's semantics: owned children (catalogue versions, view layouts) tombstone
//! with their parent. The `vw_*` Idens live in cherry-core, so teardown tracks
//! schema renames.

use anyhow::Context;
use cherry_core::OrgId;
use cherry_core::apps::v1::schema::Apps;
use cherry_core::auth::v1::schema::{Clients, Policies};
use cherry_core::components::v1::schema::ComponentsIden;
use cherry_core::databases::v1::schema::Databases;
use cherry_core::db::{Actor, Tx};
use cherry_core::models::v1::schema::Models;
use cherry_core::organizations::v1::schema::Organizations;
use cherry_core::secrets::v1::schema::Secrets;
use cherry_core::views::v1::schema::Views;
use sea_query::{Expr, ExprTrait, IntoIden, PostgresQueryBuilder, Query, UnionType};
use sea_query_sqlx::SqlxBinder;
use sqlx::postgres::PgTransaction;
use sqlx::{AssertSqlSafe, PgPool};
use uuid::Uuid;

/// Tombstone every org in `orgs` and its live subtree.
pub(crate) async fn purge(pool: &PgPool, orgs: &[OrgId]) -> anyhow::Result<()> {
    if orgs.is_empty() {
        return Ok(());
    }

    let ids: Vec<Uuid> = orgs.iter().map(|org| org.as_uuid()).collect();

    let mut tx = Tx::admin(pool, Actor::System, None)
        .await
        .context("begin purge")?;

    {
        let raw_tx = tx.inner().await.context("admin scope")?;

        // Secrets are not org-scoped, so capture the ids this batch references
        // before their org-scoped owners go.
        let secrets: Vec<Uuid> = {
            let mut databases = Query::select();

            databases
                .column(Databases::SecretId)
                .from(Databases::Table)
                .and_where(Expr::col(Databases::OrgId).is_in(ids.iter().copied()));

            let mut models = Query::select();

            models
                .column(Models::OpenAiKey)
                .from(Models::Table)
                .and_where(Expr::col(Models::OrgId).is_in(ids.iter().copied()))
                .and_where(Expr::col(Models::OpenAiKey).is_not_null());

            databases.union(UnionType::Distinct, models);

            let (sql, values) = databases.build_sqlx(PostgresQueryBuilder);

            sqlx::query_scalar_with(AssertSqlSafe(sql.as_str()), values)
                .fetch_all(&mut **raw_tx)
                .await
                .context("capture secrets")?
        };

        // Children before parents; owned grandchildren tombstone with their parent.
        delete(raw_tx, Views::Table, Views::OrgId, &ids).await?;
        delete(raw_tx, Apps::Table, Apps::OrgId, &ids).await?;
        delete(raw_tx, ComponentsIden::Table, ComponentsIden::OrgId, &ids).await?;
        delete(raw_tx, Databases::Table, Databases::OrgId, &ids).await?;
        delete(raw_tx, Models::Table, Models::OrgId, &ids).await?;
        delete(raw_tx, Clients::Table, Clients::OrgId, &ids).await?;
        delete(raw_tx, Policies::Table, Policies::OrgId, &ids).await?;

        if !secrets.is_empty() {
            delete(raw_tx, Secrets::Table, Secrets::Id, &secrets).await?;
        }

        delete(raw_tx, Organizations::Table, Organizations::Id, &ids).await?;
    }

    tx.commit().await.context("commit purge")?;

    Ok(())
}

/// Run one `DELETE FROM <view> WHERE <column> IN (<ids>)`.
async fn delete<T, C>(
    tx: &mut PgTransaction<'_>,
    table: T,
    column: C,
    ids: &[Uuid],
) -> anyhow::Result<()>
where
    T: IntoIden,
    C: IntoIden,
{
    let (sql, values) = Query::delete()
        .from_table(table)
        .and_where(Expr::col(column).is_in(ids.iter().copied()))
        .build_sqlx(PostgresQueryBuilder);

    sqlx::query_with(AssertSqlSafe(sql.as_str()), values)
        .execute(&mut **tx)
        .await?;

    Ok(())
}
