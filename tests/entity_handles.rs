//! D65: a pasted profile link finds the person. The handle index is derived (`orbital handles`),
//! the search box resolves a platform profile URL to the member's page, and a link that names
//! something other than a person is just a search term.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use orbital::config::Config;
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

async fn get(app: &Router, path: &str) -> (StatusCode, String, Option<String>) {
    let res = app
        .clone()
        .oneshot(Request::get(path).body(Body::empty()).unwrap())
        .await
        .expect("router answered");
    let status = res.status();
    let location = res
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = res.into_body().collect().await.expect("body").to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned(), location)
}

/// A member with a shell, their subject entity, and their links — the shape the catalogue import
/// writes.
async fn creator(pool: &PgPool, handle: &str, links: &[&str]) -> Uuid {
    let user_id: Uuid = sqlx::query_scalar(
        "INSERT INTO users (handle, display_name, trust_level) VALUES ($1, $1, 0) RETURNING id",
    )
    .bind(handle)
    .fetch_one(pool)
    .await
    .expect("user");
    for (i, url) in links.iter().enumerate() {
        sqlx::query("INSERT INTO links (user_id, url, label, position) VALUES ($1, $2, 'site', $3)")
            .bind(user_id)
            .bind(url)
            .bind(i as i32)
            .execute(pool)
            .await
            .expect("link");
    }
    let entity_id: Uuid = sqlx::query_scalar(
        "INSERT INTO entities (slug, kind, canonical_key, title)
         VALUES ($1, 'person', $2, $1) RETURNING id",
    )
    .bind(handle)
    .bind(format!("url:{}", links.first().copied().unwrap_or("https://example.test")))
    .fetch_one(pool)
    .await
    .expect("entity");
    sqlx::query("INSERT INTO entity_people (entity_id, user_id, role) VALUES ($1, $2, 'subject')")
        .bind(entity_id)
        .bind(user_id)
        .execute(pool)
        .await
        .expect("subject");
    entity_id
}

#[sqlx::test]
async fn the_backfill_indexes_every_profile_link_a_member_has(pool: PgPool) {
    let entity = creator(
        &pool,
        "sasha",
        &[
            "https://www.tiktok.com/@sashagrey",
            "https://instagram.com/sashagrey/",
            "https://example.com/my-site",
            "https://x.com/intent/follow",
        ],
    )
    .await;
    let (sources, parsed, inserted) = orbital::ops::backfill_entity_handles(&pool).await.expect("backfill");
    assert_eq!(sources, 4, "four links; the canonical key repeats the first, and UNION drops it");
    assert_eq!(parsed, 2, "tiktok and instagram; the plain site and the /intent route are not people");
    assert_eq!(inserted, 2);

    let hit = orbital::store::entity_by_handle(&pool, "tiktok", "sashagrey")
        .await
        .expect("lookup")
        .expect("tiktok handle resolves");
    assert_eq!(hit.entity_id, entity);
    assert_eq!(hit.user_handle, "sasha");

    // Idempotent: a second run adds nothing.
    let (_, _, again) = orbital::ops::backfill_entity_handles(&pool).await.expect("second backfill");
    assert_eq!(again, 0);

    // A member whose platform link names a route or a non-platform site has no handle for it.
    assert!(orbital::store::entity_by_handle(&pool, "twitter", "intent")
        .await
        .expect("lookup")
        .is_none());
}

#[sqlx::test]
async fn a_pasted_profile_link_lands_on_the_person_page(pool: PgPool) {
    let entity = creator(&pool, "sasha", &["https://www.instagram.com/sashagrey"]).await;
    let app = app(pool.clone()).await;
    orbital::store::put_entity_handle(&pool, entity, "instagram", "sashagrey")
        .await
        .expect("handle");

    for link in [
        "/search?q=https%3A%2F%2Fwww.instagram.com%2Fsashagrey",
        "/search?q=instagram.com%2Fsashagrey%2F",
        "/search?q=https%3A%2F%2Fwww.instagram.com%2Fsashagrey%3Futm_source%3Dx",
    ] {
        let (status, _, location) = get(&app, link).await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{link}");
        assert_eq!(location.as_deref(), Some("/@sasha"), "{link}");
    }

    // D69: a bare @handle is the same idea as a pasted link.
    for link in ["/search?q=%40sashagrey", "/search?q=@sashagrey"] {
        let (status, _, location) = get(&app, link).await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{link}");
        assert_eq!(location.as_deref(), Some("/@sasha"), "{link}");
    }
    // An unknown @handle is an ordinary search.
    let (status, _, location) = get(&app, "/search?q=%40nobody-here").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(location, None);

    // A link to a post, not a person, stays a search.
    let (status, body, location) = get(&app, "/search?q=https%3A%2F%2Fwww.instagram.com%2Fp%2Fabc").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(location, None);
    assert!(body.contains("Nobody matches that"), "an unmatched link renders the empty search");

    // A profile on a platform we have no handle for is a search too, not a redirect.
    let (status, _, location) = get(&app, "/search?q=https%3A%2F%2Ftwitch.tv%2Fnobody-here").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(location, None);
}

