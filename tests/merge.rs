//! D76: a duplicate member record merges into the canonical one, non-destructively.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use orbital::config::Config;
use orbital::ops::{merge_member, MergeReport};
use orbital::store;
use orbital::AppState;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

struct Member {
    user: Uuid,
    entity: Uuid,
}

async fn member(pool: &PgPool, handle: &str, name: &str, links: &[&str], tags: &[&str]) -> Member {
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (handle, display_name, trust_level, country) VALUES ($1, $2, 0, 'CA') RETURNING id",
    )
    .bind(handle)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("user");
    for (i, url) in links.iter().enumerate() {
        sqlx::query("INSERT INTO links (user_id, url, label, position) VALUES ($1, $2, 'site', $3)")
            .bind(user)
            .bind(url)
            .bind(i as i32)
            .execute(pool)
            .await
            .expect("link");
    }
    for tag in tags {
        sqlx::query("INSERT INTO tags (user_id, tag_slug) VALUES ($1, $2)")
            .bind(user)
            .bind(tag)
            .execute(pool)
            .await
            .expect("tag");
    }
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO entities (slug, kind, canonical_key, title) VALUES ($1, 'person', $2, $3) RETURNING id",
    )
    .bind(handle)
    .bind(format!("user:{handle}"))
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("entity");
    sqlx::query("INSERT INTO entity_people (entity_id, user_id, role) VALUES ($1, $2, 'subject')")
        .bind(entity)
        .bind(user)
        .execute(pool)
        .await
        .expect("subject");
    Member { user, entity }
}

/// Her record twice: `tokyo` (canonical handle, thin: onlyfans|sinforsilk, 3 boilerplate tags) and
/// `tokyo-2` (numbered, rich: the other three handles, throne/sextpanther).
async fn pair(pool: &PgPool) -> (Member, Member) {
    let thin = member(
        pool,
        "tokyo",
        "Silk Shadows",
        &["https://onlyfans.com/sinforsilk", "https://onlyfans.com/realsilkshadows"],
        &["performer", "instagram", "onlyfans"],
    )
    .await;
    store::put_entity_handle(pool, thin.entity, "onlyfans", "sinforsilk").await.expect("handle");
    let rich = member(
        pool,
        "tokyo-2",
        "Silk Shadows",
        &[
            "https://onlyfans.com/sinforsilk",
            "https://onlyfans.com/realsilkshadows",
            "https://loyalfans.com/sinforsilk",
            "https://x.com/itstokyotime",
        ],
        &["performer", "instagram", "onlyfans", "loyalfans", "throne", "sextpanther"],
    )
    .await;
    store::put_entity_handle(pool, rich.entity, "loyalfans", "sinforsilk").await.expect("handle");
    store::put_entity_handle(pool, rich.entity, "x", "itstokyotime").await.expect("handle");
    (thin, rich)
}

fn report(r: &MergeReport) -> String {
    format!("{} -> {}: links +{} tags +{} handles {} entities {} -> {}", r.from, r.into, r.links_added, r.tags_added, r.handles_moved, r.merged_entity.clone().unwrap_or_default(), r.keeper_entity.clone().unwrap_or_default())
}

#[sqlx::test]
async fn a_dry_run_counts_and_writes_nothing(pool: PgPool) {
    let (thin, rich) = pair(&pool).await;
    let r = merge_member(&pool, "tokyo-2", "tokyo", true).await.expect("dry run");
    assert_eq!((r.links_added, r.tags_added, r.handles_moved), (2, 3, 2), "{}", report(&r));
    assert!(r.dry_run);
    let hidden: bool = sqlx::query_scalar("SELECT hidden FROM users WHERE id = $1").bind(rich.user).fetch_one(&pool).await.expect("u");
    assert!(!hidden, "nothing is hidden by a dry run");
    let merged: Option<Uuid> = sqlx::query_scalar("SELECT merged_into FROM entities WHERE id = $1").bind(rich.entity).fetch_one(&pool).await.expect("e");
    assert!(merged.is_none());
    let _ = thin;
}

