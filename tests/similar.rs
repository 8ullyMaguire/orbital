//! D74: "Members like this one" is one SQL query with a boilerplate floor.
//!
//! Before it, the sidebar on /@itstokyotime answered "shares onlyfans, instagram, performer" for
//! every profile in the nsfw vertical — a tag 31,000–46,000 members carry is not evidence — and
//! computed it by loading all 62,315 members with their statistics on every profile view.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use orbital::config::Config;
use orbital::neighbours::Reason;
use orbital::store;
use orbital::AppState;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

fn cfg() -> Config {
    Config::for_test("http://orbital.test")
}

async fn app(pool: PgPool) -> Router {
    let state = AppState { pool, cfg: Arc::new(cfg()), http: reqwest::Client::new() };
    orbital::build_router(state).await
}

async fn member(pool: &PgPool, handle: &str, tags: &[&str]) -> Uuid {
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (handle, display_name, trust_level) VALUES ($1, $1, 0) RETURNING id",
    )
    .bind(handle)
    .fetch_one(pool)
    .await
    .expect("user");
    for tag in tags {
        sqlx::query("INSERT INTO tags (user_id, tag_slug) VALUES ($1, $2)")
            .bind(id)
            .bind(tag)
            .execute(pool)
            .await
            .expect("tag");
    }
    id
}

/// 1,000 members carrying one tag — enough that the tag is boilerplate (`BOILERPLATE_DF`).
async fn boilerplate(pool: &PgPool, tag: &str) {
    sqlx::query(
        "INSERT INTO users (handle, display_name, trust_level)
         SELECT 'filler-' || i, 'Filler', 0 FROM generate_series(1, 1000) i",
    )
    .execute(pool)
    .await
    .expect("fillers");
    sqlx::query(
        "INSERT INTO tags (user_id, tag_slug) SELECT id, $1 FROM users WHERE handle LIKE 'filler-%'",
    )
    .bind(tag)
    .execute(pool)
    .await
    .expect("filler tags");
}

#[sqlx::test]
async fn a_boilerplate_tag_is_not_evidence(pool: PgPool) {
    boilerplate(&pool, "performer").await;
    let anchor = member(&pool, "anchor", &["performer", "sextpanther", "throne"]).await;
    let only_boiler = member(&pool, "commoner", &["performer"]).await;
    let rarity = member(&pool, "rarity", &["performer", "sextpanther"]).await;
    let both = member(&pool, "both", &["performer", "sextpanther", "throne"]).await;
    let _ = only_boiler;

    let (rows, reason) = store::similar_members(&pool, anchor, 5).await.expect("similar");
    assert_eq!(reason, Reason::Shared);
    let handles: Vec<&str> = rows.iter().map(|r| r.handle.as_str()).collect();
    assert_eq!(handles, vec!["both", "rarity"], "the commoner who shares only the boilerplate tag is not a neighbour");
    let mut shared = rows[0].shared_tags.clone();
    shared.sort();
    assert_eq!(shared, vec!["sextpanther", "throne"], "shared tags are the rare ones, not the boilerplate");
    assert!(rows[1].shared_tags == vec!["sextpanther"]);
    let _ = both;
}

#[sqlx::test]
async fn a_member_with_only_boilerplate_tags_has_nothing_in_common(pool: PgPool) {
    boilerplate(&pool, "performer").await;
    let plain = member(&pool, "plain", &[]).await;
    let boiler = member(&pool, "boiler", &["performer"]).await;
    let other = member(&pool, "other", &["performer", "sextpanther"]).await;
    let _ = other;

    let (rows, reason) = store::similar_members(&pool, plain, 5).await.expect("similar");
    assert!(rows.is_empty());
    assert_eq!(reason, Reason::NoTags, "no tags at all is a different fact");

    let (rows, reason) = store::similar_members(&pool, boiler, 5).await.expect("similar");
    assert!(rows.is_empty());
    assert_eq!(reason, Reason::NothingShared, "tags everybody carries cannot say who is alike");
}

#[sqlx::test]
async fn the_profile_page_says_which_rare_tags_two_creators_share(pool: PgPool) {
    boilerplate(&pool, "onlyfans").await;
    let silk = member(&pool, "silk", &["onlyfans", "sextpanther", "loyalfans"]).await;
    let peer = member(&pool, "peer", &["onlyfans", "sextpanther", "loyalfans"]).await;
    let stranger = member(&pool, "stranger", &["onlyfans"]).await;
    for id in [silk, peer, stranger] {
        sqlx::query(
            "INSERT INTO entities (slug, kind, canonical_key, title, category_slug)
             VALUES ((SELECT handle FROM users WHERE id = $1), 'person', $1::text, 'P', 'nsfw')
             ON CONFLICT DO NOTHING",
        )
        .bind(id)
        .execute(&pool)
        .await
        .ok();
    }

    let app = app(pool.clone()).await;
    let res = app
        .clone()
        .oneshot(Request::get("/@silk").body(Body::empty()).unwrap())
        .await
        .expect("router answered");
    assert_eq!(res.status(), StatusCode::OK);
    let body = res.into_body().collect().await.expect("body").to_bytes();
    let body = String::from_utf8_lossy(&body);
    assert!(body.contains("People like"), "the box is there: {}", body.len());
    assert!(body.contains("shares loyalfans, sextpanther"), "rare tags only; found: {:?}", body.matches("shares ").take(3).collect::<Vec<_>>());
    assert!(!body.contains("shares onlyfans"), "the boilerplate tag is never the reason");
}
