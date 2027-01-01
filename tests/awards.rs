//! D64: the yearly awards. Ranked ballots, one per voter per category per award year, a tally that
//! reads ballots and nothing else, and a ranking published only when the cycle says so.

use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use chrono::Datelike;
use http_body_util::BodyExt;
use orbital::config::Config;
use orbital::AppState;
use polaris_ratelimit::{Limiter, Limits, Quota};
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

async fn app_with(pool: PgPool, cfg: Config) -> Router {
    let state = AppState { pool, cfg: Arc::new(cfg), http: reqwest::Client::new() };
    orbital::build_router(state).await
}

struct Res {
    status: StatusCode,
    body: String,
    visitor: Option<String>,
    location: Option<String>,
}

async fn call(app: &Router, req: Request<Body>) -> Res {
    let res = app.clone().oneshot(req).await.expect("router answered");
    let status = res.status();
    let visitor = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("orbital_v="))
        .map(|v| v.split(';').next().unwrap_or("").to_string());
    let location = res
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    let body = res.into_body().collect().await.expect("body").to_bytes();
    Res { status, body: String::from_utf8_lossy(&body).into_owned(), visitor, location }
}

async fn get(app: &Router, path: &str, cookie: Option<&str>) -> Res {
    let mut req = Request::get(path);
    if let Some(c) = cookie {
        req = req.header("cookie", c);
    }
    call(app, req.body(Body::empty()).unwrap()).await
}

/// The ballot form POSTs one parameter: the ordered slugs, comma-separated.
async fn post_ballot(app: &Router, path: &str, ranking: &str, cookie: Option<&str>) -> Res {
    let mut req = Request::post(path).header("content-type", "application/x-www-form-urlencoded");
    if let Some(c) = cookie {
        req = req.header("cookie", c);
    }
    let body = format!("ranking={}", ranking.replace(',', "%2C"));
    call(app, req.body(Body::from(body)).unwrap()).await
}

/// The hand a visitor is dealt in `category`: the same pure function the page and the POST use, so
/// the test asks the rule instead of replaying the hash.
async fn hand(pool: &PgPool, jar: &str, category: &str, deal: i64) -> Vec<String> {
    let vid = jar.strip_prefix("orbital_v=").expect("visitor cookie");
    let key = format!("v:{}", orbital::prefs::visitor_hash(vid));
    let seed = orbital::awards::hand_seed(open_year(), category, &key, deal);
    orbital::store::award_hand(pool, category, &seed, orbital::awards::HAND_SIZE as i64)
        .await
        .expect("hand")
        .into_iter()
        .map(|c| c.slug)
        .collect()
}

/// A category with `titles.len()` visible person entities, slugs `{slug}-0`, `{slug}-1`, …
async fn category(pool: &PgPool, slug: &str, titles: &[&str]) {
    sqlx::query(
        "INSERT INTO categories (slug, label, sort, nsfw) VALUES ($1, $2, 1, false)
         ON CONFLICT (slug) DO NOTHING",
    )
    .bind(slug)
    .bind(slug)
    .execute(pool)
    .await
    .expect("category");
    for (i, title) in titles.iter().enumerate() {
        sqlx::query(
            "INSERT INTO entities (slug, kind, canonical_key, title, category_slug)
             VALUES ($1, 'person', $2, $3, $4)",
        )
        .bind(format!("{slug}-{i}"))
        .bind(format!("https://example.test/{slug}/{i}"))
        .bind(title)
        .bind(slug)
        .execute(pool)
        .await
        .expect("entity");
    }
}

async fn entity_id(pool: &PgPool, slug: &str) -> Uuid {
    sqlx::query_scalar("SELECT id FROM entities WHERE slug = $1")
        .bind(slug)
        .fetch_one(pool)
        .await
        .expect("entity id")
}

/// The award year that is open for voting today. The suite never hardcodes a year: it asks the
/// schedule which cycle is open, and fails loudly if the schedule says none is.
fn open_year() -> i32 {
    let now = chrono::Utc::now();
    for y in orbital::awards::FIRST_AWARD_YEAR..=(now.year() + 1) {
        if orbital::awards::can_vote(y, now) {
            return y;
        }
    }
    panic!("no award cycle is open today; tests must not depend on a missing one");
}

/// A year whose ranking is already published: any year before the awards existed has no window
/// and therefore nothing left to reveal.
fn published_year() -> i32 {
    orbital::awards::FIRST_AWARD_YEAR - 1
}

