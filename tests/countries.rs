//! D71: a creator's country comes from the bio's "Based in XX." phrase (38,177 of 62,317 live
//! members carry it) and search can narrow by one country or by a region's static list of codes.
//! Nothing finer than a country exists, and a bio that names none stays NULL.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use orbital::config::Config;
use orbital::store::{self, SearchOpts};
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

async fn get_with(app: &Router, path: &str, header: Option<(&str, &str)>) -> (StatusCode, String) {
    let mut req = Request::get(path);
    if let Some((k, v)) = header {
        req = req.header(k, v);
    }
    let res = app.clone().oneshot(req.body(Body::empty()).unwrap()).await.expect("router answered");
    let status = res.status();
    let body = res.into_body().collect().await.expect("body").to_bytes();
    (status, String::from_utf8_lossy(&body).into_owned())
}

async fn member(pool: &PgPool, handle: &str, bio: &str, category: &str) -> Uuid {
    let user: Uuid = sqlx::query_scalar(
        "INSERT INTO users (handle, display_name, bio, trust_level) VALUES ($1, $1, $2, 0) RETURNING id",
    )
    .bind(handle)
    .bind(bio)
    .fetch_one(pool)
    .await
    .expect("user");
    let entity: Uuid = sqlx::query_scalar(
        "INSERT INTO entities (slug, kind, canonical_key, title, category_slug)
         VALUES ($1, 'person', $2, $1, $3) RETURNING id",
    )
    .bind(handle)
    .bind(format!("https://example.test/{handle}"))
    .bind(category)
    .fetch_one(pool)
    .await
    .expect("entity");
    sqlx::query("INSERT INTO entity_people (entity_id, user_id, role) VALUES ($1, $2, 'subject')")
        .bind(entity)
        .bind(user)
        .execute(pool)
        .await
        .expect("link");
    user
}

#[sqlx::test]
async fn the_backfill_reads_the_country_out_of_the_bio_and_never_guesses(pool: PgPool) {
    sqlx::query("INSERT INTO categories (slug, label, sort, nsfw) VALUES ('youtube', 'YouTube', 1, false) ON CONFLICT DO NOTHING")
        .execute(&pool)
        .await
        .expect("category");
    member(&pool, "spainish", "Trans performer. 12 scenes catalogued. Based in ES.", "youtube").await;
    member(&pool, "american", "Based in US.", "youtube").await;
    member(&pool, "nowhere", "Lives somewhere. No country phrase.", "youtube").await;

    let (users, entities) = store::backfill_countries(&pool).await.expect("backfill");
    assert_eq!((users, entities), (2, 2), "two users and their entities filled, the third left NULL");

    let es: Option<String> = sqlx::query_scalar("SELECT country FROM users WHERE handle = 'spainish'")
        .fetch_one(&pool)
        .await
        .expect("row");
    assert_eq!(es.as_deref(), Some("ES"));
    let none: Option<String> = sqlx::query_scalar("SELECT country FROM users WHERE handle = 'nowhere'")
        .fetch_one(&pool)
        .await
        .expect("row");
    assert_eq!(none, None, "a bio that names no country is NULL, not a guess");

    // Idempotent: a second run touches nothing.
    let again = store::backfill_countries(&pool).await.expect("again");
    assert_eq!(again, (0, 0));

    // The options are the countries that have members.
    let opts = store::country_options(&pool, false).await.expect("options");
    let mut codes: Vec<String> = opts.iter().map(|(c, _)| c.clone()).collect();
    codes.sort();
    assert_eq!(codes, vec!["ES".to_string(), "US".to_string()]);
}

#[sqlx::test]
async fn a_country_and_a_region_narrow_the_same_search(pool: PgPool) {
    sqlx::query("INSERT INTO categories (slug, label, sort, nsfw) VALUES ('youtube', 'YouTube', 1, false) ON CONFLICT DO NOTHING")
        .execute(&pool)
        .await
        .expect("category");
    member(&pool, "spainish", "Based in ES.", "youtube").await;
    member(&pool, "french", "Based in FR.", "youtube").await;
    member(&pool, "american", "Based in US.", "youtube").await;
    member(&pool, "nowhere", "No phrase here.", "youtube").await;
    store::backfill_countries(&pool).await.expect("backfill");

    let es = vec!["ES".to_string()];
    let one = store::search_filtered(
        &pool,
        "",
        false,
        SearchOpts { min_followers: None, category: Some("youtube"), order: None, countries: Some(&es) },
    )
    .await
    .expect("search");
    let handles: Vec<&str> = one.0.iter().map(|m| m.handle.as_str()).collect();
    assert_eq!(handles, vec!["spainish"], "country=ES lists the Spanish member only");

    let eu: Vec<String> = orbital::geo::region_codes("eu").unwrap().iter().map(|c| c.to_string()).collect();
    let region = store::search_filtered(
        &pool,
        "",
        false,
        SearchOpts { min_followers: None, category: Some("youtube"), order: None, countries: Some(&eu) },
    )
    .await
    .expect("search");
    let mut handles: Vec<&str> = region.0.iter().map(|m| m.handle.as_str()).collect();
    handles.sort();
    assert_eq!(handles, vec!["french", "spainish"], "eu holds both European members, not the American");

    let none = store::search_filtered(
        &pool,
        "",
        false,
        SearchOpts { min_followers: None, category: Some("youtube"), order: None, countries: None },
    )
    .await
    .expect("search");
    assert_eq!(none.0.len(), 4, "no country filter lists everybody");
}

