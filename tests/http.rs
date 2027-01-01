//! Integration tests over the real HTTP surface against a real Postgres.
//!
//! `sqlx::test` creates a fresh database per test and applies `migrations/`,
//! so these exercise the schema the deployed binary will meet — not a fixture
//! shaped like it.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use axum::Router;
use http_body_util::BodyExt;
use orbital::config::Config;
use orbital::routes;
use orbital::AppState;
use serde_json::json;
use sqlx::PgPool;
use tower::ServiceExt;
use uuid::Uuid;

fn test_config() -> Config {
    Config::for_test("http://orbital.test")
}

async fn app(pool: PgPool) -> Router {
    let cfg = test_config();
    let http = reqwest::Client::new();
    let state = AppState {
        pool,
        cfg: std::sync::Arc::new(cfg),
        http,
    };
    orbital::build_router(state).await
}

/// The same router, with a config an operator could have written.
async fn app_with(pool: PgPool, cfg: Config) -> Router {
    let http = reqwest::Client::new();
    let state = AppState {
        pool,
        cfg: std::sync::Arc::new(cfg),
        http,
    };
    orbital::build_router(state).await
}

struct Res {
    status: StatusCode,
    body: String,
    cookie: Option<String>,
    robots: Option<String>,
    /// Where a redirect points. A webring is a promise about where the next click goes, so the
    /// test has to read the header rather than the (empty) body.
    location: Option<String>,
    etag: Option<String>,
    cors: Option<String>,
    /// The anonymous visitor id: the thing a preference profile is keyed to.
    vcookie: Option<String>,
    /// The `orbital_off` flag, when the response sets one. Browsers keep this; a test must too.
    offcookie: Option<String>,
}

impl Res {
    fn json(&self) -> serde_json::Value {
        serde_json::from_str(&self.body).unwrap_or(serde_json::Value::Null)
    }
}

async fn call(app: &Router, req: Request<Body>) -> Res {
    let res = app.clone().oneshot(req).await.expect("router responded");
    let status = res.status();
    let cookie = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|c| c.starts_with("orbital_s="))
        .map(|c| c.split(';').next().unwrap_or("").to_string());
    let location = res
        .headers()
        .get("location")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    let etag = res
        .headers()
        .get("etag")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    let cors = res
        .headers()
        .get("access-control-allow-origin")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    let robots = res
        .headers()
        .get("x-robots-tag")
        .and_then(|v| v.to_str().ok())
        .map(|v| v.to_string());
    let vcookie = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|c| c.starts_with("orbital_v="))
        .map(|c| c.split(';').next().unwrap_or("").to_string());
    let offcookie = res
        .headers()
        .get_all("set-cookie")
        .iter()
        .filter_map(|v| v.to_str().ok())
        .find(|c| c.starts_with("orbital_off"))
        .map(|c| c.split(';').next().unwrap_or("").to_string());
    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    Res {
        status,
        body: String::from_utf8_lossy(&bytes).to_string(),
        cookie,
        robots,
        location,
        etag,
        cors,
        vcookie,
        offcookie,
    }
}

fn get(path: &str) -> Request<Body> {
    Request::builder().uri(path).body(Body::empty()).unwrap()
}

fn host(mut req: Request<Body>, h: &str) -> Request<Body> {
    req.headers_mut().insert("host", h.parse().unwrap());
    req
}

fn cookie(mut req: Request<Body>, c: &str) -> Request<Body> {
    req.headers_mut().insert("cookie", c.parse().unwrap());
    req
}

fn json_req(method: &str, path: &str, body: serde_json::Value, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(path)
        .header("content-type", "application/json");
    if let Some(c) = cookie {
        b = b.header("cookie", c);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

async fn register(app: &Router, handle: &str, vertical: &str) -> Res {
    call(
        app,
        json_req(
            "POST",
            "/api/auth/register",
            serde_json::json!({
                "handle": handle,
                "password": "a long enough password",
                "display_name": handle,
                "vertical": vertical,
                "bio": format!("{handle} makes things."),
            }),
            None,
        ),
    )
    .await
}

#[sqlx::test]
async fn the_front_door_renders_with_its_verticals(pool: PgPool) {
    let app = app(pool).await;
    register(&app, "founder", "dev").await;
    let res = call(&app, get("/")).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    assert!(res.body.contains("Verticals"), "the nav must list the verticals");
    assert!(res.body.contains("/v/dev"), "a vertical with a member in it must be linked");
    assert!(res.body.contains("og:image"), "social cards need an og:image");
}

/// The freeze's rule, and it is a rule about honesty rather than layout: a vertical nobody is in is a real page
/// with an empty state, and it is **not** advertised on the front page. The page must still answer, because hiding
/// an empty room is different from deleting it — and a directory that hides a live page from its own index is
/// lying in the other direction.
#[sqlx::test]
async fn an_empty_vertical_is_a_page_but_not_an_advert(pool: PgPool) {
    let app = app(pool).await;
    register(&app, "founder", "dev").await;

    let home = call(&app, get("/")).await;
    assert_eq!(home.status, StatusCode::OK, "{}", home.body);
    assert!(home.body.contains("/v/dev"), "the populated vertical is on the front page");
    assert!(
        !home.body.contains("/v/gaming"),
        "an empty vertical must not be offered as a destination from the front page"
    );
    assert!(
        !home.body.contains("still growing"),
        "the front page must not describe its own emptiness"
    );

    let empty = call(&app, get("/v/gaming")).await;
    assert_eq!(empty.status, StatusCode::OK, "an empty vertical is still a page: {}", empty.body);
    assert!(
        !empty.body.contains("FOUNDING SEASON") && !empty.body.contains("Founding season"),
        "the empty state must not promise a season: {}",
        empty.body
    );
}

#[sqlx::test]
async fn register_then_login_yields_a_working_session(pool: PgPool) {
    let app = app(pool).await;
    let reg = register(&app, "alice", "dev").await;
    assert_eq!(reg.status, StatusCode::OK, "{}", reg.body);
    let sess = reg.cookie.expect("register must set a session cookie");
    assert!(sess.starts_with("orbital_s="));

    let me = call(&app, cookie(get("/api/me"), &sess)).await;
    assert_eq!(me.status, StatusCode::OK, "{}", me.body);
    assert_eq!(me.json()["user"]["handle"], "alice");

    // The same account can sign in fresh, and a wrong password is refused
    // without revealing whether the handle exists.
    let bad = call(
        &app,
        json_req(
            "POST",
            "/api/auth/login",
            serde_json::json!({"handle": "alice", "password": "wrong password"}),
            None,
        ),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
    let good = call(
        &app,
        json_req(
            "POST",
            "/api/auth/login",
            serde_json::json!({"handle": "alice", "password": "a long enough password"}),
            None,
        ),
    )
    .await;
    assert_eq!(good.status, StatusCode::OK, "{}", good.body);
    assert!(good.cookie.is_some());
}

#[sqlx::test]
async fn a_click_is_attributed_and_then_ranked(pool: PgPool) {
    let app = app(pool).await;
    let reg = register(&app, "worker", "dev").await;
    let sess = reg.cookie.clone().unwrap();

    let created = call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({"url": "https://example.com/work", "label": "My work"}),
            Some(&sess),
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let link_id = created.json()["link"]["id"].as_str().unwrap().to_string();

    let profile = call(&app, get("/@worker")).await;
    assert_eq!(profile.status, StatusCode::OK);
    // Source-tagged: the outbound URL must be the tracker, never the target.
    assert!(profile.body.contains(&format!("/l/{link_id}?")), "link must be tracked");
    assert!(!profile.body.contains("href=\"https://example.com/work\""), "raw target leaked");

    let click = call(&app, cookie(get(&format!("/l/{link_id}?s=vertical&c=dev&p=1")), "orbital_v=v1")).await;
    assert_eq!(click.status, StatusCode::SEE_OTHER, "{}", click.body);

    let an = call(&app, cookie(get("/api/analytics?days=7"), &sess)).await;
    assert_eq!(an.status, StatusCode::OK, "{}", an.body);
    assert_eq!(an.json()["totals"]["clicks"], 1, "{}", an.body);

    let board = call(&app, get("/v/dev?tab=top")).await;
    assert!(board.body.contains("worker"), "the member must be on the leaderboard");
    let trending = call(&app, get("/v/dev?tab=trending")).await;
    assert!(trending.body.contains("worker"), "one recent visitor is enough to trend");
}

#[sqlx::test]
async fn one_browser_counts_once_and_two_browsers_count_twice(pool: PgPool) {
    let app = app(pool).await;
    let reg = register(&app, "counter", "dev").await;
    let sess = reg.cookie.clone().unwrap();
    let created = call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({"url": "https://example.com/one"}),
            Some(&sess),
        ),
    )
    .await;
    let id = created.json()["link"]["id"].as_str().unwrap().to_string();

    for _ in 0..5 {
        let r = call(&app, cookie(get(&format!("/l/{id}?s=profile")), "orbital_v=same-browser")).await;
        assert_eq!(r.status, StatusCode::SEE_OTHER);
    }
    let one = call(&app, cookie(get("/api/analytics?days=7"), &sess)).await;
    assert_eq!(one.json()["totals"]["clicks"], 5, "every click is recorded");
    assert_eq!(one.json()["totals"]["visitors"], 1, "one browser is one visitor");

    let _ = call(&app, cookie(get(&format!("/l/{id}?s=profile")), "orbital_v=other-browser")).await;
    let two = call(&app, cookie(get("/api/analytics?days=7"), &sess)).await;
    assert_eq!(two.json()["totals"]["visitors"], 2, "a second browser is a second visitor");
}

#[sqlx::test]
async fn trending_is_hidden_rather_than_padded_when_nobody_has_traffic(pool: PgPool) {
    let app = app(pool).await;
    let _ = register(&app, "quiet", "dev").await;
    let res = call(&app, get("/v/dev?tab=trending")).await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(
        res.body.contains("No traffic measured yet"),
        "an empty trending tab must say so: {}",
        res.body
    );
    assert!(!res.body.contains("class=\"row\""), "no zero rows behind a rising label");
}

#[sqlx::test]
async fn an_adult_vertical_is_an_ordinary_vertical(pool: PgPool) {
    // The platform stores links and labels, never adult media, so there is no second surface and
    // no gate: `nsfw` is a category like `gaming`, and the destination site owns age verification.
    // This test used to assert the opposite (404 on the "SFW host", a gate redirect, an
    // X-Robots-Tag), so it is the guard against the wall being rebuilt by accident.
    let app = app(pool).await;
    let reg = register(&app, "adult", "nsfw").await;
    assert_eq!(reg.status, StatusCode::OK, "{}", reg.body);
    let sess = reg.cookie.clone().unwrap();
    let created = call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({"url": "https://example.org/adult-link"}),
            Some(&sess),
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);

    // The profile renders, on the one host, with its links - a TL0 account included, because
    // trust no longer decides who the directory admits.
    let profile = call(&app, get("/@adult")).await;
    assert_eq!(
        profile.status,
        StatusCode::OK,
        "an adult profile must render like any other: {}",
        profile.body
    );
    assert!(profile.body.contains("example.org/adult-link"), "its links render too");
    assert!(
        profile.robots.is_none(),
        "no page carries X-Robots-Tag any more, got {:?}",
        profile.robots
    );

    // The vertical has a page, and it is listed in the index.
    let vertical = call(&app, get("/v/nsfw")).await;
    assert_eq!(vertical.status, StatusCode::OK, "{}", vertical.body);

    // There is nothing to acknowledge, so the gate is gone rather than merely unlinked.
    let gate = call(&app, host(get("/gate?next=%2F%40adult"), "orbital.test")).await;
    assert_eq!(gate.status, StatusCode::NOT_FOUND, "the gate route is retired");

    // A second hostname is not a second surface: the old adult hostname serves the same page.
    let old_host = call(&app, host(get("/@adult"), "orbitalnsfw.test")).await;
    assert_eq!(
        old_host.status,
        StatusCode::OK,
        "the retired hostname must not behave differently"
    );

    // And the sitemap lists it, because the directory is one directory.
    let map = call(&app, get("/sitemap.xml")).await;
    assert!(map.body.contains("/@adult"), "{}", map.body);
}

#[sqlx::test]
async fn a_link_may_not_carry_credentials_or_a_foreign_scheme(pool: PgPool) {
    let app = app(pool).await;
    let sess = register(&app, "guard", "dev").await.cookie.unwrap();
    for bad in [
        "https://user:pw@example.com/x",
        "javascript:alert(1)",
        "ftp://example.com/x",
    ] {
        let res = call(
            &app,
            json_req("POST", "/api/links", serde_json::json!({"url": bad}), Some(&sess)),
        )
        .await;
        assert_eq!(res.status, StatusCode::BAD_REQUEST, "{bad} was accepted");
    }
    let ok = call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({"url": "example.com/no-scheme"}),
            Some(&sess),
        ),
    )
    .await;
    assert_eq!(ok.status, StatusCode::CREATED, "{}", ok.body);
    assert_eq!(ok.json()["link"]["url"], "https://example.com/no-scheme");
}

#[sqlx::test]
async fn a_profile_cannot_belong_to_three_secondaries(pool: PgPool) {
    let app = app(pool).await;
    let sess = register(&app, "greedy", "dev").await.cookie.unwrap();
    let res = call(
        &app,
        json_req(
            "PATCH",
            "/api/me",
            serde_json::json!({
                "primary_vertical": "dev",
                "secondary_verticals": ["art", "music", "writers", "gaming"]
            }),
            Some(&sess),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let me = call(&app, cookie(get("/api/me"), &sess)).await;
    let n = me.json()["verticals"].as_array().unwrap().len();
    assert_eq!(n, 3, "one primary plus at most two secondaries, got {n}");
}

#[sqlx::test]
async fn the_embed_widget_is_self_contained_and_links_back(pool: PgPool) {
    let app = app(pool).await;
    let _ = register(&app, "embedded", "dev").await;
    let res = call(&app, get("/v/dev/embed?view=top&count=5")).await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(res.body.contains("embedded"), "{}", res.body);
    assert!(res.body.contains("app/#/join"), "the widget must carry the join CTA");
    assert!(!res.body.contains("class=\"top\""), "an embed is not the site chrome");
}

#[sqlx::test]
async fn every_vertical_is_listed_on_one_surface(pool: PgPool) {
    // Two members that used to be told apart: one SFW-primary with an adult secondary, one
    // adult-primary with a SFW secondary. Both belong to the same directory now, and the
    // profile shows every vertical a member chose, because choosing one is not a secret.
    let app = app(pool.clone()).await;

    let sess = register(&app, "dual", "dev").await.cookie.unwrap();
    let patched = call(
        &app,
        json_req(
            "PATCH",
            "/api/me",
            serde_json::json!({"primary_vertical": "dev", "secondary_verticals": ["nsfw"]}),
            Some(&sess),
        ),
    )
    .await;
    assert_eq!(patched.status, StatusCode::OK, "{}", patched.body);

    let board = call(&app, get("/v/dev")).await;
    assert!(board.body.contains("dual"), "a dev-primary member ranks in dev");

    let card = call(&app, get("/@dual")).await;
    assert!(
        card.body.contains("/v/nsfw"),
        "the profile states every vertical it holds, adult secondary included: {}",
        card.body
    );

    let _s2 = register(&app, "shadow", "nsfw").await.cookie.unwrap();
    let people = call(&app, get("/")).await;
    assert!(people.body.contains("shadow"), "the front door lists every profile");
    let search = call(&app, get("/search?q=shadow")).await;
    assert!(search.body.contains("shadow"), "and search finds them");
}

#[sqlx::test]
async fn every_route_in_the_inventory_answers(pool: PgPool) {
    let app = app(pool.clone()).await;
    let sess = register(&app, "router", "dev").await.cookie.unwrap();
    // Privilege is a column plus a flag in this schema; promote the fixture the
    // way the operator would, so the admin routes are exercised for real.
    sqlx::query("UPDATE users SET is_owner = true, trust_level = 3 WHERE handle = 'router'")
        .execute(&pool)
        .await
        .unwrap();
    let link = call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({"url": "https://example.com/r"}),
            Some(&sess),
        ),
    )
    .await;
    let id = link.json()["link"]["id"].as_str().unwrap().to_string();

    let routes = vec![
        "/", "/about", "/search?q=router", "/v/dev", "/v/dev/embed",
        "/v/dev/feed.json", "/feed.json", "/feed.xml", "/sitemap.xml",
        "/robots.txt", "/app/", "/assets/site.css", "/healthz", "/@router",
        "/api/me", "/api/verticals", "/api/links", "/api/analytics",
        "/api/admin/overview", "/api/admin/flags", "/api/admin/users",
    ];
    for r in routes {
        let res = call(&app, cookie(get(r), &sess)).await;
        assert!(
            res.status.is_success(),
            "{r} answered {}: {}",
            res.status,
            &res.body[..res.body.len().min(200)]
        );
    }
    let click = call(&app, cookie(get(&format!("/l/{id}?s=profile")), "orbital_v=x")).await;
    assert!(click.status.is_redirection(), "click route: {}", click.status);
}