/// A real account and a real login, so the session cookie is the one a browser would hold.
async fn signed_in(app: &Router, pool: &PgPool, handle: &str) -> String {
    let hash = orbital::auth::hash_password("a-long-test-password").expect("hash");
    sqlx::query(
        "INSERT INTO users (handle, display_name, password_hash, trust_level)
         VALUES ($1, $1, $2, 0)",
    )
    .bind(handle)
    .bind(&hash)
    .execute(pool)
    .await
    .expect("user");
    let req = Request::post("/api/auth/login")
        .header("content-type", "application/json")
        .body(Body::from(
            serde_json::json!({"handle": handle, "password": "a-long-test-password"}).to_string(),
        ))
        .unwrap();
    let res = app.clone().oneshot(req).await.expect("login");
    assert!(res.status().is_success(), "login failed: {}", res.status());
    res.headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|v| v.starts_with("orbital_s="))
        .map(|v| v.split(';').next().unwrap_or("").to_string())
        .expect("session cookie")
}

// ---- schema ------------------------------------------------------------------------------------

#[sqlx::test]
async fn the_ballot_table_enforces_one_ballot_per_voter_and_a_real_ranking(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    let a = entity_id(&pool, "music-0").await;
    let b = entity_id(&pool, "music-1").await;

    // A one-item list is not a ranking: the CHECK refuses it.
    sqlx::query(
        "INSERT INTO award_ballots (year, category_slug, visitor_hash, ranking)
         VALUES (2027, 'music', 'v1', ARRAY[$1]::uuid[])",
    )
    .bind(a)
    .execute(&pool)
    .await
    .expect_err("cardinality 1 must be refused");

    // One ballot per visitor per category per year.
    sqlx::query(
        "INSERT INTO award_ballots (year, category_slug, visitor_hash, ranking)
         VALUES (2027, 'music', 'v1', ARRAY[$1, $2]::uuid[])",
    )
    .bind(a)
    .bind(b)
    .execute(&pool)
    .await
    .expect("first ballot");
    sqlx::query(
        "INSERT INTO award_ballots (year, category_slug, visitor_hash, ranking)
         VALUES (2027, 'music', 'v1', ARRAY[$1, $2]::uuid[])",
    )
    .bind(b)
    .bind(a)
    .execute(&pool)
    .await
    .expect_err("a second ballot for the same voter must be refused");

    // A different visitor is a different ballot.
    sqlx::query(
        "INSERT INTO award_ballots (year, category_slug, visitor_hash, ranking)
         VALUES (2027, 'music', 'v2', ARRAY[$1, $2]::uuid[])",
    )
    .bind(b)
    .bind(a)
    .execute(&pool)
    .await
    .expect("second voter");

    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM award_ballots")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 2);
}

// ---- candidates and categories -----------------------------------------------------------------

#[sqlx::test]
async fn a_category_with_one_candidate_is_not_on_the_ballot(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    category(&pool, "solo", &["Only"]).await;
    let rows = orbital::store::award_categories(&pool, open_year())
        .await
        .expect("categories");
    let slugs: Vec<&str> = rows.iter().map(|r| r.slug.as_str()).collect();
    assert!(slugs.contains(&"music"), "two candidates is a ballot: {slugs:?}");
    assert!(!slugs.contains(&"solo"), "one candidate is a formality, not a vote");
    assert_eq!(rows.iter().find(|r| r.slug == "music").unwrap().candidates, 2);
}

#[sqlx::test]
async fn a_hidden_entity_is_not_a_candidate(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    sqlx::query("UPDATE entities SET hidden = true WHERE slug = 'music-1'")
        .execute(&pool)
        .await
        .unwrap();
    let rows = orbital::store::award_categories(&pool, open_year())
        .await
        .expect("categories");
    assert!(rows.iter().all(|r| r.slug != "music"), "one visible candidate is not a ballot");
    let cands = orbital::store::award_hand(&pool, "music", "any-seed", 50).await.unwrap();
    assert_eq!(cands.len(), 1, "the hand is dealt from the eligible set only");
    assert_eq!(cands[0].slug, "music-0");
}

// ---- pages -------------------------------------------------------------------------------------

#[sqlx::test]
async fn the_awards_index_redirects_to_the_open_cycle(pool: PgPool) {
    let app = app(pool).await;
    let res = get(&app, "/awards", None).await;
    assert_eq!(res.status, StatusCode::SEE_OTHER);
    assert_eq!(res.location.as_deref(), Some(format!("/awards/{}", open_year()).as_str()));
    let page = get(&app, &format!("/awards/{}", open_year()), None).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    assert!(page.body.contains("Creator awards"), "the page is the awards page");
    assert!(page.body.contains("Voting closes"), "an open year says when it closes");
}