#[sqlx::test]
async fn an_adult_only_country_is_offered_only_to_a_reader_who_asked_for_adult(pool: PgPool) {
    sqlx::query("INSERT INTO categories (slug, label, sort, nsfw) VALUES ('youtube', 'YouTube', 1, false) ON CONFLICT DO NOTHING")
        .execute(&pool)
        .await
        .expect("category");
    let es = member(&pool, "spainish", "Based in ES.", "youtube").await;
    sqlx::query("INSERT INTO user_verticals (user_id, vertical_slug, role) VALUES ($1, 'nsfw', 'primary')")
        .bind(es)
        .execute(&pool)
        .await
        .expect("vertical");
    store::backfill_countries(&pool).await.expect("backfill");

    let sfw = store::country_options(&pool, false).await.expect("options");
    assert!(sfw.is_empty(), "a country whose members are all adult-flagged is not offered by default");
    let adult = store::country_options(&pool, true).await.expect("options");
    assert_eq!(adult, vec![("ES".to_string(), 1)], "it is offered once adult profiles are asked for");

    let app = app(pool.clone()).await;
    let (_s, body) = get_with(&app, "/search?country=ES", None).await;
    assert!(!body.contains("/@spainish"), "the default search hides the adult-flagged member");
    let (_s, body) = get_with(&app, "/search?country=ES&adult=1", None).await;
    assert!(body.contains("/@spainish"), "adult=1 lists them");
    let (_s, body) = get_with(&app, "/search?q=&adult=1", None).await;
    assert!(body.contains("Spain (1)"), "the select shows the country with its count for an adult reader");
    assert!(body.contains("aria-label=\"Country\""), "and the selects are there for that reader");
    let (_s, body) = get_with(&app, "/search?q=", None).await;
    assert!(!body.contains("Spain (1)"), "and not for the default reader");
    assert!(!body.contains("aria-label=\"Country\""), "with no visible countries the selects are not offered at all");
    let (_s, body) = get_with(&app, "/search?q=", Some(("cf-ipcountry", "ES"))).await;
    assert!(!body.contains("In my country"), "and a country with nothing to list gets no chip");
}

#[sqlx::test]
async fn the_search_page_filters_by_country_and_offers_the_visitors_own(pool: PgPool) {
    sqlx::query("INSERT INTO categories (slug, label, sort, nsfw) VALUES ('youtube', 'YouTube', 1, false) ON CONFLICT DO NOTHING")
        .execute(&pool)
        .await
        .expect("category");
    member(&pool, "spainish", "Based in ES.", "youtube").await;
    member(&pool, "american", "Based in US.", "youtube").await;
    store::backfill_countries(&pool).await.expect("backfill");
    let app = app(pool.clone()).await;

    // A filter with no text at all: the country is the query.
    let (status, body) = get_with(&app, "/search?country=ES", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("/@spainish"), "the Spanish member is listed");
    assert!(!body.contains("/@american"), "the American member is not");

    // The region is turned into its list of codes.
    let (status, body) = get_with(&app, "/search?region=latam", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(!body.contains("/@spainish"), "Spain is not in Latin America");
    assert!(!body.contains("/@american"), "the US is not in Latin America either");
    assert!(!body.contains("In the catalogue"), "no unfiltered catalogue section beside a filtered list");

    // The edge header gives the visitor's country: the chip offers it, nothing is stored.
    let (status, body) = get_with(&app, "/search?q=", Some(("cf-ipcountry", "ES"))).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("In my country (Spain)"), "the chip names the visitor's country");
    assert!(body.contains("country=ES"), "and links to that filter");
    // With the filter already set there is no chip to press.
    let (_status, body) = get_with(&app, "/search?country=ES", Some(("cf-ipcountry", "ES"))).await;
    assert!(!body.contains("In my country"), "no chip when the filter is already that country");
    // An unknown edge code is ignored.
    let (_status, body) = get_with(&app, "/search?q=", Some(("cf-ipcountry", "XX"))).await;
    assert!(!body.contains("In my country"), "XX is not a country");

    // The API answers the same filter with the country on every member.
    let (status, body) = get_with(&app, "/api/v1/search?country=ES", None).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("\"handle\":\"spainish\""), "the API lists the Spanish member: {body:.300}");
    assert!(body.contains("\"country\":\"ES\""), "and reports the country");
    let (_status, body) = get_with(&app, "/api/v1/search?region=eu", None).await;
    assert!(body.contains("spainish") && !body.contains("american"), "the API understands the region too");
}