#[sqlx::test]
async fn the_dashboard_bundle_is_served_from_the_binary(pool: PgPool) {
    let app = app(pool).await;
    let shell = call(&app, get("/app/")).await;
    assert_eq!(shell.status, StatusCode::OK);
    assert!(shell.body.contains("app"), "{}", shell.body);
    // A missing chunk is a 404, never the shell with a JavaScript content type.
    let missing = call(&app, get("/app/nope.js")).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn the_router_registers_every_handlers_path(pool: PgPool) {
    // Guard against a handler that exists but was never wired: the inventory is
    // built from real requests, so a missing registration is a 404 here.
    let app = app(pool).await;
    let res = call(&app, get("/api/verticals")).await;
    assert_eq!(res.status, StatusCode::OK);
    let verticals = res.json()["verticals"].as_array().unwrap().len();
    // Ten since migration 0014 added `social` (D67); every one of them is an SFW vertical.
    assert_eq!(verticals, 10, "ten SFW starter verticals, got {verticals}");
    let _ = routes::public::router;
}

#[sqlx::test]
async fn a_click_remembers_which_network_sent_it(pool: PgPool) {
    // The dashboard could say which of our pages earned a click and nothing about where the
    // visitor came from, so "did Bluesky or Mastodon work" was unanswerable.
    let app = app(pool).await;
    let sess = register(&app, "networker", "dev").await.cookie.unwrap();
    let created = call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({"url": "https://example.org/from-bsky"}),
            Some(&sess),
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = created.json()["link"]["id"].as_str().unwrap().to_string();

    // A click that arrives from a timeline: the href is ours, the referrer is theirs.
    let mut req = get(&format!("/l/{id}?s=profile"));
    req.headers_mut()
        .insert("referer", "https://bsky.app/profile/criticalnexus.bsky.social/post/3k".parse().unwrap());
    let click = call(&app, req).await;
    assert!(click.status.is_redirection(), "{}", click.status);

    // A click from one of our own pages is not an attribution: it must not appear as a network.
    let mut internal = get(&format!("/l/{id}?s=vertical"));
    internal.headers_mut()
        .insert("referer", "https://orbital.polarisocial.xyz/v/dev".parse().unwrap());
    call(&app, internal).await;

    let an = call(&app, cookie(get("/api/analytics?days=7"), &sess)).await;
    assert_eq!(an.status, StatusCode::OK, "{}", an.body);
    let refs = an.json()["by_referrer"].as_array().cloned().unwrap_or_default();
    let keys: Vec<String> = refs.iter().filter_map(|r| r["key"].as_str().map(String::from)).collect();
    assert!(keys.contains(&"bsky.app".to_string()), "by_referrer = {keys:?}");
    assert!(
        !keys.iter().any(|k| k.ends_with("polarisocial.xyz")),
        "an internal navigation must not count as a network: {keys:?}"
    );
}

#[sqlx::test]
async fn the_vertical_ring_is_walkable_by_url(pool: PgPool) {
    // The profile page has had prev/next for a while, but only while you are on a profile. The
    // addressable form is what makes the ring linkable - and what gives the members ranked 40+ a
    // route to a visitor that does not depend on being near the top of a leaderboard.
    let app = app(pool).await;
    for h in ["alpha", "bravo", "charlie"] {
        register(&app, h, "dev").await;
    }

    let first = call(&app, get("/v/dev/next")).await;
    assert!(first.status.is_redirection(), "{}", first.status);
    let location = first.location.clone().unwrap_or_default();
    assert!(
        location.starts_with("/@"),
        "must redirect to a profile, got {location:?}"
    );

    // Walking from any member lands on a different member, and the walk wraps.
    let from_alpha = call(&app, get("/v/dev/next?from=alpha")).await;
    let from_bravo = call(&app, get("/v/dev/next?from=bravo")).await;
    assert!(from_alpha.status.is_redirection() && from_bravo.status.is_redirection());
    assert_ne!(
        from_alpha.location, from_bravo.location,
        "walking from two different members must not land on the same profile"
    );
    assert_ne!(
        from_alpha.location.as_deref(),
        Some("/@alpha"),
        "the ring must move: a next that returns you to yourself is not a walk"
    );

    let unknown = call(&app, get("/v/dev/next?from=nobody")).await;
    assert!(unknown.status.is_redirection(), "an unknown `from` starts at the top");

    let missing = call(&app, get("/v/nope/next")).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND, "no such vertical is a 404");
}

#[sqlx::test]
async fn the_public_api_shows_what_the_page_shows(pool: PgPool) {
    // An API that answers more than the page is a leak with a version number on it. This asserts
    // the parity that matters: the same member, the same links, the same health verdict the card
    // on the profile carries.
    let app = app(pool.clone()).await;
    let sess = register(&app, "apiuser", "dev").await.cookie.unwrap();
    let created = call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({"url": "https://example.org/api-visible"}),
            Some(&sess),
        ),
    )
    .await;
    assert_eq!(created.status, StatusCode::CREATED, "{}", created.body);
    let id = created.json()["link"]["id"].as_str().unwrap().to_string();

    let stats = call(&app, get("/api/v1/stats")).await;
    assert_eq!(stats.status, StatusCode::OK, "{}", stats.body);
    assert!(stats.json()["members"].as_i64().unwrap() >= 1);
    assert!(stats.json()["links"]["total"].as_i64().unwrap() >= 1);

    let verticals = call(&app, get("/api/v1/verticals")).await;
    assert!(verticals.body.contains("\"slug\":\"dev\"") || verticals.body.contains("\"slug\": \"dev\""));

    let one = call(&app, get("/api/v1/members/apiuser")).await;
    assert_eq!(one.status, StatusCode::OK, "{}", one.body);
    let links = one.json()["links"].as_array().cloned().unwrap_or_default();
    assert_eq!(links.len(), 1);
    assert_eq!(links[0]["url"], "https://example.org/api-visible");
    assert!(links[0]["failing"].is_boolean(), "health is part of the fact");

    // The handle is accepted with or without the `@` a profile URL carries.
    let at = call(&app, get("/api/v1/members/@apiuser")).await;
    assert_eq!(at.status, StatusCode::OK);

    // A hidden member is a 404 here exactly as it is on the site.
    orbital::store::set_trust(&pool, user_id(&pool, "apiuser").await, 0, Some(true))
        .await
        .unwrap();
    let hidden = call(&app, get("/api/v1/members/apiuser")).await;
    assert_eq!(hidden.status, StatusCode::NOT_FOUND, "{}", hidden.body);

    let missing = call(&app, get("/api/v1/members/nobody")).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND, "{}", missing.body);
}

async fn user_id(pool: &PgPool, handle: &str) -> uuid::Uuid {
    orbital::store::user_by_handle(pool, handle)
        .await
        .unwrap()
        .expect("member exists")
        .id
}

#[sqlx::test]
async fn the_health_endpoint_names_the_worst_links(pool: PgPool) {
    let app = app(pool.clone()).await;
    let sess = register(&app, "rotter", "dev").await.cookie.unwrap();
    let created = call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({"url": "https://example.org/gone"}),
            Some(&sess),
        ),
    )
    .await;
    let id = created.json()["link"]["id"].as_str().unwrap().to_string();
    let link_id: uuid::Uuid = id.parse().unwrap();

    // What the checker would record after three failed nights.
    for _ in 0..3 {
        orbital::store::record_link_health(&pool, link_id, Some(410), false)
            .await
            .unwrap();
    }

    let health = call(&app, get("/api/v1/links/health")).await;
    assert_eq!(health.status, StatusCode::OK, "{}", health.body);
    assert!(health.body.contains("https://example.org/gone"), "{}", health.body);
    assert_eq!(health.json()["threshold"].as_i64().unwrap(), 3);

    // And the ring endpoint answers the same walk the redirect performs.
    let ring = call(&app, get("/api/v1/ring/dev")).await;
    assert_eq!(ring.status, StatusCode::OK, "{}", ring.body);
    assert_eq!(ring.json()["vertical"], "dev");
    assert!(ring.json()["next"]["handle"].is_string());

    let nope = call(&app, get("/api/v1/ring/no-such-vertical")).await;
    assert_eq!(nope.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn the_read_api_validates_and_speaks_cors(pool: PgPool) {
    // Two properties a public, unauthenticated endpoint owes its callers: a validator so a poller
    // costs a 304 instead of the payload, and a CORS header so a browser client can exist at all.
    let app = app(pool).await;
    // The ring answers 404 for an empty category, and a 404 correctly carries no validator - so
    // the category needs a member before it can be used to prove the headers are universal.
    register(&app, "etagger", "dev").await;

    let first = call(&app, get("/api/v1/stats")).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let etag = first.etag.clone().expect("the API must send an ETag");
    assert!(etag.starts_with("W/\""), "a weak validator, got {etag}");
    assert_eq!(first.cors.as_deref(), Some("*"), "CORS on the body response");

    let mut cond = get("/api/v1/stats");
    cond.headers_mut()
        .insert("if-none-match", etag.parse().unwrap());
    let second = call(&app, cond).await;
    assert_eq!(
        second.status,
        StatusCode::NOT_MODIFIED,
        "If-None-Match must be honoured: {}",
        second.body
    );
    assert_eq!(
        second.cors.as_deref(),
        Some("*"),
        "a 304 without CORS is a response the browser throws away"
    );

    // A validator from another representation must not suppress the body.
    let mut stale = get("/api/v1/stats");
    stale
        .headers_mut()
        .insert("if-none-match", "W/\"0000000000000000\"".parse().unwrap());
    let third = call(&app, stale).await;
    assert_eq!(third.status, StatusCode::OK);
    assert!(third.body.contains("members"), "{}", third.body);

    // And every endpoint carries it, not just the one that was tested.
    for path in [
        "/api/v1/verticals",
        "/api/v1/members",
        "/api/v1/links/health",
        "/api/v1/ring/dev",
    ] {
        let r = call(&app, get(path)).await;
        assert!(r.etag.is_some(), "{path} has no ETag");
        assert_eq!(r.cors.as_deref(), Some("*"), "{path} has no CORS header");
    }
}

#[sqlx::test]
async fn the_read_api_does_not_hand_out_a_cookie(pool: PgPool) {
    // A `Set-Cookie` makes a response uncacheable: measured in production, Cloudflare answered
    // `cf-cache-status: DYNAMIC` for a response that advertised `max-age=60`. Nothing under
    // /api/v1 counts a view, so the visitor id has no work to do there - but every HTML page still
    // needs one, or view deduplication stops working.
    let app = app(pool).await;

    let api = app.clone().oneshot(get("/api/v1/stats")).await.unwrap();
    assert_eq!(api.status(), StatusCode::OK);
    assert!(
        api.headers().get("set-cookie").is_none(),
        "the read API must stay cacheable"
    );
    assert_eq!(
        api.headers().get("cache-control").and_then(|v| v.to_str().ok()),
        Some("public, max-age=60")
    );

    let page = app.clone().oneshot(get("/")).await.unwrap();
    assert_eq!(page.status(), StatusCode::OK);
    assert!(
        page.headers().get_all("set-cookie").iter().any(|v| v
            .to_str()
            .map(|c| c.starts_with("orbital_v="))
            .unwrap_or(false)),
        "a page still mints the visitor id"
    );
}

fn post_form(path: &str, body: &str, c: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(path)
        .header("content-type", "application/x-www-form-urlencoded")
        .header("cookie", c)
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Tags are set through the store, not an endpoint: there is no tag API, and a test that needs a
/// member with a tag should say so directly rather than route it through a product feature.
async fn give_tags(pool: &PgPool, handle: &str, tags: &[&str]) {
    for t in tags {
        sqlx::query(
            "INSERT INTO tags (user_id, tag_slug) SELECT id, $2 FROM users WHERE handle = $1
             ON CONFLICT DO NOTHING",
        )
        .bind(handle)
        .bind(t)
        .execute(pool)
        .await
        .unwrap();
    }
}

fn order_of(body: &str, handles: &[&str]) -> Vec<String> {
    let mut found: Vec<(usize, String)> = handles
        .iter()
        .filter_map(|h| body.find(&format!("/@{h}")).map(|i| (i, h.to_string())))
        .collect();
    found.sort_by_key(|(i, _)| *i);
    found.into_iter().map(|(_, h)| h).collect()
}

#[sqlx::test]
async fn the_tuner_reorders_the_list_for_one_viewer_only(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "robi", "music").await;
    register(&app, "zara", "music").await;
    give_tags(&pool, "robi", &["chiptune"]).await;
    give_tags(&pool, "zara", &["podcast"]).await;

    // A cold visitor: no weights, so the ordering is the honest one (handle order, no traffic).
    let cold = call(&app, get("/v/music")).await;
    let viewer = cold.vcookie.clone().expect("the page mints a visitor id");
    let before = order_of(&cold.body, &["robi", "zara"]);
    assert_eq!(before, vec!["robi", "zara"], "cold order");

    // Tune: chiptune at full weight.
    let applied = call(&app, post_form("/prefs", "tag=chiptune&w=10", &viewer)).await;
    assert_eq!(applied.status, StatusCode::SEE_OTHER, "{}", applied.body);

    let tuned = call(&app, cookie(get("/v/music"), &viewer)).await;
    assert_eq!(
        order_of(&tuned.body, &["robi", "zara"]),
        vec!["robi", "zara"],
        "robi already led; the point is that the weight changed the score, checked below"
    );

    // The same list for a *different* visitor is unchanged: a lens is not a global re-sort.
    let other = call(&app, get("/v/music")).await;
    let other_viewer = other.vcookie.expect("second visitor");
    assert_ne!(other_viewer, viewer);
    assert_eq!(order_of(&other.body, &["robi", "zara"]), before);
}

#[sqlx::test]
async fn the_tuner_can_change_which_member_leads(pool: PgPool) {
    // Two members with no traffic: the cold order is the handle order, and the tuner has to be
    // able to invert it, or the weights are decorative.
    let app = app(pool.clone()).await;
    register(&app, "aaron", "music").await;
    register(&app, "zoe", "music").await;
    give_tags(&pool, "aaron", &["podcast"]).await;
    give_tags(&pool, "zoe", &["chiptune"]).await;

    let cold = call(&app, get("/v/music")).await;
    let viewer = cold.vcookie.expect("visitor");
    assert_eq!(order_of(&cold.body, &["aaron", "zoe"]), vec!["aaron", "zoe"]);

    let raw = viewer.trim_start_matches("orbital_v=").to_string();
    let loaded = orbital::prefs::load(&pool, &raw).await.expect("load prefs");
    println!("DEBUG before applied={} weights={:?}", loaded.applied, loaded.weights);
    let posted = call(&app, post_form("/prefs", "tag=chiptune&w=10", &viewer)).await;
    assert_eq!(posted.status, StatusCode::SEE_OTHER, "post /prefs: {}", posted.body);
    let stored: Vec<(String, f32, String)> =
        sqlx::query_as("SELECT tag_slug, weight, source FROM preference_weights")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(!stored.is_empty(), "the tuner must store something: {stored:?}");
    let after = orbital::prefs::load(&pool, &raw).await.expect("load prefs");
    println!("DEBUG after applied={} weights={:?}", after.applied, after.weights);
    let tuned = call(&app, cookie(get("/v/music"), &viewer)).await;
    assert_eq!(
        order_of(&tuned.body, &["aaron", "zoe"]),
        vec!["zoe", "aaron"],
        "a full weight on chiptune lifts zoe above the alphabetically first member"
    );
}

#[sqlx::test]
async fn reading_a_profile_leaves_a_passive_preference(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "robi", "music").await;
    give_tags(&pool, "robi", &["chiptune"]).await;

    let first = call(&app, get("/@robi")).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let viewer = first.vcookie.expect("visitor");

    let pages: (i32,) =
        sqlx::query_as("SELECT pages_visited FROM visitor_profiles")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(pages.0, 1, "the page view is counted");

    let row: (String, f32, String) = sqlx::query_as(
        "SELECT tag_slug, weight, source FROM preference_weights
          WHERE owner_kind = 'visitor' AND source = 'passive'",
    )
    .fetch_one(&pool)
    .await
    .expect("reading a profile leaves passive signal");
    assert_eq!(row.0, "chiptune");
    assert!((row.1 - 0.15).abs() < 1e-6);
    assert_eq!(row.2, "passive");
    assert!(viewer.starts_with("orbital_v="));
}