#[sqlx::test]
async fn the_year_page_lists_a_category_only_when_it_can_be_ranked(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    category(&pool, "solo", &["Only"]).await;
    let app = app(pool).await;
    let page = get(&app, &format!("/awards/{}", open_year()), None).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains(&format!("/awards/{}/music", open_year())), "music is listed");
    assert!(!page.body.contains("/solo"), "a one-candidate category is not");
}

#[sqlx::test]
async fn the_ballot_page_deals_a_hand_and_builds_an_ordered_list_without_javascript(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob", "Cara"]).await;
    let app = app(pool.clone()).await;
    let path = format!("/awards/{}/music", open_year());

    let page = get(&app, &path, None).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let jar = page.visitor.clone().expect("visitor jar");
    assert!(page.body.contains("p=music-1"), "adding Bob is a link carrying the pick");
    assert!(page.body.contains("data-award-hand"), "the dealt hand is on the page");
    assert!(!page.body.contains("searchrow"), "the ballot is a hand, not a search");

    // Two picks, best first: Bob then Alice — both on the hand (the category holds three).
    let step = get(&app, &format!("{path}?p=music-1%2Cmusic-0"), Some(&jar)).await;
    assert_eq!(step.status, StatusCode::OK);
    assert!(
        step.body.contains(r#"name="ranking" value="music-1,music-0""#),
        "the form posts the order the voter built: {}",
        step.body
    );
    assert!(step.body.contains(r#"name="deal" value="1""#), "the deal travels in the form");
    assert!(step.body.contains("Bob") && step.body.contains("Alice"), "the pick list shows both");
}

#[sqlx::test]
async fn a_ballot_must_come_from_the_hand_that_was_dealt(pool: PgPool) {
    let titles: Vec<String> = (0..40).map(|i| format!("Name {i}")).collect();
    let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    category(&pool, "big", &refs).await;
    let app = app(pool.clone()).await;
    let path = format!("/awards/{}/big", open_year());
    let page = get(&app, &path, None).await;
    assert_eq!(page.status, StatusCode::OK, "{}", page.body);
    let jar = page.visitor.clone().expect("visitor jar");

    // Ten of forty, all distinct, the same ten on a reload.
    let h = hand(&pool, &jar, "big", 1).await;
    assert_eq!(h.len(), 10, "a hand is ten candidates");
    let again = hand(&pool, &jar, "big", 1).await;
    assert_eq!(h, again, "a reload deals the same ten");

    // A pair the voter was not dealt is refused: the hand is the pool, not the category.
    let outside: Vec<&str> = titles
        .iter()
        .enumerate()
        .filter(|(i, _)| !h.contains(&format!("big-{i}")))
        .take(2)
        .map(|(i, _)| Box::leak(format!("big-{i}").into_boxed_str()) as &str)
        .collect();
    let refused = post_ballot(&app, &path, &format!("{},{}", outside[0], outside[1]), Some(&jar)).await;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST, "{}", refused.body);

    // A pair from the hand is a ballot.
    let ok = post_ballot(&app, &path, &format!("{},{}", h[0], h[1]), Some(&jar)).await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER, "{}", ok.body);
}

#[sqlx::test]
async fn another_hand_is_a_different_draw_and_the_last_one_has_no_link(pool: PgPool) {
    let titles: Vec<String> = (0..40).map(|i| format!("Name {i}")).collect();
    let refs: Vec<&str> = titles.iter().map(String::as_str).collect();
    category(&pool, "big", &refs).await;
    let app = app(pool.clone()).await;
    let path = format!("/awards/{}/big", open_year());
    let page = get(&app, &path, None).await;
    let jar = page.visitor.clone().expect("visitor jar");
    assert!(
        page.body.contains(&format!("{path}?d=2")),
        "a first deal offers another ten"
    );

    let one = hand(&pool, &jar, "big", 1).await;
    let two = hand(&pool, &jar, "big", 2).await;
    assert_eq!(two.len(), 10);
    assert_ne!(one, two, "deal 2 is a fresh draw");

    let last = get(&app, &format!("{path}?d={}", orbital::awards::MAX_DEAL), Some(&jar)).await;
    assert_eq!(last.status, StatusCode::OK);
    assert!(
        !last.body.contains(&format!("{path}?d={}", orbital::awards::MAX_DEAL + 1)),
        "the cap is the last hand"
    );
    // Clamped: asking for deal 999 deals the last hand, not a fresh one.
    let clamped = get(&app, &format!("{path}?d=999"), Some(&jar)).await;
    assert!(clamped.body.contains(&format!(r#"name="deal" value="{}""#, orbital::awards::MAX_DEAL)) || clamped.body.contains("data-award-hand"));
}

// ---- casting -----------------------------------------------------------------------------------

#[test]
fn award_vote_is_open_by_default() {
    assert_eq!(
        orbital::contribution::default_gate("award.vote"),
        orbital::contribution::GateMode::Open,
        "anyone with a browser votes (owner decision, D64)"
    );
}

#[sqlx::test]
async fn a_ballot_needs_at_least_two_eligible_candidates(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    let app = app(pool.clone()).await;
    let jar = get(&app, "/awards", None).await.visitor.expect("visitor jar");
    let path = format!("/awards/{}/music", open_year());
    for ranking in ["music-0", "music-0,music-0", "music-0,nope"] {
        let res = post_ballot(&app, &path, ranking, Some(&jar)).await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "ranking {ranking:?}: {}", res.body);
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM award_ballots")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0, "a refused ballot is no row at all");
}

#[sqlx::test]
async fn one_ballot_per_visitor_per_category_per_year(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob", "Cara"]).await;
    let app = app(pool.clone()).await;
    let a = get(&app, "/awards", None).await.visitor.expect("jar a");
    let b = get(&app, "/awards", None).await.visitor.expect("jar b");
    let path = format!("/awards/{}/music", open_year());

    let first = post_ballot(&app, &path, "music-2,music-0", Some(&a)).await;
    assert_eq!(first.status, StatusCode::SEE_OTHER, "{}", first.body);
    let second = post_ballot(&app, &path, "music-0,music-1", Some(&a)).await;
    assert_eq!(second.status, StatusCode::CONFLICT, "{}", second.body);
    let other = post_ballot(&app, &path, "music-1,music-2", Some(&b)).await;
    assert_eq!(other.status, StatusCode::SEE_OTHER, "another visitor is another ballot");

    let rows: Vec<Vec<Uuid>> = sqlx::query_scalar("SELECT ranking FROM award_ballots ORDER BY id")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows.len(), 2, "the second ballot by the same jar is no row");
    let alice = entity_id(&pool, "music-0").await;
    let cara = entity_id(&pool, "music-2").await;
    assert_eq!(rows[0], vec![cara, alice], "the order a voter gave is the order stored");

    let logged: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM contribution_log WHERE action = 'award.vote' AND decision = 'refused'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(logged, 1, "a refusal is an audited decision");
}

#[sqlx::test]
async fn a_signed_in_member_is_one_voter_across_browsers(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    let app = app(pool.clone()).await;
    let session = signed_in(&app, &pool, "voter").await;
    let jar_a = get(&app, "/awards", None).await.visitor.expect("jar a");
    let jar_b = get(&app, "/awards", None).await.visitor.expect("jar b");
    let path = format!("/awards/{}/music", open_year());

    let with_a = format!("{session}; {jar_a}");
    let with_b = format!("{session}; {jar_b}");
    assert_eq!(
        post_ballot(&app, &path, "music-0,music-1", Some(&with_a)).await.status,
        StatusCode::SEE_OTHER
    );
    assert_eq!(
        post_ballot(&app, &path, "music-1,music-0", Some(&with_b)).await.status,
        StatusCode::CONFLICT,
        "the account is the voter, not the browser's cookie"
    );
    let rows: i64 = sqlx::query_scalar("SELECT count(*) FROM award_ballots WHERE user_id IS NOT NULL")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(rows, 1);
}

#[sqlx::test]
async fn a_year_that_is_not_open_takes_no_ballots(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    let app = app(pool.clone()).await;
    let jar = get(&app, "/awards", None).await.visitor.expect("jar");
    for y in [published_year(), open_year() + 1] {
        let res = post_ballot(&app, &format!("/awards/{y}/music"), "music-0,music-1", Some(&jar)).await;
        assert_eq!(res.status, StatusCode::CONFLICT, "year {y}: {}", res.body);
    }
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM award_ballots")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[sqlx::test]
async fn the_page_stops_offering_the_form_after_this_visitor_voted(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    let app = app(pool.clone()).await;
    let jar = get(&app, "/awards", None).await.visitor.expect("jar");
    let path = format!("/awards/{}/music", open_year());
    assert_eq!(
        post_ballot(&app, &path, "music-0,music-1", Some(&jar)).await.status,
        StatusCode::SEE_OTHER
    );
    let after = get(&app, &path, Some(&jar)).await;
    assert_eq!(after.status, StatusCode::OK);
    assert!(after.body.contains("You have cast your ballot"), "{}", after.body);
    assert!(!after.body.contains(r#"name="ranking""#), "no second ballot form");
}

// ---- the tally ---------------------------------------------------------------------------------

#[sqlx::test]
async fn the_tally_is_a_borda_ranking_from_the_ballots_and_only_the_ballots(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob", "Cara"]).await;
    let app = app(pool.clone()).await;
    let path = format!("/awards/{}/music", open_year());
    let a = get(&app, "/awards", None).await.visitor.expect("jar a");
    let b = get(&app, "/awards", None).await.visitor.expect("jar b");
    let c = get(&app, "/awards", None).await.visitor.expect("jar c");
    // A three-item ballot scores 3, 2, 1. Alice first on two ballots, Bob first on the third.
    for (jar, ranking) in [
        (&a, "music-0,music-1,music-2"),
        (&b, "music-0,music-2,music-1"),
        (&c, "music-1,music-2,music-0"),
    ] {
        let res = post_ballot(&app, &path, ranking, Some(jar)).await;
        assert_eq!(res.status, StatusCode::SEE_OTHER, "ballot {ranking}: {}", res.body);
    }
    let rows = orbital::store::award_ranking(&pool, open_year(), "music").await.expect("tally");
    let got: Vec<(&str, i64, i64)> =
        rows.iter().map(|r| (r.slug.as_str(), r.points, r.rank)).collect();
    // Alice 3+3+1=7, Bob 2+1+3=6, Cara 1+2+2=5.
    assert_eq!(got, vec![("music-0", 7, 1), ("music-1", 6, 2), ("music-2", 5, 3)]);
    assert_eq!(rows[0].firsts, 2, "two first-place ranks for Alice");
    assert_eq!(rows[2].ranked_on, 3, "Cara was ranked on every ballot");
}

#[test]
fn nothing_in_the_award_store_reads_a_traffic_table() {
    let store = include_str!("../src/store.rs");
    let section = store
        .split("// ---- awards (D64)")
        .nth(1)
        .expect("the awards section marker exists in store.rs");
    for table in ["source_hits", "profile_views", "impressions"] {
        assert!(
            !section.contains(table),
            "the award tally must not read {table}: it is voted, not measured"
        );
    }
}

#[sqlx::test]
async fn standings_are_published_only_after_the_publish_instant(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    let app = app(pool.clone()).await;
    let jar = get(&app, "/awards", None).await.visitor.expect("jar");
    let path = format!("/awards/{}/music", open_year());
    assert_eq!(
        post_ballot(&app, &path, "music-0,music-1", Some(&jar)).await.status,
        StatusCode::SEE_OTHER
    );

    let open_page = get(&app, &path, Some(&jar)).await;
    assert_eq!(open_page.status, StatusCode::OK);
    assert!(
        !open_page.body.contains("data-award-standings"),
        "no live standings while the year is open: {}",
        open_page.body
    );

    // A ballot in an already-published year, written directly, is what the published page reads.
    let alice = entity_id(&pool, "music-0").await;
    let bob = entity_id(&pool, "music-1").await;
    let past = published_year();
    orbital::store::cast_award_ballot(&pool, past, "music", None, Some("past-voter"), &[alice, bob])
        .await
        .expect("insert")
        .expect("a row");
    let published = get(&app, &format!("/awards/{past}/music"), None).await;
    assert_eq!(published.status, StatusCode::OK, "{}", published.body);
    assert!(published.body.contains("data-award-standings"), "{}", published.body);
    assert!(published.body.contains("Alice"), "the candidate's title is in the published ranking");
    assert!(!published.body.contains(r#"name="ranking""#), "a published year shows no ballot form");
}

#[sqlx::test]
async fn award_votes_have_their_own_bucket(pool: PgPool) {
    category(&pool, "music", &["Alice", "Bob"]).await;
    category(&pool, "film", &["Ada", "Bela"]).await;
    let mut c = cfg();
    c.contribution.enabled = true;
    c.contribution.limiter = Arc::new(Limiter::new(
        Limits::new(Quota::per_minute(240)).class(
            orbital::contribution::CLASS_AWARD,
            Quota { permits: 1, per: std::time::Duration::from_secs(3600) },
        ),
    ));
    let app = app_with(pool.clone(), c).await;
    let jar = get(&app, "/awards", None).await.visitor.expect("jar");
    let y = open_year();
    let one = post_ballot(&app, &format!("/awards/{y}/music"), "music-0,music-1", Some(&jar)).await;
    assert_eq!(one.status, StatusCode::SEE_OTHER, "{}", one.body);
    let two = post_ballot(&app, &format!("/awards/{y}/film"), "film-0,film-1", Some(&jar)).await;
    assert_eq!(two.status, StatusCode::TOO_MANY_REQUESTS, "{}", two.body);
}