#[sqlx::test]
async fn a_handle_names_one_entity_and_a_rerun_does_not_reassign_it(pool: PgPool) {
    let first = creator(&pool, "sasha", &["https://www.tiktok.com/@sashagrey"]).await;
    let second = creator(&pool, "sasha2", &["https://www.tiktok.com/@sashagrey2"]).await;
    assert!(orbital::store::put_entity_handle(&pool, first, "tiktok", "sashagrey").await.expect("first"));
    assert!(!orbital::store::put_entity_handle(&pool, second, "tiktok", "sashagrey").await.expect("dup"));
    let hit = orbital::store::entity_by_handle(&pool, "tiktok", "sashagrey")
        .await
        .expect("lookup")
        .expect("hit");
    assert_eq!(hit.entity_id, first);
    // The platform CHECK refuses a handle that is not lowercase; the parser is the only writer.
    assert!(orbital::store::put_entity_handle(&pool, second, "tiktok", "SashaGrey").await.is_err());
}

#[sqlx::test]
async fn a_category_and_a_follower_floor_alone_list_people(pool: PgPool) {
    let entity = creator(&pool, "bigstar", &["https://www.youtube.com/channel/UCXaJXxhfNfWnhP2szUiA5nw"]).await;
    sqlx::query("INSERT INTO categories (slug, label, sort, nsfw) VALUES ('youtube', 'YouTube', 1, false) ON CONFLICT (slug) DO NOTHING")
        .execute(&pool)
        .await
        .expect("category");
    sqlx::query("UPDATE entities SET category_slug = 'youtube', followers = 5000 WHERE id = $1")
        .bind(entity)
        .execute(&pool)
        .await
        .expect("followers");
    // A cohort of 20 measured creators in the category, so the rank badge can be printed (D69).
    for i in 1..=19 {
        sqlx::query(
            "INSERT INTO entities (slug, kind, canonical_key, title, category_slug, followers)
             VALUES ($1, 'person', $2, $1, 'youtube', 100)",
        )
        .bind(format!("filler-{i}"))
        .bind(format!("https://example.test/filler-{i}"))
        .execute(&pool)
        .await
        .expect("filler");
    }
    let app = app(pool.clone()).await;

    // No search text at all: the category and the floor are the query (D68/D69).
    let (status, body, location) = get(&app, "/search?cat=youtube&amp;min=2000&amp;order=followers").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(location, None);
    assert!(body.contains("/@bigstar"), "the member card is listed: {body:.600}");
    assert!(body.contains("5000 followers") || body.contains("5000"), "the count is printed");
    assert!(body.contains("top "), "the rank badge is printed for a cohort big enough");
}

/// D75: a handle known on another platform is the same name. `x.com/SINFORSILK` lands on the member
/// whose onlyfans and loyalfans are sinforsilk — and a handle two people use on two platforms does
/// not redirect anyone.
#[sqlx::test]
async fn a_handle_known_on_another_platform_still_finds_the_person(pool: PgPool) {
    let entity = creator(
        &pool,
        "tokyo",
        &["https://onlyfans.com/sinforsilk", "https://www.loyalfans.com/sinforsilk"],
    )
    .await;
    orbital::store::put_entity_handle(&pool, entity, "onlyfans", "sinforsilk")
        .await
        .expect("handle");
    orbital::store::put_entity_handle(&pool, entity, "loyalfans", "sinforsilk")
        .await
        .expect("handle");
    let app = app(pool.clone()).await;

    // The X handle is not indexed at all; the name is.
    for link in [
        "/search?q=https%3A%2F%2Fx.com%2FSINFORSILK",
        "/search?q=x.com%2Fsinforsilk",
    ] {
        let (status, _, location) = get(&app, link).await;
        assert_eq!(status, StatusCode::SEE_OTHER, "{link}");
        assert_eq!(location.as_deref(), Some("/@tokyo"), "{link}");
    }

    // Two different people who use the same name on two platforms: no guess.
    let other = creator(&pool, "other", &["https://onlyfans.com/twinshare"]).await;
    orbital::store::put_entity_handle(&pool, other, "onlyfans", "twinshare")
        .await
        .expect("handle");
    let third = creator(&pool, "third", &["https://instagram.com/twinshare"]).await;
    orbital::store::put_entity_handle(&pool, third, "instagram", "twinshare")
        .await
        .expect("handle");
    let (status, _, location) = get(&app, "/search?q=https%3A%2F%2Fx.com%2Ftwinshare").await;
    assert_eq!(status, StatusCode::OK, "an ambiguous handle is a search, not a redirect");
    assert!(location.is_none());
}