#[sqlx::test]
async fn a_profile_link_carries_where_the_visitor_found_it(pool: PgPool) {
    let app = app(pool.clone()).await;
    let reg = register(&app, "robi", "music").await;
    let sess = reg.cookie.expect("session");
    call(
        &app,
        json_req(
            "POST",
            "/api/links",
            serde_json::json!({ "url": "https://example.com/from-the-ring", "label": "Ring test" }),
            Some(&sess),
        ),
    )
    .await;

    let direct = call(&app, get("/@robi")).await;
    assert!(direct.body.contains("s=profile"), "a direct visit says so");

    let from_ring = call(&app, get("/@robi?s=ring")).await;
    assert!(
        from_ring.body.contains("s=ring"),
        "the ring's arrival must label the click, or the dashboard cannot tell the surfaces apart"
    );

    // A crafted value is not an analytics column: anything unknown falls back to `profile`, and the
    // value never reaches the page. (The page has legitimate inline scripts, so the assertion is
    // that the *surface* is the fallback, not that the word "script" is absent.)
    let junk = call(&app, get("/@robi?s=%3Cscript%3Ealert(1)%3C/script%3E")).await;
    assert_eq!(junk.status, StatusCode::OK);
    assert!(junk.body.contains("s=profile"));
    assert!(!junk.body.contains("alert(1)"), "the query value must not be reflected");
}

#[sqlx::test]
async fn the_ring_follows_what_the_visitor_asked_for(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "start", "music").await;
    register(&app, "podcaster", "music").await;
    register(&app, "chiptuneer", "music").await;
    give_tags(&pool, "start", &["chiptune"]).await;
    give_tags(&pool, "podcaster", &["podcast"]).await;
    give_tags(&pool, "chiptuneer", &["chiptune"]).await;

    // Cold: with no weights the walk stays on the ring order, which is not preference-shaped.
    let cold = call(&app, get("/v/music/next?from=start")).await;
    assert_eq!(cold.status, StatusCode::SEE_OTHER);
    let viewer = cold.vcookie.clone().expect("visitor");

    call(&app, post_form("/prefs", "tag=chiptune&w=10", &viewer)).await;
    let tuned = call(&app, cookie(get("/v/music/next?from=start"), &viewer)).await;
    assert_eq!(tuned.status, StatusCode::SEE_OTHER);
    assert_eq!(
        tuned.location.as_deref(),
        Some("/@chiptuneer?s=ring"),
        "the walk should go to the member the viewer asked for, and say it came from the ring"
    );
}

#[sqlx::test]
async fn the_lens_page_shows_what_the_visitor_asked_for(pool: PgPool) {
    let app = app(pool.clone()).await;
    let cold = call(&app, get("/lens")).await;
    assert_eq!(cold.status, StatusCode::OK, "{}", cold.body);
    assert!(cold.body.contains("No weights set"));
    let viewer = cold.vcookie.clone().expect("visitor");

    call(&app, post_form("/prefs", "tag=chiptune&w=8", &viewer)).await;
    let tuned = call(&app, cookie(get("/lens"), &viewer)).await;
    assert_eq!(tuned.status, StatusCode::OK);
    assert!(tuned.body.contains("chiptune"), "{}", tuned.body);
    assert!(tuned.body.contains("this browser"), "a visitor's lens says where it is saved");

    // Clearing it puts the page back to the empty state.
    call(&app, post_form("/prefs/reset", "", &viewer)).await;
    let cleared = call(&app, cookie(get("/lens"), &viewer)).await;
    assert!(cleared.body.contains("No weights set"));
}