#[sqlx::test]
async fn the_merge_unions_the_record_and_leaves_a_redirect_path(pool: PgPool) {
    let (thin, rich) = pair(&pool).await;

    // Before: the handle is claimed by two members (this is why x.com/SINFORSILK was a search).
    assert!(store::handle_owner(&pool, "sinforsilk").await.expect("owner").is_none());

    // Observations about the record: they move with it, they do not block the merge (a real
    // duplicate has source_hits and profile_views — her record had 28 and 24).
    sqlx::query("INSERT INTO source_hits (user_id, session_hash) VALUES ($1, 's1')")
        .bind(rich.user)
        .execute(&pool)
        .await
        .expect("hit");
    sqlx::query("INSERT INTO profile_views (user_id, session_hash) VALUES ($1, 's1')")
        .bind(rich.user)
        .execute(&pool)
        .await
        .expect("view");

    let r = merge_member(&pool, "tokyo-2", "tokyo", false).await.expect("merge");
    assert_eq!((r.links_added, r.tags_added, r.handles_moved), (2, 3, 2), "{}", report(&r));
    assert!(r.observations_moved >= 2, "{}", r.observations_moved);
    let kept: i64 = sqlx::query_scalar("SELECT count(*) FROM source_hits WHERE user_id = $1").bind(thin.user).fetch_one(&pool).await.expect("hits");
    assert_eq!(kept, 1, "the hit followed the record");
    let gone: i64 = sqlx::query_scalar("SELECT count(*) FROM profile_views WHERE user_id = $1").bind(rich.user).fetch_one(&pool).await.expect("views");
    assert_eq!(gone, 0);

    // The keeper has the union of links (no duplicate URLs) and tags.
    let links: Vec<String> = sqlx::query_scalar("SELECT url FROM links WHERE user_id = $1 ORDER BY position").bind(thin.user).fetch_all(&pool).await.expect("links");
    assert_eq!(links.len(), 4, "{links:?}");
    assert!(links.iter().any(|u| u.contains("loyalfans.com/sinforsilk")));
    let tags: Vec<String> = sqlx::query_scalar("SELECT tag_slug FROM tags WHERE user_id = $1 ORDER BY 1").bind(thin.user).fetch_all(&pool).await.expect("tags");
    assert_eq!(tags.len(), 6, "{tags:?}");
    assert!(tags.contains(&"sextpanther".to_string()));

    // Handles moved to the keeper's entity; the duplicate entity is merged and hidden, not deleted.
    assert_eq!(store::entity_by_handle(&pool, "loyalfans", "sinforsilk").await.expect("h").map(|h| h.entity_id), Some(thin.entity));
    assert_eq!(store::entity_by_handle(&pool, "x", "itstokyotime").await.expect("h").map(|h| h.entity_id), Some(thin.entity));
    let (merged, hidden): (Option<Uuid>, bool) = sqlx::query_as("SELECT merged_into, hidden FROM entities WHERE id = $1").bind(rich.entity).fetch_one(&pool).await.expect("e");
    assert_eq!(merged, Some(thin.entity));
    assert!(hidden);
    let loser_hidden: bool = sqlx::query_scalar("SELECT hidden FROM users WHERE id = $1").bind(rich.user).fetch_one(&pool).await.expect("u");
    assert!(loser_hidden, "the duplicate user drops out of search and pages");

    // Now the handle has one owner and the URL in the search box finds her.
    assert_eq!(store::handle_owner(&pool, "sinforsilk").await.expect("owner"), Some("tokyo".to_string()));
    let state = AppState { pool: pool.clone(), cfg: Arc::new(Config::for_test("http://orbital.test")), http: reqwest::Client::new() };
    let app = orbital::build_router(state).await;
    let res = app.oneshot(Request::get("/search?q=https%3A%2F%2Fx.com%2FSINFORSILK").body(Body::empty()).unwrap()).await.expect("router");
    assert_eq!(res.status(), StatusCode::SEE_OTHER);
    assert_eq!(res.headers().get("location").and_then(|v| v.to_str().ok()), Some("/@tokyo"));

    let _ = thin;
}

#[sqlx::test]
async fn a_member_with_activity_is_refused(pool: PgPool) {
    let (_thin, rich) = pair(&pool).await;
    sqlx::query("INSERT INTO sessions (id, user_id, expires_at) VALUES ('s1', $1, now() + interval '1 day')")
        .bind(rich.user)
        .execute(&pool)
        .await
        .expect("session");
    let err = merge_member(&pool, "tokyo-2", "tokyo", false).await.expect_err("refused");
    assert!(err.to_string().contains("not a crawl duplicate"), "{err}");
    let msg = err.to_string();
    assert!(msg.contains("sessions"), "{msg}");
    let hidden: bool = sqlx::query_scalar("SELECT hidden FROM users WHERE id = $1").bind(rich.user).fetch_one(&pool).await.expect("u");
    assert!(!hidden, "a refused merge changes nothing");
}

#[sqlx::test]
async fn the_same_handle_or_an_unknown_one_is_refused(pool: PgPool) {
    let _ = pair(&pool).await;
    assert!(merge_member(&pool, "tokyo", "tokyo", false).await.is_err());
    assert!(merge_member(&pool, "nobody", "tokyo", false).await.is_err());
}

#[sqlx::test]
async fn duplicate_candidates_are_reported_with_their_shared_urls(pool: PgPool) {
    let _ = pair(&pool).await;
    let pairs = store::duplicate_candidates(&pool, 20, 0).await.expect("dups");
    assert_eq!(pairs.len(), 1, "{pairs:?}");
    assert_eq!((pairs[0].dup.as_str(), pairs[0].base.as_str()), ("tokyo-2", "tokyo"));
    assert_eq!(pairs[0].shared_urls, 2);
    assert_eq!((pairs[0].dup_links, pairs[0].base_links), (4, 2));
    assert_eq!(pairs[0].display_name, "Silk Shadows");
    assert!(store::duplicate_candidates(&pool, 20, 3).await.expect("dups").is_empty(), "min_shared filters");
}
