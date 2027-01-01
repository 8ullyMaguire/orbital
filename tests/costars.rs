//! D77: StashDB scene credits become "Worked with" on the profile.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use orbital::config::Config;
use orbital::ops::import_costars;
use orbital::store;
use orbital::AppState;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

async fn member(pool: &PgPool, handle: &str, name: &str) -> Uuid {
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (handle, display_name, trust_level) VALUES ($1, $2, 0) RETURNING id",
    )
    .bind(handle)
    .bind(name)
    .fetch_one(pool)
    .await
    .expect("user");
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
    user
}

#[sqlx::test]
async fn an_import_writes_one_edge_per_pair_and_skips_what_it_cannot_resolve(pool: PgPool) {
    let _silk = member(&pool, "silk", "Silk Shadows").await;
    let _peer = member(&pool, "peer", "Peer Name").await;

    let rows = vec![
        ("silk".to_string(), "peer".to_string(), 12.0_f32),
        ("silk".to_string(), "nobody".to_string(), 3.0),
        ("silk".to_string(), "silk".to_string(), 1.0),
    ];
    let r = import_costars(&pool, &rows).await.expect("import");
    assert_eq!((r.rows, r.edges, r.unknown_handle, r.self_pairs), (3, 1, 1, 1), "{r:?}");
    let (edges, entities) = orbital::ops::costar_edge_stats(&pool).await.expect("stats");
    assert_eq!((edges, entities), (1, 1));

    // Idempotent: a fuller crawl replaces the score instead of adding a row.
    let r = import_costars(&pool, &[("silk".into(), "peer".into(), 20.0)]).await.expect("re-import");
    assert_eq!(r.edges, 1);
    let (edges, _) = orbital::ops::costar_edge_stats(&pool).await.expect("stats");
    assert_eq!(edges, 1, "the pair is one edge, not two");
    let silk: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE handle = 'silk'").fetch_one(&pool).await.expect("u");
    let cos = store::costar_members(&pool, silk, 5).await.expect("costars");
    assert_eq!(cos.len(), 1);
    assert_eq!((cos[0].handle.as_str(), cos[0].scenes), ("peer", 20));
}

#[sqlx::test]
async fn the_profile_says_who_she_worked_with_and_in_how_many_scenes(pool: PgPool) {
    let _silk = member(&pool, "silk", "Silk Shadows").await;
    let _peer = member(&pool, "peer", "Peer Name").await;
    let _other = member(&pool, "other", "Other Person").await;
    import_costars(&pool, &[("silk".into(), "peer".into(), 12.0), ("silk".into(), "other".into(), 1.0)])
        .await
        .expect("import");

    let state = AppState { pool: pool.clone(), cfg: Arc::new(Config::for_test("http://orbital.test")), http: reqwest::Client::new() };
    let app = orbital::build_router(state).await;
    let res = app.oneshot(Request::get("/@silk").body(Body::empty()).unwrap()).await.expect("router");
    assert_eq!(res.status(), StatusCode::OK);
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    let html = String::from_utf8_lossy(&bytes);
    assert!(html.contains("Worked with Silk"), "the card is there");
    assert!(html.contains("12 scenes together"), "heaviest first");
    assert!(html.contains("1 scene together"), "singular for one");
    assert!(html.contains("Same scene on StashDB, not paid placement"), "the label says where it comes from");
    let pos12 = html.find("12 scenes together").unwrap();
    let pos1 = html.find("1 scene together").unwrap();
    assert!(pos12 < pos1, "the 12-scene co-star sorts above the 1-scene one");
}

#[sqlx::test]
async fn no_credits_imported_means_no_card(pool: PgPool) {
    let _silk = member(&pool, "silk", "Silk Shadows").await;
    let state = AppState { pool: pool.clone(), cfg: Arc::new(Config::for_test("http://orbital.test")), http: reqwest::Client::new() };
    let app = orbital::build_router(state).await;
    let res = app.oneshot(Request::get("/@silk").body(Body::empty()).unwrap()).await.expect("router");
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    let html = String::from_utf8_lossy(&bytes);
    assert!(!html.contains("Worked with"), "an empty co-star table renders nothing, not an empty box");
}

/// D77 as a tie-break: two members share the same evidence tags with her; the one she has worked
/// with comes first, and the sidebar says how many scenes together (the 120-way tie measured on
/// live was broken alphabetically before this).
#[sqlx::test]
async fn a_co_star_breaks_a_tag_tie_and_the_sidebar_says_so(pool: PgPool) {
    let silk = member(&pool, "silk", "Silk Shadows").await;
    let peer = member(&pool, "peer", "Peer Name").await;
    let _alpha = member(&pool, "aaa-twin", "Twin Name").await;
    for (user, tag) in [(silk, "sextpanther"), (silk, "throne"), (peer, "sextpanther"), (peer, "throne"),
                        (_alpha, "sextpanther"), (_alpha, "throne")] {
        sqlx::query("INSERT INTO tags (user_id, tag_slug) VALUES ($1, $2)")
            .bind(user).bind(tag).execute(&pool).await.expect("tag");
    }
    import_costars(&pool, &[("silk".into(), "peer".into(), 12.0)]).await.expect("import");

    let rows = store::similar_members(&pool, silk, 5).await.expect("similar").0;
    let handles: Vec<&str> = rows.iter().map(|r| r.handle.as_str()).collect();
    assert_eq!(handles, vec!["peer", "aaa-twin"], "the co-star sorts above the alphabetically earlier twin");
    assert_eq!(rows[0].costars, Some(12));
    assert_eq!(rows[1].costars, None);

    // The sidebar sentence says the same thing.
    let state = AppState { pool: pool.clone(), cfg: Arc::new(Config::for_test("http://orbital.test")), http: reqwest::Client::new() };
    let app = orbital::build_router(state).await;
    let res = app.oneshot(Request::get("/@silk").body(Body::empty()).unwrap()).await.expect("router");
    let bytes = res.into_body().collect().await.expect("body").to_bytes();
    let html = String::from_utf8_lossy(&bytes);
    assert!(html.contains("shares sextpanther, throne · 12 scenes together"), "the tie-break is visible");
}