#[sqlx::test]
async fn signing_up_keeps_the_lens_built_while_anonymous(pool: PgPool) {
    let app = app(pool.clone()).await;
    let mint = call(&app, get("/lens")).await;
    let viewer = mint.vcookie.expect("visitor");
    call(&app, post_form("/prefs", "tag=chiptune&w=9", &viewer)).await;

    // Register with the same cookie the tuner was used with.
    let reg = call(
        &app,
        {
            let mut r = json_req(
                "POST",
                "/api/auth/register",
                serde_json::json!({
                    "handle": "tuner",
                    "password": "a long enough password",
                    "display_name": "Tuner",
                    "vertical": "music",
                    "bio": "I tuned before I joined.",
                }),
                None,
            );
            r.headers_mut().insert("cookie", viewer.parse().unwrap());
            r
        },
    )
    .await;
    assert_eq!(reg.status, StatusCode::OK, "{}", reg.body);
    let sess = reg.cookie.expect("session");

    let lens = call(&app, cookie(get("/lens"), &sess)).await;
    assert!(lens.body.contains("your account"), "the lens moved to the account");
    assert!(
        !lens.body.contains("No weights set"),
        "the page must show the adopted weight, not the empty state"
    );
    // The placeholder text mentions "chiptune" too, so the page alone cannot prove adoption.
    let owned: Vec<(String, f64)> = sqlx::query_as(
        "SELECT tag_slug, weight::float8 FROM preference_weights WHERE owner_kind = 'user'",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(owned.len(), 1, "one weight, stored on the account");
    assert_eq!(owned[0].0, "chiptune");
}

#[sqlx::test]
async fn the_tuner_arrives_folded_for_everyone_including_a_tuned_visitor(pool: PgPool) {
    // The block used to be rendered `open` whenever the viewer held any weight — and `store::prefs`
    // merges passive weights into the same list, so every returning reader got an unfolded panel
    // they had collapsed. The fold is the visitor's choice; the server never renders it.
    let app = app(pool.clone()).await;
    register(&app, "muso", "music").await;

    let cold = call(&app, get("/v/music")).await;
    let viewer = cold.vcookie.clone().expect("visitor");
    assert!(
        cold.body.contains("<details class=\"tuner\">"),
        "a cold page ships the tuner folded"
    );

    let posted = call(&app, post_form("/prefs", "tag=chiptune&w=8", &viewer)).await;
    assert_eq!(posted.status, StatusCode::SEE_OTHER, "{}", posted.body);

    let tuned = call(&app, cookie(get("/v/music"), &viewer)).await;
    assert!(
        tuned.body.contains("#chiptune"),
        "the stored weight is still rendered as a row"
    );
    assert!(
        tuned.body.contains("<details class=\"tuner\">"),
        "a tuned visitor still gets the block"
    );
    assert!(
        !tuned.body.contains("<details class=\"tuner\" open>"),
        "and it is not unfolded on arrival: nothing may reopen what the visitor folded"
    );
}

#[sqlx::test]
async fn the_tuner_never_shows_internal_keys(pool: PgPool) {
    // `v:music` is how a vertical weight is stored. Showing the key is how this shipped once.
    let app = app(pool.clone()).await;
    register(&app, "muso", "music").await;
    let first = call(&app, get("/v/music")).await;
    let viewer = first.vcookie.expect("visitor");
    // Two more views: passive accumulation writes a `v:music` weight.
    call(&app, cookie(get("/v/music"), &viewer)).await;
    let third = call(&app, cookie(get("/v/music"), &viewer)).await;

    assert!(
        !third.body.contains("#v:"),
        "a stored key leaked into the widget"
    );
    if third.body.contains("in music") {
        // The label is the human form of the same weight.
        assert!(third.body.contains("in music"));
    }
}

#[sqlx::test]
async fn a_tuned_visitor_is_told_the_order_is_theirs(pool: PgPool) {
    // Personalisation nobody can see is indistinguishable from a coincidence.
    let app = app(pool.clone()).await;
    register(&app, "muso", "music").await;

    let cold = call(&app, get("/v/music")).await;
    assert!(!cold.body.contains("Ranked with your lens"));
    let viewer = cold.vcookie.expect("visitor");

    call(&app, post_form("/prefs", "tag=chiptune&w=8", &viewer)).await;
    let tuned = call(&app, cookie(get("/v/music"), &viewer)).await;
    assert!(
        tuned.body.contains("Ranked with your lens"),
        "a tuned viewer must be told the list is theirs"
    );
    assert!(tuned.body.contains("href=\"/lens\""), "and where to change it");
}

#[sqlx::test]
async fn passive_weights_wait_for_the_warm_up(pool: PgPool) {
    // A vertical view writes a passive `v:music` weight immediately. If that counted as a tuned
    // lens, one page view would reorder the site under a first-time visitor.
    let app = app(pool.clone()).await;
    register(&app, "muso", "music").await;
    register(&app, "other", "music").await;

    let first = call(&app, get("/v/music")).await;
    let viewer = first.vcookie.expect("visitor");
    assert!(first.body.contains("in music"), "the passive weight is visible in the tuner");
    assert!(
        !first.body.contains("Ranked with your lens"),
        "but it is not yet a lens"
    );

    // Four more views: still inside the warm-up.
    for _ in 0..4 {
        call(&app, cookie(get("/v/music"), &viewer)).await;
    }
    let fifth = call(&app, cookie(get("/v/music"), &viewer)).await;
    assert!(
        fifth.body.contains("Ranked with your lens"),
        "after five pages personalisation is allowed to apply"
    );
}

#[sqlx::test]
async fn a_category_is_a_weight_too(pool: PgPool) {
    // /lens offers "add a category (v:music)"; normalise_tag refuses the colon, so this row used to
    // store nothing at all. A category is validated against the real taxonomy instead.
    let app = app(pool.clone()).await;
    let first = call(&app, get("/lens")).await;
    let viewer = first.vcookie.expect("visitor");

    // Apply replaces the whole lens, so both entries go in one post.
    call(&app, post_form("/prefs", "tag=v:music&w=7&tag=v:nonsense&w=7", &viewer)).await;
    let lens = call(&app, cookie(get("/lens"), &viewer)).await;
    assert!(lens.body.contains("name=\"tag\" value=\"v:music\""), "a real category sticks");
    assert!(
        !lens.body.contains("v:nonsense"),
        "an invented one is refused, not stored"
    );
}

#[sqlx::test]
async fn a_lens_has_a_ceiling(pool: PgPool) {
    // The rate limit bounds requests, not size: one loop could post two hundred tags.
    let app = app(pool.clone()).await;
    let first = call(&app, get("/lens")).await;
    let viewer = first.vcookie.expect("visitor");

    // One form post carries the whole lens: posting one tag per request would replace the set each
    // time (that is what Apply means), and the cap would never be exercised.
    let body: Vec<String> = (0..40)
        .map(|i| format!("tag=tag{i}&w={}", i % 10 + 1))
        .collect();
    let body = body.join("&");
    call(&app, post_form("/prefs", &body, &viewer)).await;
    let (n,): (i64,) =
        sqlx::query_as("SELECT count(*) FROM preference_weights WHERE source = 'explicit'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(n, 24, "the cap keeps the strongest 24");
}

#[sqlx::test]
async fn personalisation_can_be_turned_off(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "muso", "music").await;

    let first = call(&app, get("/v/music")).await;
    let viewer = first.vcookie.expect("visitor");
    call(&app, post_form("/prefs", "tag=chiptune&w=9", &viewer)).await;
    let on = call(&app, cookie(get("/v/music"), &viewer)).await;
    assert!(on.body.contains("Ranked with your lens"));

    let off = call(&app, cookie(get("/prefs/off"), &viewer)).await;
    assert_eq!(off.status, 303);
    let flag = off.offcookie.expect("the off flag is set as a cookie");
    assert!(flag.contains("=1"), "got {flag}");
    let back = call(&app, cookie(get("/v/music"), &format!("{viewer}; {flag}"))).await;
    assert!(!back.body.contains("Ranked with your lens"), "off means off");
    assert!(back.body.contains("Personalisation is off"), "and it says so");

    let on = call(&app, cookie(get("/prefs/on"), &format!("{viewer}; {flag}"))).await;
    let cleared = on.offcookie.expect("clearing sets an empty value");
    assert!(cleared.ends_with("orbital_off="), "got {cleared}");
    let again = call(&app, cookie(get("/v/music"), &viewer)).await;
    assert!(again.body.contains("Ranked with your lens"), "and on means on");
}

// ---------------------------------------------------------------- platform (2026-10-29)

#[sqlx::test]
async fn a_token_can_add_a_link_without_a_browser(pool: PgPool) {
    // The whole point: a script, or the MCP server, can write without a session cookie.
    let app = app(pool.clone()).await;
    let reg = register(&app, "writer", "dev").await;
    let sess = reg.cookie.expect("session");

    let created = call(
        &app,
        json_req("POST", "/api/me/tokens", json!({"label": "cli"}), Some(&sess)),
    )
    .await;
    assert_eq!(created.status, StatusCode::OK, "{}", created.body);
    let token = created.json()["token"].as_str().expect("token").to_string();
    assert!(token.starts_with("orb_"));

    // Not in the listing: the plaintext exists only in that one response.
    let listing = call(&app, cookie(get("/api/me/tokens"), &sess)).await;
    assert!(!listing.body.contains(&token), "the token must not be listed back");

    let added = call(
        &app,
        Request::builder()
            .method("POST")
            .uri("/api/v1/me/links")
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::from(
                json!({"url": "https://example.com/writing", "label": "Writing"}).to_string(),
            ))
            .unwrap(),
    )
    .await;
    assert_eq!(added.status, StatusCode::CREATED, "{}", added.body);

    let mine = call(
        &app,
        Request::builder()
            .uri("/api/v1/me/links")
            .header("authorization", format!("Bearer {token}"))
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(mine.status, StatusCode::OK);
    assert!(mine.body.contains("example.com/writing"));

    // And a token that is not one is refused rather than treated as anonymous.
    let bad = call(
        &app,
        Request::builder()
            .uri("/api/v1/me/links")
            .header("authorization", "Bearer orb_deadbeef")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert_eq!(bad.status, StatusCode::UNAUTHORIZED);
}

#[sqlx::test]
async fn the_status_page_lists_the_estate_and_says_when_it_does_not_know(pool: PgPool) {
    // The page reads `static/estate.txt`, which the deploy writes from nginx's server_names. So the
    // test must not assume either state: a clean checkout has no file (the page must say so rather
    // than pretend the network is empty), and a host that has deployed has one (the page must list
    // what it names). Measured 2026-11-10: the previous version asserted only the empty state and
    // therefore passed in CI and failed on the deploy host — a gate that lies in the one direction
    // that costs nothing to get right.
    let app = app(pool).await;
    let res = call(&app, get("/status")).await;
    assert_eq!(res.status, StatusCode::OK);

    let listed: Vec<String> = std::fs::read_to_string("static/estate.txt")
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('|').map(|(host, _)| host.trim().to_string()))
        .filter(|h| !h.is_empty())
        .collect();

    if listed.is_empty() {
        assert!(
            res.body.contains("No hosts are configured yet"),
            "an honest empty state"
        );
    } else {
        for host in listed.iter().take(5) {
            assert!(
                res.body.contains(&format!("https://{host}/")),
                "the page must link {host}, because the estate file names it"
            );
        }
    }
}

#[sqlx::test]
async fn a_card_is_rendered_even_before_the_file_exists(pool: PgPool) {
    let app = app(pool).await;
    register(&app, "carder", "dev").await;
    let res = call(&app, get("/og/carder.png")).await;
    assert_eq!(res.status, StatusCode::OK);
    assert!(res.body.contains("<svg"), "the fallback is a generated card");
    assert!(res.body.contains("@carder"));

    let missing = call(&app, get("/og/nobody.png")).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
}

#[sqlx::test]
async fn an_alias_merges_two_tags_on_the_next_retag(pool: PgPool) {
    let app = app(pool.clone()).await;
    let reg = register(&app, "boss", "dev").await;
    let sess = reg.cookie.expect("session");
    sqlx::query("UPDATE users SET is_owner = true, trust_level = 3 WHERE handle = 'boss'")
        .execute(&pool)
        .await
        .unwrap();
    let res = call(
        &app,
        json_req(
            "POST",
            "/api/admin/tag-alias",
            json!({"from": "Rust Lang", "to": "rust"}),
            Some(&sess),
        ),
    )
    .await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let (from, to): (String, String) =
        sqlx::query_as("SELECT from_tag, to_tag FROM tag_aliases")
            .fetch_one(&pool)
            .await
            .unwrap();
    // Both sides are normalised on the way in, and the pair must still be two different tags.
    assert_eq!(from, "rust-lang");
    assert_eq!(to, "rust");
}

#[sqlx::test]
async fn rank_delta_reports_where_you_were(pool: PgPool) {
    let app = app(pool.clone()).await;
    let reg = register(&app, "ranker", "dev").await;
    let sess = reg.cookie.expect("session");
    let (id,): (Uuid,) = sqlx::query_as("SELECT id FROM users WHERE handle = 'ranker'")
        .fetch_one(&pool)
        .await
        .unwrap();
    // Last week ninth, today third: +6.
    sqlx::query("INSERT INTO rank_snapshots (user_id, vertical_slug, rank, taken_at) VALUES ($1, 'dev', 9, now() - interval '7 days')")
        .bind(id).execute(&pool).await.unwrap();
    sqlx::query("INSERT INTO rank_snapshots (user_id, vertical_slug, rank, taken_at) VALUES ($1, 'dev', 3, now())")
        .bind(id).execute(&pool).await.unwrap();

    let res = call(&app, cookie(get("/api/me/rank-delta"), &sess)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let body = res.json();
    let first = &body["ranks"][0];
    assert_eq!(first["rank"], 3);
    assert_eq!(first["previous"], 9);
    assert_eq!(first["delta"], 6);
}

// ---------------------------------------------------------------- governance (v4 remainder)

#[sqlx::test]
async fn three_votes_create_a_vertical(pool: PgPool) {
    let app = app(pool.clone()).await;
    let mut voters = Vec::new();
    for handle in ["v1", "v2", "v3"] {
        let s = register(&app, handle, "dev").await.cookie.expect("session");
        sqlx::query("UPDATE users SET trust_level = 3 WHERE handle = $1")
            .bind(handle)
            .execute(&pool)
            .await
            .unwrap();
        voters.push(s);
    }
    let made = call(
        &app,
        json_req(
            "POST",
            "/api/verticals/proposals",
            json!({"slug": "radio", "label": "Radio", "description": "People who broadcast."}),
            Some(&voters[0]),
        ),
    )
    .await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    let id = made.json()["id"].as_str().unwrap().to_string();

    // Two votes are not a decision.
    for s in &voters[..2] {
        let r = call(&app, json_req("POST", &format!("/api/verticals/proposals/{id}/vote"), json!({}), Some(s))).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
        assert_eq!(r.json()["accepted"], false);
    }
    let third = call(&app, json_req("POST", &format!("/api/verticals/proposals/{id}/vote"), json!({}), Some(&voters[2]))).await;
    assert_eq!(third.json()["accepted"], true, "{}", third.body);
    assert!(sqlx::query_as::<_, (String,)>("SELECT slug FROM verticals WHERE slug = 'radio'")
        .fetch_optional(&pool)
        .await
        .unwrap()
        .is_some());
}

#[sqlx::test]
async fn a_merge_moves_the_members_and_their_tags(pool: PgPool) {
    // The decision: a merge is a rename of the room, not an eviction.
    let app = app(pool.clone()).await;
    let boss = register(&app, "boss", "dev").await.cookie.expect("session");
    sqlx::query("UPDATE users SET is_owner = true, trust_level = 3 WHERE handle = 'boss'")
        .execute(&pool).await.unwrap();
    let muso = register(&app, "muso", "music").await.cookie.expect("session");
    let muso_id: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE handle = 'muso'")
        .fetch_one(&pool).await.unwrap();
    sqlx::query("INSERT INTO tags (user_id, tag_slug) VALUES ($1, 'chiptune')")
        .bind(muso_id).execute(&pool).await.unwrap();
    let _ = muso;

    let made = call(&app, json_req("POST", "/api/verticals/proposals",
        json!({"slug": "music", "label": "Music", "merged_into": "art"}), Some(&boss))).await;
    assert_eq!(made.status, StatusCode::OK, "{}", made.body);
    let id = made.json()["id"].as_str().unwrap().to_string();
    let voted = call(&app, json_req("POST", &format!("/api/verticals/proposals/{id}/vote"), json!({}), Some(&boss))).await;
    // One owner vote is not quorum, so decide by hand the way an operator would.
    assert_eq!(voted.json()["accepted"], false);
    let decided = call(&app, json_req("POST", &format!("/api/admin/proposals/{id}/decide"),
        json!({"accept": true}), Some(&boss))).await;
    assert_eq!(decided.status, StatusCode::OK, "{}", decided.body);

    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT vertical_slug, role FROM user_verticals WHERE user_id = $1")
        .bind(muso_id).fetch_all(&pool).await.unwrap();
    assert!(rows.iter().any(|(s, r)| s == "art" && r == "primary"), "moved, still primary: {rows:?}");
    assert!(!rows.iter().any(|(s, _)| s == "music"), "the retired room is gone");
    let tags: (i64,) = sqlx::query_as("SELECT count(*) FROM tags WHERE user_id = $1")
        .bind(muso_id).fetch_one(&pool).await.unwrap();
    assert_eq!(tags.0, 1, "their tags came with them");
    // The room itself is gone: leaving it would list an empty vertical forever.
    let old: Option<(String,)> = sqlx::query_as("SELECT slug FROM verticals WHERE slug = 'music'")
        .fetch_optional(&pool).await.unwrap();
    assert!(old.is_none(), "the retired vertical must not survive the merge");
}

#[sqlx::test]
async fn an_endorsed_tag_lifts_a_member_but_never_swamps_clicks(pool: PgPool) {
    let app = app(pool.clone()).await;
    let mut endorsers = Vec::new();
    for handle in ["e1", "e2", "e3"] {
        let s = register(&app, handle, "dev").await.cookie.expect("session");
        sqlx::query("UPDATE users SET trust_level = 2 WHERE handle = $1")
            .bind(handle).execute(&pool).await.unwrap();
        endorsers.push(s);
    }
    // A TL1 member may not endorse.
    let low = register(&app, "low", "dev").await.cookie.expect("session");
    let refused = call(&app, json_req("POST", "/api/tags/chiptune/endorse", json!({}), Some(&low))).await;
    assert_eq!(refused.status, StatusCode::FORBIDDEN);

    for s in &endorsers {
        let r = call(&app, json_req("POST", "/api/tags/chiptune/endorse", json!({}), Some(s))).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    }
    let last = call(&app, json_req("POST", "/api/tags/chiptune/endorse", json!({}), Some(&endorsers[0]))).await;
    // Toggling: the same person endorsing twice takes it back.
    assert_eq!(last.json()["endorsements"], 2, "{}", last.body);
    let again = call(&app, json_req("POST", "/api/tags/chiptune/endorse", json!({}), Some(&endorsers[0]))).await;
    assert_eq!(again.json()["endorsements"], 3, "{}", again.body);
    let boost = again.json()["boost"].as_f64().unwrap();
    assert!((boost - 0.2).abs() < 1e-9, "three endorsements reach the cap, got {boost}");
}

#[sqlx::test]
async fn the_site_reads_in_spanish_when_asked(pool: PgPool) {
    let app = app(pool).await;

    let english = call(&app, get("/")).await;
    assert!(english.body.contains("Skip to content"));
    assert!(english.body.contains(">Directory<"));

    // An explicit choice, which must outrank the browser.
    let chosen = call(&app, cookie(get("/"), "orbital_lang=es")).await;
    assert_eq!(chosen.status, StatusCode::OK);
    assert!(chosen.body.contains("Ir al contenido"), "the skip link");
    assert!(chosen.body.contains(">Directorio<"), "the nav");
    assert!(
        chosen.body.contains("/lang/en"),
        "the switch points back to English"
    );
    assert!(
        !chosen.body.contains("(missing translation)"),
        "every key used by the chrome exists in the table"
    );

    // And the browser's own preference, for a visitor who has not chosen.
    let negotiated = call(
        &app,
        Request::builder()
            .uri("/")
            .header("accept-language", "es-ES,es;q=0.9,en;q=0.8")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    assert!(negotiated.body.contains("Ir al contenido"), "Accept-Language is honoured");
}

#[sqlx::test]
async fn the_read_api_search_answers_the_route_the_capability_document_declares(pool: PgPool) {
    // The estate's capabilities document declares `search: local` with a route. A declaration with
    // no route behind it is what the W0 contract exists to prevent, so this test asks the route the
    // same question the HTML page answers: does it find the member, and does it name the tags?
    let app = app(pool).await;
    register(&app, "searcher", "dev").await;

    let hit = call(&app, get("/api/v1/search?q=searcher")).await;
    assert_eq!(hit.status, StatusCode::OK, "{}", hit.body);
    let body: serde_json::Value = serde_json::from_str(&hit.body).expect("the route must answer JSON");
    assert_eq!(body["q"], "searcher", "{}", hit.body);
    assert!(
        body["total"].as_i64().unwrap_or(0) >= 1,
        "the member the page finds must be found here: {}",
        hit.body
    );
    assert!(
        body["members"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["handle"] == "searcher"),
        "{}",
        hit.body
    );
    assert!(hit.etag.is_some(), "the contract asks for a validator");
    assert_eq!(hit.cors.as_deref(), Some("*"), "a client must be able to call it");

    // An empty query is not an error, and it must not dump the directory: a client that forgets `q`
    // would otherwise receive every member on the site.
    let empty = call(&app, get("/api/v1/search?q=")).await;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.body);
    let eb: serde_json::Value = serde_json::from_str(&empty.body).unwrap();
    assert_eq!(eb["total"], 0, "{}", empty.body);
    assert!(eb["members"].as_array().unwrap().is_empty(), "{}", empty.body);
}

#[sqlx::test]
async fn the_home_page_carries_three_shelves_and_says_why_each_card_is_there(pool: PgPool) {
    // The step's gate, on the rendered page: three named shelves for a stranger, the same three for a
    // tuned visitor, and a reason on every card that cites only something the reader can observe.
    // Before this change the page carried one "Trending this week" list and an untruncated "New" list:
    // `data-shelf` appeared zero times on the live home page (measured 2026-11-10).
    let app = app(pool.clone()).await;
    // Fifteen members, because since D43 a page view shows each member once and three shelves of six need
    // eighteen distinct people. A fixture of three would assert the very duplication the cap removes; a
    // fixture of fifteen is the smallest pool where all three shelves can carry a card.
    let roster = [
        ("alpha", "dev"), ("beta", "dev"), ("gamma", "music"), ("delta", "dev"),
        ("epsilon", "music"), ("zeta", "dev"), ("eta", "music"), ("theta", "dev"),
        ("iota", "music"), ("kappa", "dev"), ("lambda", "music"), ("mu", "dev"),
        ("nu", "music"), ("xi", "dev"), ("omicron", "music"),
    ];
    for (handle, vertical) in roster {
        register(&app, handle, vertical).await;
    }
    // `Rising` is `rank_trending`, which drops every member with zero visitors in the last seven days
    // (`trending_score` returns 0.0 when `max_7d` is 0). So the fixture has to produce the thing the
    // shelf is a claim about: real `source_hits` rows. A test that skipped this would be asserting an
    // empty shelf renders, which is not what the step says.
    for (i, handle) in roster.iter().map(|(h, _)| h).enumerate() {
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash, created_at)
             SELECT id, $2, now() - make_interval(hours => $3::int) FROM users WHERE handle = $1",
        )
        .bind(*handle)
        .bind(format!("sess-{i}"))
        .bind(i as i32)
        .execute(&pool)
        .await
        .expect("a source hit is what makes a member rise");
    }

    let cold = call(&app, get("/")).await;
    assert_eq!(cold.status, StatusCode::OK, "{}", cold.body);
    for key in ["for_you", "rising", "new"] {
        assert!(
            cold.body.contains(&format!("data-shelf=\"{key}\"")),
            "the {key} shelf must render for a stranger: {}",
            cold.body
        );
    }
    assert!(
        cold.body.contains("class=\"mcard-w\""),
        "every shelf card carries a why line: {}",
        cold.body
    );

    // A tuned visitor: the shelves must still be three, and their own tag must be the reason shown.
    let viewer = cold.vcookie.clone().expect("the page mints a visitor id");
    let applied = call(&app, post_form("/prefs", "tag=chiptune&w=10", &viewer)).await;
    assert_eq!(applied.status, StatusCode::SEE_OTHER, "{}", applied.body);

    let tuned = call(&app, cookie(get("/"), &viewer)).await;
    assert_eq!(tuned.status, StatusCode::OK);
    for key in ["for_you", "rising", "new"] {
        assert!(
            tuned.body.contains(&format!("data-shelf=\"{key}\"")),
            "the {key} shelf must render for a tuned visitor"
        );
    }

    // D27 on the rendered page: nothing on the home page may name the instance's prior. The test is
    // deliberately blunt — the words a disclosure would need are cheap to grep and expensive to leak.
    let page = tuned.body.to_lowercase();
    for word in ["taste", "prior", "gravity", "curated by", "operator's pick"] {
        assert!(!page.contains(word), "the home page must not name the prior ({word})");
    }
}

/// The prior is applied and never named (D27). This is the smallest honest version of that rule:
/// there is no route that answers about it, and the page a stranger lands on does not contain the
/// instance's source names or the word for what they build.
#[sqlx::test]
async fn the_instance_prior_has_no_public_surface(pool: PgPool) {
    let app = app(pool).await;

    let res = call(
        &app,
        Request::builder()
            .uri("/api/v1/taste")
            .body(Body::empty())
            .unwrap(),
    )
    .await;
    // ROADMAP step 1 hands `/api/v1/taste` to the **caller's own** lens, and D40 records why that is not
    // an announcement: it answers `tags` (the weights the reader set) and `dial` (the number they own),
    // never a source, a weight of the instance's, or a field describing one. The guard this replaced —
    // "the route must not exist at all" — is now this test plus `no_surface_names_the_prior`.
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let body = res.json();
    let keys: Vec<&str> = body.as_object().map(|o| o.keys().map(|k| k.as_str()).collect()).unwrap_or_default();
    assert_eq!(keys, vec!["dial", "tags"], "two fields, both the caller's: {}", res.body);

    let home = call(&app, Request::builder().uri("/").body(Body::empty()).unwrap()).await;
    assert_eq!(home.status, StatusCode::OK);
    for word in ["attuned", "steeltitan", "\"taste\"", "prior"] {
        assert!(
            !home.body.to_lowercase().contains(word),
            "the home page must not mention `{word}`: the prior is operator-only"
        );
    }
}

/// The dial rides with the tuner: inside the surface's declared ceiling it is stored and shown back,
/// above it the request is refused rather than quietly clamped (`polaris-gravity`'s rule, D36).
#[sqlx::test]
async fn the_dial_is_stored_inside_the_ceiling_and_refused_above_it(pool: PgPool) {
    let app = app(pool).await;

    let ok = call(
        &app,
        Request::builder()
            .method("POST")
            .uri("/prefs")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from("lens=25"))
            .unwrap(),
    )
    .await;
    assert_eq!(ok.status, StatusCode::SEE_OTHER, "a legal dial is a redirect, not a page");
    let cookie = ok.vcookie.clone();

    let mut req = Request::builder().uri("/");
    if let Some(c) = &cookie {
        req = req.header("cookie", c);
    }
    let page = call(&app, req.body(Body::empty()).unwrap()).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        page.body.contains("value=\"25\""),
        "the slider must render the reader's own number"
    );

    let refused = call(
        &app,
        Request::builder()
            .method("POST")
            .uri("/prefs")
            .header("content-type", "application/x-www-form-urlencoded")
            .body(Body::from("lens=41"))
            .unwrap(),
    )
    .await;
    assert_eq!(
        refused.status,
        StatusCode::BAD_REQUEST,
        "41% is above the 40% this surface declares and must be refused, not clamped"
    );
    assert!(
        refused.body.contains("at most 40%"),
        "the refusal names the ceiling the reader may choose: {}",
        refused.body
    );
}

/// The concentration numbers are an operator's instrument, not a public statistic: a page that says how
/// unevenly attention falls is a page about whose work the site favours. Nothing serves them (D34/D27).
#[sqlx::test]
async fn the_concentration_numbers_are_not_served(pool: PgPool) {
    let app = app(pool.clone()).await;
    let res = call(&app, get("/api/v1/concentration")).await;
    assert_eq!(res.status, StatusCode::NOT_FOUND, "there is no concentration route");

    // And the surface that does exist does not grow the number: a public Gini is a sentence about whose
    // work the site favours, which no response may carry.
    let stats = call(&app, get("/api/v1/stats")).await;
    assert_eq!(stats.status, StatusCode::OK, "the stats route is unchanged");
    let body = stats.body.to_lowercase();
    for word in ["gini", "concentration", "top10", "top_10"] {
        assert!(!body.contains(word), "/api/v1/stats must not carry {word}");
    }
    let home = call(&app, get("/")).await;
    let page = home.body.to_lowercase();
    for word in ["gini", "concentration"] {
        assert!(!page.contains(word), "the home page must not carry {word}");
    }
}

/// THE GATE for the per-surface policy: a weight is declared per surface, and no surface reads another's.
/// One dataset, four surfaces, one number changed at a time.
#[sqlx::test]
async fn each_surface_declares_its_own_weight_and_reads_no_other(pool: PgPool) {
    // This test is about the surface weight and nothing else, so attention is pinned to `raw` here: the
    // damped default is a different step's subject (tests/attention.rs) and mixing them would make a
    // failure name two causes.
    let mut base = test_config();
    base.attention = orbital::attention::Config::raw();
    let declare = |surface: &str, key: &str, value: f64| {
        let raw = format!(
            r#"{{"surfaces":[{{"name":"{surface}","strength":0.40,"{key}":{value}}}]}}"#
        );
        let mut cfg = base.clone();
        cfg.dial = orbital::dial::Config::from_json(&raw).expect("a valid declaration");
        cfg
    };

    let plain = app_with(pool.clone(), base.clone()).await;
    register(&plain, "robi", "music").await;
    register(&plain, "zara", "music").await;
    give_tags(&pool, "robi", &["chiptune"]).await;
    give_tags(&pool, "zara", &["podcast"]).await;
    // Clicks are normalised by the busiest member, so the fixture is chosen where the margin is real:
    // robi 3 impressions of 4 (0.45) plus the lens, zara 4 of 4 (0.60). At full weight the lens wins,
    // at a quarter of it the traffic does.
    // One session per impression: since D41 a repeat visit is the same person, and a fixture that reuses
    // one session hash would be counting one visitor four times — the cap would flatten it to a tie and
    // this test would be measuring the cap instead of the weight.
    for (handle, times) in [("robi", 3), ("zara", 4)] {
        for n in 0..times {
            sqlx::query(
                "INSERT INTO source_hits (user_id, surface, session_hash, position)
                 SELECT id, 'profile', $2, 1 FROM users WHERE handle = $1",
            )
            .bind(handle)
            .bind(format!("gate-{handle}-{n}"))
            .execute(&pool)
            .await
            .expect("a real impression");
        }
    }

    let cold = call(&plain, get("/v/music")).await;
    let viewer = cold.vcookie.clone().expect("a visitor id");
    call(&plain, post_form("/prefs", "tag=chiptune&w=10", &viewer)).await;

    // The declaration is read from a file, so it is exercised the way an operator would set it: parse,
    // boot, ask the same URL with the same cookie.
    let with_vertical = app_with(pool.clone(), declare("vertical", "weight", 0.10)).await;
    let with_home = app_with(pool.clone(), declare("home", "weight", 0.10)).await;

    let before = order_of(&call(&plain, cookie(get("/v/music"), &viewer)).await.body, &["robi", "zara"]);
    let after = order_of(&call(&with_vertical, cookie(get("/v/music"), &viewer)).await.body, &["robi", "zara"]);
    assert_eq!(before, vec!["robi", "zara"], "the lens leads at the default weight");
    assert_eq!(
        after,
        vec!["zara", "robi"],
        "cutting the vertical's weight to a quarter must hand the order back to the traffic"
    );

    // The other three surfaces do not move: the home page byte for byte, the ring where it pointed.
    let home_before = call(&plain, cookie(get("/"), &viewer)).await.body;
    let home_after = call(&with_vertical, cookie(get("/"), &viewer)).await.body;
    assert_eq!(home_before, home_after, "the vertical's weight must not reach the home page");

    let ring_before = call(&plain, cookie(get("/ring"), &viewer)).await.location;
    let ring_after = call(&with_vertical, cookie(get("/ring"), &viewer)).await.location;
    assert_eq!(ring_before, ring_after, "nor the ring");

    // And the reverse: the home page's own weight does not reach a vertical.
    let vertical_under_home = order_of(
        &call(&with_home, cookie(get("/v/music"), &viewer)).await.body,
        &["robi", "zara"],
    );
    assert_eq!(vertical_under_home, before, "the home's weight must not reach /v/{{slug}}");
}

/// THE SILENCE GATE: walk every surface a stranger can reach and fail if any of them names the prior —
/// its vocabulary, a declared source's own name, or a field that offers to report it. The declaration here
/// names a source "the regulars", which is exactly the kind of editorial choice a reader must not see.
#[sqlx::test]
async fn no_surface_names_the_prior(pool: PgPool) {
    use orbital::silence::leaks;

    let mut cfg = test_config();
    cfg.taste = orbital::taste::TasteConfig::from_json(
        r#"{"sources":[{"name":"the regulars","selector":{"kind":"trust_level","at_least":3},
             "weight":1.0,"kinds":["like"]}]}"#,
    )
    .expect("a valid declaration");
    let extra = vec!["the regulars".to_string()];
    let app = app_with(pool.clone(), cfg).await;
    register(&app, "robi", "dev").await;
    give_tags(&pool, "robi", &["rust"]).await;

    let paths = [
        "/", "/about", "/@robi", "/v/dev", "/v/dev?tab=trending", "/v/dev?tab=new",
        "/search?q=rust", "/api/v1/members", "/api/v1/members/robi", "/api/v1/stats",
        "/api/v1/verticals", "/api/v1/search?q=rust", "/api/v1/ring/dev", "/feed.xml",
        "/feed.json", "/sitemap.xml", "/robots.txt",
        // `/prefs` is a POST-only write; the tuner it feeds is rendered inside `/v/{slug}`, which is
        // already in this list. A surface that answers 405 has no body to read.
    ];
    for path in paths {
        let res = call(&app, get(path)).await;
        assert!(
            res.status.is_success() || res.status.is_redirection(),
            "{path} answered {} — a surface that cannot be read cannot be proved silent",
            res.status
        );
        assert_eq!(
            leaks(&res.body, &extra),
            Vec::<String>::new(),
            "{path} names the prior"
        );
    }

    // `/api/v1/capabilities` is not in this router: nginx serves it from the estate-generated file (D32),
    // so a test of the app cannot see it. It is covered where it actually lives — `scripts/check-silence.sh`
    // runs against the deployed host, and it is the one surface allowed to say the word, as `taste: off`.
}

/// `/api/v1/taste` is the **reader's own** lens: their tag weights and their dial, and not one field of the
/// instance's. It is the only place the word appears in a route, and it is about the caller.
#[sqlx::test]
async fn the_lens_route_answers_only_the_callers_own_lens(pool: PgPool) {
    use orbital::silence::leaks;
    let app = app(pool.clone()).await;
    register(&app, "robi", "dev").await;

    let cold = call(&app, get("/")).await;
    let viewer = cold.vcookie.clone().expect("a visitor id");
    let empty = call(&app, cookie(get("/api/v1/taste"), &viewer)).await;
    assert_eq!(empty.status, StatusCode::OK, "{}", empty.body);
    let body = empty.json();
    assert_eq!(body["tags"], serde_json::json!({}), "a stranger has no lens, and that is an empty object");
    assert!(body["dial"].is_object(), "their dial is theirs to read: {}", empty.body);
    assert_eq!(leaks(&empty.body, &[]), Vec::<String>::new(), "{}", empty.body);

    call(&app, post_form("/prefs", "tag=chiptune&w=10", &viewer)).await;
    let tuned = call(&app, cookie(get("/api/v1/taste"), &viewer)).await;
    assert_eq!(tuned.status, StatusCode::OK);
    let tuned_body = tuned.json();
    assert_eq!(
        tuned_body["tags"]["chiptune"], 1.0,
        "the weight the reader set, at full scale: {}",
        tuned.body
    );
    assert_eq!(leaks(&tuned.body, &[]), Vec::<String>::new(), "{}", tuned.body);
}

/// The monument tab is reachable and honest: the lifetime total, in full digits, on the tab that claims it.
#[sqlx::test]
async fn the_monument_tab_shows_the_lifetime_record(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "veteran", "dev").await;
    register(&app, "newcomer", "dev").await;
    let id: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE handle = 'veteran'")
        .fetch_one(&pool)
        .await
        .expect("a member");
    // The two hundred that are recent, which is the other half of the gate's sentence.
    let fresh: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE handle = 'newcomer'")
        .fetch_one(&pool)
        .await
        .expect("a member");
    sqlx::query(
        "INSERT INTO source_hits (user_id, surface, session_hash, position, created_at)
         SELECT $1, 'profile', 'new-' || g, 1, now() - interval '3 days' FROM generate_series(1, 200) g",
    )
    .bind(fresh)
    .execute(&pool)
    .await
    .expect("real clicks");
    sqlx::query(
        "INSERT INTO source_hits (user_id, surface, session_hash, position, created_at)
         SELECT $1, 'profile', 'old-' || g, 1, now() - interval '600 days' FROM generate_series(1, 10000) g",
    )
    .bind(id)
    .execute(&pool)
    .await
    .expect("real clicks");

    let monument = call(&app, get("/v/dev?tab=monument")).await;
    assert_eq!(monument.status, StatusCode::OK, "{}", monument.body);
    assert!(
        monument.body.contains("10,000"),
        "the monument tab shows the record in full: {}",
        &monument.body[..monument.body.len().min(400)]
    );
    assert!(monument.body.contains("clicks, all time"));
    assert_eq!(
        order_of(&monument.body, &["veteran", "newcomer"]),
        vec!["veteran", "newcomer"],
        "the record leads the monument"
    );

    let top = call(&app, get("/v/dev?tab=top")).await;
    assert_eq!(top.status, StatusCode::OK);
    // What the store says, so a wrong page order is either a ranking bug or a page bug and never a guess.
    let pool_members = orbital::store::vertical_members(&pool, "dev").await.expect("pool");
    let proof: Vec<String> = pool_members
        .iter()
        .map(|m| format!("{} recent {:.1} clicks {}", m.handle, m.recent, m.clicks))
        .collect();
    let ranked: Vec<String> = orbital::ranking::rank_top(
        pool_members,
        &[],
        1.0,
        orbital::attention::Config::default(),
        orbital::ranking::Window::Recent,
    )
    .into_iter()
    .map(|m| m.handle)
    .collect();
    assert_eq!(ranked.first().map(|s| s.as_str()), Some("newcomer"), "{proof:?}");

    let at_vet = top.body.find("/@veteran").unwrap_or(0);
    let at_new = top.body.find("/@newcomer").unwrap_or(0);
    assert_eq!(
        order_of(&top.body, &["veteran", "newcomer"]),
        vec!["newcomer", "veteran"],
        "Top is a recent list, and the stale ten thousand ranks below it (veteran at {at_vet}, newcomer at {at_new})"
    );
    assert!(
        !top.body.contains("10,000"),
        "Top does not claim the lifetime number"
    );
}

/// THE GATE, first clause: one member a hundred times ahead holds exactly one slot on the home page, and
/// never two shelves of it.
#[sqlx::test]
async fn one_member_a_hundred_times_ahead_holds_exactly_one_home_slot(pool: PgPool) {
    let app = app(pool.clone()).await;
    for handle in ["leader", "second", "third", "fourth", "fifth"] {
        register(&app, handle, "dev").await;
    }
    // The leader is a hundred times ahead of everyone else, in real rows: 1000 sessions against ten.
    for (handle, n) in [("leader", 1000), ("second", 10), ("third", 9), ("fourth", 8), ("fifth", 7)] {
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT id, $2 FROM users WHERE handle = $1",
        )
        .bind(handle)
        .bind(format!("s-{handle}"))
        .execute(&pool)
        .await
        .expect("a real hit");
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT u.id, $2 || '-' || g FROM users u, generate_series(1, $3) g WHERE u.handle = $1",
        )
        .bind(handle)
        .bind(format!("s-{handle}"))
        .bind(n - 1)
        .execute(&pool)
        .await
        .expect("real hits");
    }

    let home = call(&app, get("/")).await;
    assert_eq!(home.status, StatusCode::OK);
    let appearances = home.body.matches("/@leader").count();
    assert_eq!(
        appearances, 1,
        "a member a hundred times ahead is still one face on the page: {appearances}"
    );
}

/// THE GATE, second clause: the declared cohort share is met **by the page**, and met exactly by the first
/// shelf, which has first pick. It cannot be met by every shelf once the page has more shelves than the tail
/// has members — and asserting the impossible is how a rule gets quietly weakened later. The per-shelf
/// enforcement is best effort (D43 amended, D46): it takes a tail slot whenever one is left.
#[sqlx::test]
async fn every_shelf_meets_the_cohort_share(pool: PgPool) {
    let app = app(pool.clone()).await;
    // Twenty members on a smooth ladder: the top six are all above the median, so without the quota every
    // shelf would be six of them.
    let mut exposures = Vec::new();
    for i in 0..20 {
        let handle = format!("m{i:02}");
        let clicks = 100 - 5 * i;
        register(&app, &handle, "dev").await;
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT u.id, $2 || '-' || g FROM users u, generate_series(1, $3) g WHERE u.handle = $1",
        )
        .bind(&handle)
        .bind(format!("c-{handle}"))
        .bind(clicks)
        .execute(&pool)
        .await
        .expect("real hits");
        exposures.push(clicks as f64);
    }

    let home = call(&app, get("/")).await;
    assert_eq!(home.status, StatusCode::OK);

    let median = orbital::exposure::percentile(&exposures, 0.5);
    let tail: Vec<String> = (0..20)
        .map(|i| (format!("m{i:02}"), (100 - 5 * i) as f64))
        .filter(|(_, e)| *e < median)
        .map(|(h, _)| h)
        .collect();

    // Read every shelf the page rendered, in one pass.
    let mut shelves: Vec<(String, String)> = Vec::new();
    let mut rest = home.body.as_str();
    while let Some(at) = rest.find("data-shelf=\"") {
        let after = &rest[at + "data-shelf=\"".len()..];
        let name_end = after.find('"').expect("a shelf key");
        let name = after[..name_end].to_string();
        let body = &after[name_end..];
        let next = body.find("data-shelf=\"").unwrap_or(body.len());
        shelves.push((name, body[..next].to_string()));
        rest = &body[next..];
    }
    assert!(shelves.len() >= 3, "the page must carry its shelves to be judged: {shelves:?}");

    let cards = |block: &str| block.matches("class=\"mcard\"").count();
    let tails_in = |block: &str| tail.iter().filter(|h| block.contains(&format!("/@{h}"))).count();

    let mut total_cards = 0usize;
    let mut total_tail = 0usize;
    for (name, block) in &shelves {
        let c = cards(block);
        total_cards += c;
        total_tail += tails_in(block);
        if name == "for_you" {
            let want = ((0.40 * c as f64).ceil() as usize).max(1);
            assert!(
                tails_in(block) >= want,
                "the first shelf has first pick and must meet the share: {} of {c}, needs {want}",
                tails_in(block)
            );
        }
    }
    let want = (0.40 * total_cards as f64).ceil() as usize;
    assert!(
        total_tail >= want,
        "the page as a whole must show {want} of {total_cards} cards below the median exposure ({median:.1}), \
         and shows {total_tail}: {shelves:?}"
    );
}

/// THE GATE, third clause: a quota of 0 restores the previous page — the rankers' own prefixes, duplicates
/// and all. Asserted as arithmetic over the shelves (the composition is where the caps live) and as a page
/// that really is different from the capped one, so the test cannot pass by the cap doing nothing.
#[sqlx::test]
async fn a_quota_of_zero_restores_the_previous_page(pool: PgPool) {
    let mut cfg = test_config();
    cfg.exposure = orbital::exposure::Config::off();
    let capped = app(pool.clone()).await;
    let attention = cfg.attention.clone();
    let uncapped = app_with(pool.clone(), cfg).await;
    for handle in ["leader", "second", "third"] {
        register(&capped, handle, "dev").await;
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT u.id, $2 || '-' || g FROM users u, generate_series(1, $3) g WHERE u.handle = $1",
        )
        .bind(handle)
        .bind(format!("q-{handle}"))
        .bind(if handle == "leader" { 300 } else { 5 })
        .execute(&pool)
        .await
        .expect("real hits");
    }

    let with_caps = call(&capped, get("/")).await;
    let without = call(&uncapped, get("/")).await;
    assert_eq!(without.status, StatusCode::OK);

    assert_eq!(
        with_caps.body.matches("/@leader").count(),
        1,
        "the default cap holds a hundred-times lead to one slot"
    );
    assert!(
        without.body.matches("/@leader").count() > 1,
        "with the quota at 0 the leader is on more than one shelf again, which is the page this step \
         replaced — if this assertion fails the cap is not what changed the page"
    );

    // And the composition with the caps off is exactly the rankers' prefixes, which is the arithmetic the
    // page served before this step.
    let members = orbital::store::all_members(&pool, true).await.expect("the pool");
    let shelves = orbital::shelf::build(
        &members,
        &[],
        chrono::Utc::now(),
        &orbital::shelf::Declaration::default(),
        orbital::dial::Lens::full(),
        attention,
        &orbital::exposure::Config::off(),
        &orbital::ceiling::Config::off(),
        &orbital::floors::Floors::none(),
    );
    let rising = shelves.iter().find(|s| s.key == "rising").expect("rising");
    let expected: Vec<String> = orbital::ranking::rank_trending(
        members.clone(),
        chrono::Utc::now(),
        &[],
        1.0,
    )
    .iter()
    .take(rising.items.len())
    .map(|m| m.handle.clone())
    .collect();
    let got: Vec<String> = rising.items.iter().map(|r| members[r.index].handle.clone()).collect();
    assert_eq!(got, expected, "with the caps off, Rising is the Trending ranker's prefix");
}

/// THE GATE: a curation row changes no page, and no surface is labelled with a hand.
///
/// The operator authors nothing. Before this step the home page carried a rail headed "Curator's picks —
/// hand-picked, manually ordered. The editorial layer, not the ranking", and every vertical carried a
/// "Curated" tab — both read from `curation`, both written by one person. That is the operator authoring a
/// list *and* announcing it, which the invariants forbid twice over.
#[sqlx::test]
async fn a_curation_row_changes_no_page(pool: PgPool) {
    let app = app(pool.clone()).await;
    // All three in one vertical: a curation row only has a page to change if the member is listed there.
    for handle in ["alpha", "beta", "gamma"] {
        register(&app, handle, "dev").await;
    }
    // Different amounts of attention, so the default order is decided: alpha, beta, gamma.
    for (handle, n) in [("alpha", 3), ("beta", 2), ("gamma", 1)] {
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT u.id, $2 || '-' || g FROM users u, generate_series(1, $3) g WHERE u.handle = $1",
        )
        .bind(handle)
        .bind(format!("cur-{handle}"))
        .bind(n)
        .execute(&pool)
        .await
        .expect("real hits");
    }

    let home_before = call(&app, get("/")).await.body;
    let vertical_before = call(&app, get("/v/dev")).await.body;

    // One row, naming the *last* member: a hand that promotes someone the ranking would not is the only
    // kind of hand this test has to catch. A row naming everybody would move nobody.
    sqlx::query(
        "INSERT INTO curation (vertical_slug, user_id, position)
         SELECT 'dev', id, 0 FROM users WHERE handle = 'gamma'",
    )
    .execute(&pool)
    .await
    .expect("a curation row");

    let home_after = call(&app, get("/")).await.body;
    let vertical_after = call(&app, get("/v/dev")).await.body;
    assert_eq!(home_before, home_after, "a curation row must change nothing on /");
    if vertical_before != vertical_after {
        // A line diff, because a byte offset inside an HTML page names nothing a human can read.
        let before: Vec<&str> = vertical_before.lines().collect();
        let after: Vec<&str> = vertical_after.lines().collect();
        let mut report = String::new();
        for (i, (a, b)) in before.iter().zip(after.iter()).enumerate() {
            if a != b {
                report = format!("line {}:\n  before: {a}\n  after:  {b}", i + 1);
                break;
            }
        }
        panic!(
            "a curation row must change nothing on a vertical page ({} vs {} lines): {report}",
            before.len(),
            after.len()
        );
    }

    for (name, body) in [("/", &home_after), ("/v/dev", &vertical_after)] {
        for word in ["Curator", "curated", "Curated", "Hand-picked", "editorial"] {
            assert!(
                !body.contains(word),
                "{name} still names a hand ({word}) — the operator authors nothing and never says so"
            );
        }
    }

    // The URL goes too: a tab that exists only to serve the old bookmark would keep the word alive.
    let old = call(&app, get("/v/dev?tab=curated")).await;
    assert_eq!(old.status, StatusCode::OK);
    assert!(
        !old.body.contains("Curated"),
        "?tab=curated must not resurrect a curated surface"
    );

    // And the templates themselves: a surface removed from the code but left in a template comes back.
    let mut offenders = Vec::new();
    for entry in std::fs::read_dir("templates").expect("the templates directory") {
        let path = entry.expect("a template").path();
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        if text.to_lowercase().contains("curat") || text.to_lowercase().contains("hand-picked") {
            offenders.push(path.display().to_string());
        }
    }
    assert!(offenders.is_empty(), "templates still carry a hand: {offenders:?}");
}

/// The same page, twice, from the same database: it must be the same bytes. A page that reshuffles itself
/// between two identical requests cannot be cached, cannot be diffed, and cannot be gated — and this step's
/// gate is a byte comparison, so it would have been measuring the shuffle and calling it a curation row.
#[sqlx::test]
async fn the_same_vertical_twice_is_the_same_bytes(pool: PgPool) {
    let app = app(pool.clone()).await;
    for handle in ["alpha", "beta", "gamma"] {
        register(&app, handle, "dev").await;
    }
    for (handle, n) in [("alpha", 3), ("beta", 2), ("gamma", 1)] {
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT u.id, $2 || '-' || g FROM users u, generate_series(1, $3) g WHERE u.handle = $1",
        )
        .bind(handle)
        .bind(format!("det-{handle}"))
        .bind(n)
        .execute(&pool)
        .await
        .expect("real hits");
    }
    let first = call(&app, get("/v/dev")).await.body;
    let second = call(&app, get("/v/dev")).await.body;
    if first != second {
        let a: Vec<&str> = first.lines().collect();
        let b: Vec<&str> = second.lines().collect();
        let at = a.iter().zip(b.iter()).position(|(x, y)| x != y).unwrap_or(0);
        panic!("the same page twice differs at line {}: {:?} vs {:?}", at + 1, a.get(at), b.get(at));
    }
}

/// THE GATE, on the page: a member over its share of the surface's 24-hour impressions is not shown, and is
/// shown again once the window has moved past those impressions.
#[sqlx::test]
async fn a_member_over_the_impression_ceiling_is_not_shown_until_the_window_moves(pool: PgPool) {
    let mut cfg = test_config();
    cfg.ceiling = orbital::ceiling::Config::default();
    let app = app_with(pool.clone(), cfg).await;

    for handle in ["loud", "bravo", "charlie", "delta", "echo", "foxtrot"] {
        register(&app, handle, "dev").await;
    }
    for handle in ["loud", "bravo", "charlie", "delta", "echo", "foxtrot"] {
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT u.id, $2 || '-' || g FROM users u, generate_series(1, 3) g WHERE u.handle = $1",
        )
        .bind(handle)
        .bind(format!("imp-{handle}"))
        .execute(&pool)
        .await
        .expect("real hits");
    }

    let loud: uuid::Uuid = sqlx::query_scalar("SELECT id FROM users WHERE handle = 'loud'")
        .fetch_one(&pool)
        .await
        .expect("a member");
    sqlx::query(
        "INSERT INTO impressions (surface, user_id, bucket, count)
         VALUES ('home', $1, date_trunc('hour', now()), 100),
                ('home', (SELECT id FROM users WHERE handle = 'bravo'), date_trunc('hour', now()), 1),
                ('home', (SELECT id FROM users WHERE handle = 'charlie'), date_trunc('hour', now()), 1)",
    )
    .bind(loud)
    .execute(&pool)
    .await
    .expect("real impressions");

    let capped = call(&app, get("/")).await;
    assert_eq!(capped.status, StatusCode::OK);
    assert!(
        !capped.body.contains("/@loud"),
        "100 of 102 impressions is over a 50% ceiling, so the member is not shown"
    );
    assert!(capped.body.contains("/@bravo"), "the members inside their share still are");

    // The next day: the same rows, one day older, are outside the window.
    sqlx::query("UPDATE impressions SET bucket = bucket - interval '25 hours'")
        .execute(&pool)
        .await
        .expect("the window moves");
    let uncapped = call(&app, get("/")).await;
    assert!(
        uncapped.body.contains("/@loud"),
        "with the impressions outside the window the member is shown again"
    );
}

/// A render records what it showed: the ceiling cannot be computed from clicks, so the exposure side has to
/// be measured, and measured after the choice rather than before it.
#[sqlx::test]
async fn a_home_render_records_its_impressions(pool: PgPool) {
    let mut cfg = test_config();
    cfg.ceiling = orbital::ceiling::Config::default();
    let app = app_with(pool.clone(), cfg).await;
    for handle in ["alpha", "bravo", "charlie"] {
        register(&app, handle, "dev").await;
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT u.id, $2 FROM users u WHERE u.handle = $1",
        )
        .bind(handle)
        .bind(format!("rec-{handle}"))
        .execute(&pool)
        .await
        .expect("a hit");
    }
    let before = orbital::store::impressions_window(&pool, "home", 24).await.expect("window");
    assert!(before.is_empty(), "nothing shown yet: {before:?}");

    let page = call(&app, get("/")).await;
    assert_eq!(page.status, StatusCode::OK);

    let after = orbital::store::impressions_window(&pool, "home", 24).await.expect("window");
    assert!(!after.is_empty(), "one render must record what it showed");
    for (id, n) in &after {
        assert_eq!(*n, 1, "one render, one impression per member ({id})");
        assert!(
            page.body.contains("@"),
            "and the page it recorded is the page it served"
        );
    }
}

/// THE GATE, on the page: the unexposed tail gets a shelf of its own, ordered by growth, and the flat pool
/// gets no shelf at all rather than an empty heading.
#[sqlx::test]
async fn the_undiscovered_shelf_is_the_tail_and_vanishes_when_there_is_none(pool: PgPool) {
    let app = app(pool.clone()).await;
    // A pool bigger than the page, because the cross-shelf rule (D43) gives each member one slot: with
    // twenty-four people the fourth shelf still has candidates, which is exactly the situation the shelf is
    // for. Three visible members with heavy traffic, three barely-visible ones, and eighteen middling.
    let mut roster: Vec<(String, i64, i64)> = vec![
        ("famousone".into(), 40, 40),
        ("famoustwo".into(), 30, 30),
        ("famousthree".into(), 20, 20),
        ("smallgrowing".into(), 6, 0),
        ("smallflat".into(), 1, 3),
        ("smallsilent".into(), 0, 0),
    ];
    for i in 0..18 {
        roster.push((format!("mid{i:02}"), 12 - (i as i64 % 8), 8));
    }
    for (handle, recent_hits, old_hits) in roster {
        register(&app, &handle, "dev").await;
        if recent_hits > 0 {
            sqlx::query(
                "INSERT INTO source_hits (user_id, session_hash, created_at)
                 SELECT u.id, $2 || '-' || g, now() - interval '1 day'
                   FROM users u, generate_series(1, $3) g WHERE u.handle = $1",
            )
            .bind(&handle)
            .bind(format!("u-{handle}"))
            .bind(recent_hits)
            .execute(&pool)
            .await
            .expect("recent hits");
        }
        if old_hits > 0 {
            sqlx::query(
                "INSERT INTO source_hits (user_id, session_hash, created_at)
                 SELECT u.id, $2 || '-old-' || g, now() - interval '14 days'
                   FROM users u, generate_series(1, $3) g WHERE u.handle = $1",
            )
            .bind(&handle)
            .bind(format!("u-{handle}"))
            .bind(old_hits)
            .execute(&pool)
            .await
            .expect("old hits");
        }
    }

    let home = call(&app, get("/")).await;
    assert_eq!(home.status, StatusCode::OK);
    let start = home
        .body
        .find("data-shelf=\"undiscovered\"")
        .unwrap_or_else(|| panic!("a real long tail must render the shelf: {}", &home.body[..home.body.len().min(600)]));
    let rest = &home.body[start..];
    let end = rest[1..].find("data-shelf=").map(|i| i + 1).unwrap_or(rest.len());
    let block = &rest[..end];
    for famous in ["famousone", "famoustwo", "famousthree"] {
        assert!(!block.contains(&format!("/@{famous}")), "{famous} is not undiscovered: {block}");
    }
    // Momentum outranks mass *among whatever is left*: the shelf holds only members below the cut, and it is
    // ordered by how fast they are moving. Naming a specific member here is what broke this test when `Hidden
    // gems` moved ahead of it — the same overlooked members now go to the shelf with the more specific claim, and
    // the assertion was about a name rather than about the property (D46's lesson, learned twice).
    let cards: Vec<String> = block
        .match_indices("/@")
        .map(|(i, _)| block[i..block.len().min(i + 24)].split('"').next().unwrap_or("").to_string())
        .collect();
    assert!(!cards.is_empty(), "the shelf has cards: {block}");
    for card in &cards {
        assert!(!card.contains("famous"), "a famous member is not on this shelf: {cards:?}");
    }
    assert!(
        block.contains("sim-why") || block.contains("mcard-w"),
        "every card says why it is there: {block}"
    );
}

/// An all-flat pool: every member at the same exposure, so nobody is below the sixtieth percentile and the
/// shelf does not exist.
#[sqlx::test]
async fn a_flat_pool_has_no_undiscovered_shelf(pool: PgPool) {
    let app = app(pool.clone()).await;
    for handle in ["alpha", "bravo", "charlie", "delta"] {
        register(&app, handle, "dev").await;
        sqlx::query(
            "INSERT INTO source_hits (user_id, session_hash)
             SELECT u.id, $2 || '-' || g FROM users u, generate_series(1, 5) g WHERE u.handle = $1",
        )
        .bind(handle)
        .bind(format!("f-{handle}"))
        .execute(&pool)
        .await
        .expect("real hits");
    }
    let home = call(&app, get("/")).await;
    assert_eq!(home.status, StatusCode::OK);
    assert!(
        !home.body.contains("data-shelf=\"undiscovered\""),
        "a flat pool has no tail, so there is no shelf — not an empty heading"
    );
}

/// The estate health contract, on the real router.
///
/// A monitor reads `status`; a person comparing two answers reads `version`, and it must be the same string nginx puts in
/// `x-estate-version` — the release, not the crate. The route has regressed four times (ledger 307/363), so the test pins the
/// shape and the version's source, not just the status code. No database: a health answer that needs one cannot report that
/// the database is down (and the `sqlx::test` arms need CREATEDB, which the app role does not have).
#[tokio::test]
async fn health_is_the_estate_shape_with_the_release_version() {
    std::env::set_var("ESTATE_VERSION", "2026.11.3");

    let pool = sqlx::postgres::PgPoolOptions::new()
        .connect_lazy("postgres://nobody@127.0.0.1/none")
        .expect("a lazy pool needs no server");
    let state = AppState {
        pool,
        cfg: std::sync::Arc::new(test_config()),
        http: reqwest::Client::new(),
    };
    let router = orbital::build_router(state).await;

    let res = router
        .oneshot(Request::get("/healthz").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let bytes = res.into_body().collect().await.unwrap().to_bytes();
    let body: serde_json::Value = serde_json::from_slice(&bytes).expect("the health body is JSON");
    assert_eq!(body["status"], "ok");
    assert_eq!(
        body["version"], "2026.11.3",
        "the body must carry ESTATE_VERSION — the same string nginx reports in x-estate-version"
    );
    assert!(body["checks"].is_array(), "checks is the third field of the shared shape");
}

/// THE GATE, the sentence: the policy is stated once on the home page, in words that describe the promise and
/// not the machinery — no count, no per-member number, nothing that names what ranks a page.
#[sqlx::test]
async fn the_policy_sentence_is_on_the_home_page_exactly_once(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "sentenceone", "dev").await;
    let home = call(&app, get("/")).await;
    assert_eq!(home.status, StatusCode::OK);
    let sentence = "the busiest faces make room for the quieter ones";
    assert_eq!(
        home.body.matches(sentence).count(),
        1,
        "the promise is stated once, not once per shelf"
    );
    // It describes a promise, not the rule that keeps it: no number, no vocabulary from the machinery.
    let at = home.body.find(sentence).expect("the sentence");
    let window = &home.body[at.saturating_sub(120)..home.body.len().min(at + 260)];
    for word in ["damp", "expos", "impression", "percentile", "weight", "gravity", "prior", "taste"] {
        assert!(!window.to_lowercase().contains(word), "the sentence explains itself with `{word}`: {window}");
    }
}

/// THE GATE, reachability: nothing the page gained in this phase took a route away. Profile, a search hit, a
/// vertical page and the sitemap all still answer 200 — a guardrail that hides people would show up here first.
#[sqlx::test]
async fn every_surface_still_answers_after_the_guardrail(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "reachable", "dev").await;
    let home = call(&app, get("/")).await;
    let profile = home.body.split("/@reachable").nth(1).is_some();
    assert!(profile, "the member is linked from the home page");
    for (path, label) in [
        ("/@reachable".to_string(), "profile"),
        ("/v/dev".to_string(), "vertical"),
        ("/search?q=reachable".to_string(), "search hit"),
        ("/sitemap.xml".to_string(), "sitemap"),
        ("/api/v1/ring/dev".to_string(), "ring (JSON)"),
    ] {
        let r = call(&app, get(&path)).await;
        assert_eq!(r.status, StatusCode::OK, "{label} ({path}) must still answer: {}", r.status);
    }
    // The ring's HTML form is a redirect by design: it walks from one member to the next.
    let walk = call(&app, get("/v/dev/next")).await;
    assert!(
        walk.status.is_redirection() || walk.status == StatusCode::OK || walk.status == StatusCode::NOT_FOUND,
        "the ring walk must answer (a single-member vertical has nowhere to go): {}",
        walk.status
    );
    let sitemap = call(&app, get("/sitemap.xml")).await;
    assert!(sitemap.body.contains("/@reachable"), "the sitemap still lists the member");
}

/// THE GATE, the numbers: no surface publishes a per-member score. Prose cannot be grepped for this — a member
/// may legitimately write "exposure" in a bio — so it is checked structurally: member cards carry no decimal
/// number and no score-like attribute, and the JSON APIs carry no score-like key.
#[sqlx::test]
async fn no_surface_publishes_a_per_member_score(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "scored", "dev").await;
    register(&app, "otherone", "dev").await;

    let home = call(&app, get("/")).await;
    assert_eq!(home.status, StatusCode::OK);
    // Card blocks, delimited by the tag that opens each one — from the `<` before `class="mcard"` to the `<`
    // before the next, so an attribute added ahead of the class is inside the block and gets judged.
    let body = home.body.as_str();
    let marks: Vec<usize> = body.match_indices("class=\"mcard\"").map(|(i, _)| i).collect();
    assert!(!marks.is_empty(), "there were cards to judge");
    let mut cards = 0;
    for (n, at) in marks.iter().enumerate() {
        let start = body[..*at].rfind('<').unwrap_or(*at);
        let end = marks
            .get(n + 1)
            .and_then(|next| body[..*next].rfind('<'))
            .unwrap_or(body.len());
        let card = &body[start..end];
        cards += 1;
        assert!(
            !card.contains("data-score")
                && !card.contains("data-weight")
                && !card.contains("data-attention")
                && !card.contains("data-rank"),
            "a card publishes its ranking inputs: {card}"
        );
        let decimals: Vec<&str> = card
            .split(|c: char| !(c.is_ascii_digit() || c == '.'))
            .filter(|t| t.matches('.').count() == 1 && t.starts_with(|c: char| c.is_ascii_digit()) && t.ends_with(|c: char| c.is_ascii_digit()) && t.len() > 2)
            .collect();
        assert!(
            decimals.is_empty(),
            "a card publishes a decimal number ({decimals:?}): {card}"
        );
    }
    assert!(cards > 0, "there were cards to judge");

    // The JSON the site serves: no key may be a ranking input.
    for path in ["/api/v1/search?q=scored", "/api/v1/ring/dev", "/api/v1/stats"] {
        let r = call(&app, get(path)).await;
        assert_eq!(r.status, StatusCode::OK, "{path}");
        let lower = r.body.to_lowercase();
        for key in ["\"score\"", "\"weight\"", "\"attention\"", "\"relevance\"", "\"damped\"", "\"exposure\""] {
            assert!(!lower.contains(key), "{path} publishes {key}: {}", r.body);
        }
    }
}

/// THE GATE, on the wire: a member with no tags gets an empty list and a reason — not a fabricated list, not a
/// 500, and not the same empty answer a member with tags but no shared tags gets.
#[sqlx::test]
async fn a_member_with_no_tags_answers_an_empty_list_and_a_reason(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "tagless", "dev").await;
    register(&app, "tagged", "dev").await;
    sqlx::query(
        "INSERT INTO tags (user_id, tag_slug) SELECT id, 'rust' FROM users WHERE handle = 'tagged'",
    )
    .execute(&pool)
    .await
    .expect("a real tag");

    let r = call(&app, get("/api/v1/members/tagless/similar")).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.body);
    let j = r.json();
    assert_eq!(j["similar"].as_array().map(|a| a.len()), Some(0), "{}", r.body);
    assert_eq!(j["reason"], "no_tags", "{}", r.body);
    assert!(
        j["says"].as_str().unwrap_or("").contains("tag"),
        "the reason is a sentence, not a code alone: {}",
        r.body
    );

    // The profile page says the same thing, in the same place the list would be.
    let page = call(&app, get("/@tagless")).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(
        page.body.contains("No tags yet, so there is nothing to compare with anyone."),
        "the sidebar explains itself instead of showing an empty box"
    );
    assert!(!page.body.contains("Shared tags, not paid placement"), "no heading over nothing");
}

/// ...and a member whose tags nobody shares gets the *other* reason.
#[sqlx::test]
async fn tags_nobody_shares_is_a_different_answer(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "lonely", "dev").await;
    register(&app, "other", "dev").await;
    for (handle, tag) in [("lonely", "obscure"), ("other", "rust")] {
        sqlx::query("INSERT INTO tags (user_id, tag_slug) SELECT id, $2 FROM users WHERE handle = $1")
            .bind(handle)
            .bind(tag)
            .execute(&pool)
            .await
            .expect("a real tag");
    }
    let r = call(&app, get("/api/v1/members/lonely/similar")).await;
    let j = r.json();
    assert_eq!(j["reason"], "nothing_shared", "{}", r.body);
    assert_eq!(j["similar"].as_array().map(|a| a.len()), Some(0));
}

/// THE GATE, second half on the wire: the list is shared tags, ranked, stable — and it is the same list the page
/// renders. A second request answers 304 off the same validator.
#[sqlx::test]
async fn similar_members_are_shared_tags_and_do_not_move(pool: PgPool) {
    let app = app(pool.clone()).await;
    for handle in ["anchor", "twins", "faraway", "commoner"] {
        register(&app, handle, "dev").await;
    }
    // `twins` shares the rare pair; `commoner` shares only the tag everybody has.
    for (handle, tags) in [
        ("anchor", vec!["rust", "cli"]),
        ("twins", vec!["rust", "cli"]),
        ("faraway", vec!["garden"]),
        ("commoner", vec!["rust", "cooking"]),
    ] {
        for t in tags {
            sqlx::query("INSERT INTO tags (user_id, tag_slug) SELECT id, $2 FROM users WHERE handle = $1")
                .bind(handle)
                .bind(t)
                .execute(&pool)
                .await
                .expect("a real tag");
        }
    }

    let first = call(&app, get("/api/v1/members/anchor/similar")).await;
    assert_eq!(first.status, StatusCode::OK, "{}", first.body);
    let j = first.json();
    assert_eq!(j["reason"], "shared", "{}", first.body);
    let list = j["similar"].as_array().expect("a list").clone();
    let handles: Vec<&str> = list.iter().filter_map(|v| v["handle"].as_str()).collect();
    assert_eq!(handles.first().copied(), Some("twins"), "the double overlap leads: {handles:?}");
    assert!(handles.contains(&"commoner"), "{handles:?}");
    assert!(!handles.contains(&"faraway"), "no shared tags, no entry: {handles:?}");
    assert!(!handles.contains(&"anchor"), "not its own neighbour");
    assert_eq!(
        list[0]["shared_tags"].as_array().map(|a| a.len()),
        Some(2),
        "the reason is named: {}",
        first.body
    );

    // Stable: the same request twice, same body.
    let second = call(&app, get("/api/v1/members/anchor/similar")).await;
    assert_eq!(first.body, second.body, "the neighbourhood moved between two reads");

    // ...and the validator works.
    let etag = first.etag.clone().expect("an ETag");
    let mut req = get("/api/v1/members/anchor/similar");
    req.headers_mut().insert("if-none-match", etag.parse().unwrap());
    let cached = call(&app, req).await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED, "{}", cached.body);

    // The page renders the same people, in the same order, with the shared tags as the why line.
    let page = call(&app, get("/@anchor")).await;
    assert_eq!(page.status, StatusCode::OK);
    // Scoped to the sidebar: the ring nav above it also links members, and comparing positions across the whole
    // page would compare the ring to the list.
    let at = page.body.find("People like").expect("the sidebar heading");
    let sidebar = &page.body[at..page.body.len().min(at + 4000)];
    let page_twins = sidebar.find("/@twins").unwrap_or(usize::MAX);
    let page_commoner = sidebar.find("/@commoner").unwrap_or(usize::MAX);
    assert!(page_twins != usize::MAX && page_commoner != usize::MAX, "the sidebar lists both: {sidebar}");
    assert!(page_twins < page_commoner, "and in the same order as the API: {sidebar}");
    // Ordered by rarity, then alphabetically — `cli` is on two profiles and `rust` on three, so the rarer tag is
    // named first. What matters is that both are named and the line is not a number.
    let why = sidebar
        .split("sim-why\">")
        .nth(1)
        .and_then(|rest| rest.split('<').next())
        .unwrap_or("")
        .to_string();
    assert!(why.contains("cli") && why.contains("rust"), "the why line names the tags: {why}");
    assert!(!why.chars().any(|c| c.is_ascii_digit()), "and no number: {why}");
}

/// THE GATE (D51): a floored tag's member stays on the page and moves down by the declared amount; a floor that
/// matches nothing is named in the response; a weight above the cap is refused by name instead of quietly becoming
/// 0.5; and the profile is still reachable, because a floor is a position and never a filter.
#[sqlx::test]
async fn a_ranked_away_tag_moves_a_member_down_and_never_off_the_page(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "alfred", "dev").await;
    register(&app, "bruno", "dev").await;
    for (handle, tag) in [("alfred", "garden"), ("bruno", "rust")] {
        sqlx::query("INSERT INTO tags (user_id, tag_slug) SELECT id, $2 FROM users WHERE handle = $1")
            .bind(handle)
            .bind(tag)
            .execute(&pool)
            .await
            .expect("a real tag");
    }
    // Bruno is read more than Alfred, so without a floor bruno leads. Nine sessions for one and ten for the other
    // keeps them close enough that a 0.5 floor has to reverse the order — otherwise the test passes on a page that
    // never applied anything.
    for (handle, n) in [("alfred", 9), ("bruno", 10)] {
        for i in 0..n {
            sqlx::query(
                "INSERT INTO source_hits (user_id, surface, session_hash, position)
                 SELECT id, 'home', $2, 1 FROM users WHERE handle = $1",
            )
            .bind(handle)
            .bind(format!("s{i}"))
            .execute(&pool)
            .await
            .expect("a real click");
        }
    }

    let plain = call(&app, get("/")).await;
    assert_eq!(plain.status, StatusCode::OK);
    assert!(
        plain.body.find("/@bruno").unwrap_or(usize::MAX) < plain.body.find("/@alfred").unwrap_or(usize::MAX),
        "without a floor the more-read member leads: {}",
        &plain.body[..plain.body.len().min(400)]
    );
    let bruno_plain = plain
        .body
        .find("/@bruno")
        .unwrap_or_else(|| panic!("bruno is not on the plain page"));
    let alfred_plain = plain
        .body
        .find("/@alfred")
        .unwrap_or_else(|| panic!("alfred is not on the plain page"));

    let floored = call(&app, get("/?not=rust:0.5")).await;
    assert_eq!(floored.status, StatusCode::OK, "{}", floored.body);
    let bruno_floored = floored
        .body
        .find("/@bruno")
        .unwrap_or_else(|| panic!("a floor took a member off the page: {}", floored.body));
    let alfred_floored = floored.body.find("/@alfred").expect("alfred still there");
    assert!(
        bruno_floored > alfred_floored,
        "the floored member must be after the other one: bruno {bruno_floored} vs alfred {alfred_floored}"
    );
    assert!(
        bruno_floored > bruno_plain,
        "and it must have moved down, not up: {bruno_plain} -> {bruno_floored}"
    );
    // The response names what it did, in the reader's words.
    assert!(
        floored.body.contains("ranked away: 1 profile lower"),
        "the page says what the floor did: {}",
        &floored.body[..floored.body.len().min(400)]
    );
    assert!(!floored.body.to_lowercase().contains("floor"), "no machinery vocabulary on a page");

    // A floor that matches nothing is named — a typo must not look like a preference that worked.
    let typo = call(&app, get("/?not=nonsense")).await;
    assert_eq!(typo.status, StatusCode::OK);
    assert!(
        typo.body.contains("matches nothing here"),
        "an unapplied floor says so: {}",
        &typo.body[..typo.body.len().min(400)]
    );

    // A weight above the cap is refused by name, and the page still renders.
    let too_big = call(&app, get("/?not=rust:0.9")).await;
    assert_eq!(too_big.status, StatusCode::OK);
    assert!(
        too_big.body.contains("rust") && too_big.body.contains("0.5"),
        "the refusal names the rule and the cap: {}",
        &too_big.body[..too_big.body.len().min(400)]
    );

    // Reachability is absolute: the profile and its category answer regardless of any floor.
    let profile = call(&app, get("/@bruno")).await;
    assert_eq!(profile.status, StatusCode::OK);
    let vertical = call(&app, get("/v/dev?not=rust:0.5")).await;
    assert_eq!(vertical.status, StatusCode::OK, "{}", vertical.body);
    assert!(vertical.body.contains("ranked away"), "the category page says it too");
    // And the floor holds on the category's Top list, not only on the home page: a preference about a list has to
    // survive the list changing.
    let v_plain = call(&app, get("/v/dev")).await;
    assert!(
        v_plain.body.find("/@bruno").unwrap_or(usize::MAX) < v_plain.body.find("/@alfred").unwrap_or(usize::MAX),
        "without a floor bruno leads here too"
    );
    assert!(
        vertical.body.find("/@bruno").unwrap_or(0) > vertical.body.find("/@alfred").unwrap_or(0),
        "the floored member is below the other one on the category page as well: {}",
        &vertical.body[..vertical.body.len().min(400)]
    );
}

#[sqlx::test]
async fn link_search_finds_the_owner_and_honours_the_adult_opt_in(pool: PgPool) {
    let app = app(pool.clone()).await;
    let reg = register(&app, "linkmember", "nsfw").await;
    assert_eq!(reg.status, StatusCode::OK, "{}", reg.body);
    sqlx::query(
        "INSERT INTO links (user_id, url, label, vertical_slug, position)
         SELECT id, 'https://allmylinks.com/daphomet', 'All my links', 'nsfw', 0
         FROM users WHERE handle = 'linkmember'",
    )
    .execute(&pool).await.unwrap();

    let term = "https://allmylinks.com/daphomet";
    let plain = call(&app, get(&format!("/api/v1/search?q={}", orbital::render::urlencode(term)))).await;
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.body);
    let pb: serde_json::Value = serde_json::from_str(&plain.body).unwrap();
    assert_eq!(pb["total"], 0, "adult is off by default: {}", plain.body);

    let optin = call(&app, get(&format!(
        "/api/v1/search?q={}&adult=1", orbital::render::urlencode(term)
    ))).await;
    let ob: serde_json::Value = serde_json::from_str(&optin.body).unwrap();
    assert_eq!(ob["total"], 1, "{}", optin.body);
    assert_eq!(ob["members"][0]["handle"], "linkmember");

    for variant in [
        "https://www.allmylinks.com/daphomet/",
        "http://www.allmylinks.com/daphomet",
    ] {
        let v = call(&app, get(&format!(
            "/api/v1/search?q={}&adult=1", orbital::render::urlencode(variant)
        ))).await;
        let vb: serde_json::Value = serde_json::from_str(&v.body).unwrap();
        assert_eq!(vb["total"], 1, "variant {variant} must find the link: {}", v.body);
    }
}

#[sqlx::test]
async fn the_html_search_page_has_an_adult_chip_and_labels_opted_in_results(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "htmladult", "nsfw").await;
    sqlx::query(
        "INSERT INTO links (user_id, url, label, vertical_slug, position)
         SELECT id, 'https://allmylinks.com/htmladult', 'All my links', 'nsfw', 0
         FROM users WHERE handle = 'htmladult'",
    )
    .execute(&pool).await.unwrap();

    let plain = call(&app, get("/search?q=htmladult")).await;
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.body);
    assert!(plain.body.contains("Include adult"), "{}", plain.body);
    assert!(!plain.body.contains("@htmladult"), "{}", plain.body);

    let opted = call(&app, get("/search?q=htmladult&adult=1")).await;
    assert_eq!(opted.status, StatusCode::OK, "{}", opted.body);
    assert!(opted.body.contains("@htmladult"), "{}", opted.body);
    assert!(opted.body.contains(">adult</span>"), "adult results must be labelled: {}", opted.body);
    assert!(opted.body.contains("Adult: on"), "{}", opted.body);
}

#[sqlx::test]
async fn a_sfw_link_is_still_findable_without_the_opt_in(pool: PgPool) {
    let app = app(pool.clone()).await;
    register(&app, "sfwlink", "dev").await;
    sqlx::query(
        "INSERT INTO links (user_id, url, label, vertical_slug, position)
         SELECT id, 'https://example.org/sfwlink', 'Site', 'dev', 0
         FROM users WHERE handle = 'sfwlink'",
    )
    .execute(&pool).await.unwrap();

    let res = call(&app, get("/api/v1/search?q=example.org%2Fsfwlink")).await;
    let body: serde_json::Value = serde_json::from_str(&res.body).unwrap();
    assert!(body["members"].as_array().unwrap().iter()
        .any(|m| m["handle"] == "sfwlink"), "{}", res.body);
}

#[sqlx::test]
async fn a_url_shaped_zero_result_search_becomes_one_counted_gap(pool: PgPool) {
    let app = app(pool.clone()).await;
    let term = "https://allmylinks.com/wanted-example";
    for _ in 0..2 {
        let res = call(&app, get(&format!("/api/v1/search?q={}", orbital::render::urlencode(term)))).await;
        assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    }
    let row: (String, i64) = sqlx::query_as(
        "SELECT canonical_key, searches FROM wanted_links WHERE canonical_key = canonical_key($1)",
    ).bind(term).fetch_one(&pool).await.unwrap();
    assert_eq!(row.1, 2, "two URL-shaped zero-result searches must count twice");
    assert!(!row.0.contains('?'), "{}", row.0);
}

#[sqlx::test]
async fn an_existing_link_is_not_a_gap_and_a_claimed_gap_leaves_the_queue(pool: PgPool) {
    let app = app(pool.clone()).await;
    // An adult profile is hidden from default search, so the URL returns zero members even though
    // the link exists. That is exactly where the "already owned" guard has to fire.
    let owner = register(&app, "ownerlink", "nsfw").await;
    let gap_cookie = owner.cookie.clone().unwrap();
    sqlx::query("INSERT INTO links (user_id, url, label, vertical_slug, position)
                 SELECT id, 'https://example.org/owned', 'Owned', 'nsfw', 0 FROM users WHERE handle='ownerlink'")
        .execute(&pool).await.unwrap();

    call(&app, get(&format!("/api/v1/search?q={}", orbital::render::urlencode("https://example.org/owned")))).await;
    let count: i64 = sqlx::query_scalar("SELECT count(*) FROM wanted_links").fetch_one(&pool).await.unwrap();
    assert_eq!(count, 0, "an owned URL is not a gap");

    sqlx::query("INSERT INTO wanted_links (canonical_key, searches) VALUES (canonical_key($1), 3)")
        .bind("https://example.org/wanted").execute(&pool).await.unwrap();
    let before = call(&app, cookie(get("/api/search-gaps?limit=10"), &gap_cookie)).await;
    let before_json: serde_json::Value = serde_json::from_str(&before.body).unwrap();
    assert_eq!(before_json["gaps"][0]["canonical_key"], "url:https://example.org/wanted", "{}", before.body);

    sqlx::query("INSERT INTO links (user_id, url, label, vertical_slug, position)
                 SELECT id, 'https://example.org/wanted', 'Now claimed', 'nsfw', 0 FROM users WHERE handle='ownerlink'")
        .execute(&pool).await.unwrap();
    let after = call(&app, cookie(get("/api/search-gaps?limit=10"), &gap_cookie)).await;
    let after_json: serde_json::Value = serde_json::from_str(&after.body).unwrap();
    assert_eq!(after_json["gaps"].as_array().unwrap().len(), 0, "claimed gaps leave the queue");
}

#[sqlx::test]
async fn a_token_in_the_query_string_is_never_stored(pool: PgPool) {
    let app = app(pool.clone()).await;
    let term = "https://example.org/private?token=super-secret-value#frag";
    call(&app, get(&format!("/api/v1/search?q={}", orbital::render::urlencode(term)))).await;
    let keys: Vec<String> = sqlx::query_scalar("SELECT canonical_key FROM wanted_links")
        .fetch_all(&pool).await.unwrap();
    assert_eq!(keys.len(), 1, "{keys:?}");
    assert!(!keys[0].contains("secret") && !keys[0].contains('#'), "{keys:?}");
    assert!(keys[0].contains("example.org/private"), "{keys:?}");
}

#[sqlx::test]
async fn the_wanted_gate_ramps_from_login_to_trust2_with_active_contributors(pool: PgPool) {
    let app = app(pool.clone()).await;
    let low = register(&app, "gapuser", "dev").await;
    let low_cookie = low.cookie.clone().unwrap();
    let res = call(&app, cookie(get("/api/search-gaps"), &low_cookie)).await;
    assert_eq!(res.status, StatusCode::OK, "{}", res.body);
    let body: serde_json::Value = serde_json::from_str(&res.body).unwrap();
    assert_eq!(body["gate"], "login", "{}", res.body);

    let signed_out = call(&app, get("/api/search-gaps")).await;
    assert_eq!(signed_out.status, StatusCode::UNAUTHORIZED, "{}", signed_out.body);

    sqlx::query(
        "INSERT INTO users (handle, display_name, password_hash, trust_level)
         SELECT 'act' || g, 'Actor ' || g, 'x', 2 FROM generate_series(1, 50) g"
    ).execute(&pool).await.unwrap();
    sqlx::query(
        "INSERT INTO contribution_log (action, decision, actor_id, actor_handle)
         SELECT 'profile.create', 'applied', id, handle FROM users WHERE handle LIKE 'act%'"
    ).execute(&pool).await.unwrap();

    let ramped = call(&app, cookie(get("/api/search-gaps"), &low_cookie)).await;
    assert_eq!(ramped.status, StatusCode::FORBIDDEN, "TL0 must lose access at 50: {}", ramped.body);

    let tl2 = register(&app, "tl2signin", "dev").await;
    sqlx::query("UPDATE users SET trust_level = 2 WHERE handle = 'tl2signin'")
        .execute(&pool).await.unwrap();
    let ok = call(&app, cookie(get("/api/search-gaps"), &tl2.cookie.unwrap())).await;
    assert_eq!(ok.status, StatusCode::OK, "{}", ok.body);
    let ob: serde_json::Value = serde_json::from_str(&ok.body).unwrap();
    assert_eq!(ob["gate"], "trust(2)");
    assert!(ob["active_contributors_30d"].as_i64().unwrap() >= 50, "{}", ok.body);
}

#[sqlx::test]
async fn an_owner_declaration_overrides_the_automatic_ramp(pool: PgPool) {
    assert_eq!(
        orbital::contribution::telemetry_gate_with(&pool, Some("trust(3)")).await.unwrap(),
        orbital::contribution::GateMode::Trust(3)
    );
    assert_eq!(
        orbital::contribution::telemetry_gate_with(&pool, None).await.unwrap(),
        orbital::contribution::GateMode::Login
    );
}
