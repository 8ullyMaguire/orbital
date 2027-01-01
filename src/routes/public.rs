//! Public, server-rendered pages. Everything a crawler or a visitor sees
//! without signing in, rendered as HTML by the Rust process.

use axum::extract::{Path, Query, State};
use axum::http::{header, HeaderMap};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::{Form, Router};
use chrono::Utc;
use serde::Deserialize;

use crate::auth::{Ctx, PageUser, VisitorId};
use crate::error::{AppError, PageError, PageResult};
use crate::html::{avatar, icon_svg, SITE_NAME};
use commons_feed::{FeedEntry, FeedMeta};

use crate::models::{MemberStat, User};
use crate::ranking::{self, RingItem};
use crate::render::*;
use crate::store;
use crate::text::{first_line, normalise_handle};
use crate::AppState;


pub fn router() -> Router<AppState> {
    Router::new()
        .route("/", get(home))
        .route("/about", get(about))
        .route("/v/{slug}", get(vertical))
        .route("/v/{slug}/embed", get(embed))
        .route("/v/{slug}/next", get(vertical_next))
        .route("/v/{slug}/feed.json", get(vertical_feed))
        .route("/@{handle}", get(profile))
        .route("/u/{handle}", get(profile_redirect))
        .route("/search", get(search))
        .route("/feed.json", get(feed_json))
        .route("/feed.xml", get(feed_xml))
        .route("/sitemap.xml", get(sitemap))
        .route("/robots.txt", get(robots))
        .route("/report", get(report).post(report_post))
}

/// Visibility is about the PRIMARY vertical, not about the adult flag. A member
/// with a SFW primary and an adult secondary belongs on the SFW leaderboard (and
/// Every profile is listed on the one surface. `nsfw` is a vertical like gaming, not a wall:
/// the platform stores links and labels, never adult media, so the destination site is where age
/// verification belongs. Kept as a function so the call sites still read as a rule and not a
/// coincidence.
pub(crate) fn visible(_m: &MemberStat) -> bool {
    true
}

pub(crate) fn card(m: &MemberStat, base: &str, rank: usize, mode: StatMode, now: chrono::DateTime<Utc>) -> MemberCard {
    let mut c = member_card(m, base, rank, mode, now);
    c.verified = m.bsky_handle.is_some();
    c
}

pub(crate) fn layout_for(
    ctx: &Ctx,
    verticals: &[crate::models::VerticalRow],
    me: Option<&User>,
) -> Layout {
    Layout::new(&ctx.base, false, verticals, me).with_lang(ctx.lang)
}

// ------------------------------------------------------------------ home

#[derive(Deserialize)]
pub struct HomeQuery {
    #[serde(default)]
    pub q: String,
    /// `?not=rust,v:music:0.4` — the reader's own floors (D51). Ephemeral: nothing is stored, so a shared link
    /// shows the same ordering to whoever opens it.
    #[serde(default)]
    pub not: String,
}

/// The weights that apply to this request. A signed-in member's own, otherwise the anonymous
/// visitor's; empty when personalisation has not kicked in yet (the warm-up rule lives in
/// `prefs::ViewerPrefs::ranking`).
async fn viewer_weights(st: &AppState, vid: &str, user: Option<&User>) -> Vec<(String, f64)> {
    let loaded = match user {
        Some(u) => crate::prefs::load_member(&st.pool, u.id).await,
        None => crate::prefs::load(&st.pool, vid).await,
    };
    loaded.map(|v| v.ranking().to_vec()).unwrap_or_default()
}

/// True when this browser asked not to be personalised.
fn personalisation_off(headers: &HeaderMap) -> bool {
    crate::auth::cookie_value(headers, crate::prefs::OFF_COOKIE).as_deref() == Some("1")
}

pub async fn home(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    VisitorId(vid): VisitorId,
    headers: HeaderMap,
    Query(q): Query<HomeQuery>,
) -> PageResult<HomeTemplate> {
    let now = Utc::now();
    let off = personalisation_off(&headers);
    let weights = if off {
        Vec::new()
    } else {
        viewer_weights(&st, &vid, user.as_ref()).await
    };
    let lens = crate::dial::lens(&st, &vid, crate::dial::Surface::Home).await;
    let attn = st.cfg.attention.clone();
    let verticals = store::populated_verticals(&st.pool, true).await?;
    let mut cards: Vec<VerticalCard> = Vec::new();

    for v in &verticals {
        // M2b: a bounded candidate pool and a count query replace a full roster decode per card.
        let members = store::vertical_members_limited(
            &st.pool,
            &v.slug,
            crate::shelf::CANDIDATE_CAP as i64,
        )
        .await?;
        let members: Vec<MemberStat> = members.into_iter().filter(visible).collect();
        let count = store::vertical_member_count(&st.pool, &v.slug).await?;
        // A vertical nobody is in is a real page with an honest empty state, and it is not a card on the front
        // page: "still growing" was the site advertising six rooms with nobody in them.
        if members.is_empty() || count == 0 {
            continue;
        }
        let ranked = ranking::rank_top(
            members,
            &weights,
            lens.relevance,
            attn.clone(),
            ranking::Window::Recent,
        );
        let top = ranked
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, m)| card(m, &ctx.base, i + 1, StatMode::Top, now))
            .collect();
        cards.push(VerticalCard {
            slug: v.slug.clone(),
            label: v.label.clone(),
            description: v.description.clone(),
            icon: icon_svg(&v.icon),
            members: count,
            accent: crate::text::accent_for(&v.slug),
            top,
        });
    }
    let all = store::all_members(&st.pool, true).await?;
    let mut all: Vec<MemberStat> = all.into_iter().filter(|m| visible(m)).collect();

    // The ceiling (D45): a member holding more than its declared share of this surface's 24-hour
    // impressions is not shown here until the window moves. Applied to the pool *before* composition so no
    // ranker has to know about it — and skipped entirely if it would empty the page, because the rule is a
    // way of sharing the surface, not of blanking it.
    let window = store::impressions_window(&st.pool, "home", 24).await?;
    let total: i64 = window.values().sum();
    let under: Vec<MemberStat> = all
        .iter()
        .filter(|m| !crate::ceiling::over_ceiling(window.get(&m.id).copied().unwrap_or(0), total, &st.cfg.ceiling))
        .cloned()
        .collect();
    if !under.is_empty() && under.len() < all.len() {
        all = under;
    }
    // Three shelves, composed by the estate's candidate arithmetic (`src/shelf.rs`). The ordered two run
    // at lambda 1.0, so their order is still `rank_trending`/`rank_new`'s order exactly; `For you`
    // spends a little relevance on diversity, which is the only shelf whose order is new.
    // The reader's floors, merged over the instance's (D51). A refusal — a weight above the cap, a name carrying a
    // colon — comes back as a note rather than a 400: the page still renders and the reader is told which of their
    // words was not understood, the same rule as a floor that matched nothing.
    let mut floor_error: Option<String> = None;
    let reader_floors = if q.not.trim().is_empty() {
        crate::floors::Floors::none()
    } else {
        crate::floors::Floors::parse_list(&q.not).unwrap_or_else(|e| {
            floor_error = Some(e);
            crate::floors::Floors::none()
        })
    };
    let floors = st.cfg.floors.merged(&reader_floors);
    let shelves: Vec<crate::render::ShelfView> =
        crate::shelf::build(
            &all,
            &weights,
            now,
            &crate::shelf::Declaration::default(),
            lens,
            attn,
            &st.cfg.exposure,
            &st.cfg.ceiling,
            &floors,
        )
            .into_iter()
            .map(|s| {
                let mode = match s.key {
                    "rising" => StatMode::Trending,
                    "new" => StatMode::New,
                    _ => StatMode::Top,
                };
                let cards = s
                    .items
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        let mut c = card(&all[r.index], &ctx.base, i + 1, mode, now);
                        c.why = r.why.clone();
                        c
                    })
                    .collect();
                crate::render::ShelfView {
                    key: s.key.to_string(),
                    title: s.title.to_string(),
                    subtitle: s.subtitle.to_string(),
                    cards,
                }
            })
            .collect();

    // M2a: the first bounded read from the catalogue. Six rows, whatever the roster size.
    let catalogue: Vec<crate::render::EntityCardView> = store::catalogue_entries(&st.pool, true, 6)
        .await?
        .into_iter()
        .map(|e| crate::render::EntityCardView {
            url: if e.handle.is_empty() {
                format!("/search?q={}", e.slug)
            } else {
                format!("/@{}", e.handle)
            },
            handle: e.handle.clone(),
            title: e.title,
            description: e.description,
            category_label: e.category_label,
            claimed: e.claimed,
        })
        .collect();

    // What this render put in front of someone, recorded once per member per hour. Recorded after the
    // choice, never before: a page that counted itself before choosing would inflate its own ceiling.
    let shown: Vec<uuid::Uuid> = shelves
        .iter()
        .flat_map(|s| s.cards.iter().filter_map(|c| c.member_id))
        .collect();
    if let Err(e) = store::record_impressions(&st.pool, "home", &shown).await {
        tracing::warn!("impressions not recorded: {e}");
    }

    let (total_members, total_clicks) = store::totals(&st.pool, true).await?;
    let quick = cards
        .iter()
        .take(3)
        .map(|c| (c.slug.clone(), c.label.clone()))
        .collect();

    // A directory page carries no tag signal - it *is* the directory - but it is still a page the
    // visitor read, and the warm-up counter is what decides when personalisation may start.
    if let Err(e) = crate::prefs::visit(&st.pool, &vid, &[]).await {
        tracing::warn!(error = %e, "page view not recorded");
    }
    // Every declared floor is named, including the ones that matched nothing: a typo that silently does nothing
    // is worse than a typo that says so.
    let mut floor_notes: Vec<String> = floors.report(&all).iter().map(|n| n.sentence(&all)).collect();
    if let Some(e) = floor_error {
        floor_notes.push(e);
    }
    let mut tuner = crate::routes::prefs::view(&st, &vid, user.as_ref()).await;
    if off {
        tuner.personalized = false;
        tuner.active = false;
    }
    tuner.off = off;

    Ok(HomeTemplate {
        layout: layout_for(&ctx, &verticals, user.as_ref()),
        tuner,
        verticals: cards,
        shelves,
        catalogue,
        total_members,
        total_clicks,
        quick,
        q: q.q,
        floor_notes,
    })
}

// ------------------------------------------------------------------ vertical

#[derive(Deserialize)]
pub struct VerticalQuery {
    #[serde(default)]
    pub tab: Option<String>,
    #[serde(default)]
    pub tag: Option<String>,
    /// The reader's own floors for this view (D51), same grammar as the home page.
    #[serde(default)]
    pub not: Option<String>,
}

pub async fn vertical(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    Path(slug): Path<String>,
    Query(q): Query<VerticalQuery>,
    VisitorId(vid): VisitorId,
    headers: HeaderMap,
) -> PageResult<VerticalTemplate> {
    let now = Utc::now();
    let off = personalisation_off(&headers);
    let weights = if off {
        Vec::new()
    } else {
        viewer_weights(&st, &vid, user.as_ref()).await
    };
    let lens = crate::dial::lens(&st, &vid, crate::dial::Surface::Vertical).await;
    let attn = st.cfg.attention.clone();
    let Some(v) = store::vertical_by_slug(&st.pool, &slug).await? else {
        return Err(PageError(AppError::NotFound));
    };
    // One surface: the adult vertical has a page like every other vertical.
    let verticals = store::populated_verticals(&st.pool, true).await?;
    // M2c: the page renders at most 100 cards. Decode a 3x candidate pool, not the whole vertical.
    let members: Vec<MemberStat> = store::vertical_members_limited(&st.pool, &v.slug, 300)
        .await?
        .into_iter()
        .filter(visible)
        .collect();
    let member_count = store::vertical_member_count(&st.pool, &v.slug).await?;

    let tab = q
        .tab
        .clone()
        .unwrap_or_else(|| "top".to_string())
        .to_lowercase();
    // The whitelist is the tab list, and it has to name every tab the page renders — a tab missing here
    // is a tab whose URL silently serves Top, which is how a "monument" link would quietly show the
    // recent list while its own label claimed the record.
    let tab = match tab.as_str() {
        "trending" | "new" | "monument" => tab,
        _ => "top".to_string(),
    };
    let active_tag = q.tag.clone().unwrap_or_default();

    let filtered: Vec<MemberStat> = if active_tag.is_empty() {
        members.clone()
    } else {
        members
            .iter()
            .filter(|m| m.tags.iter().any(|t| t == &active_tag))
            .cloned()
            .collect()
    };

    // The reader's floors, merged over the instance's (D51) — on a category page a `v:<slug>` and a tag are the
    // two things a reader can rank away.
    let mut floor_error: Option<String> = None;
    let reader_floors = match q.not.as_deref().map(str::trim) {
        None | Some("") => crate::floors::Floors::none(),
        Some(raw) => crate::floors::Floors::parse_list(raw).unwrap_or_else(|e| {
            floor_error = Some(e);
            crate::floors::Floors::none()
        }),
    };
    let floors = st.cfg.floors.merged(&reader_floors);

    // The ceiling and the rotation, on this vertical's own surface (D45).
    let surface = format!("v:{}", v.slug);
    let window = store::impressions_window(&st.pool, &surface, 24).await?;
    let surface_total: i64 = window.values().sum();
    let mut filtered = filtered;
    let keep: Vec<MemberStat> = filtered
        .iter()
        .filter(|m| !crate::ceiling::over_ceiling(window.get(&m.id).copied().unwrap_or(0), surface_total, &st.cfg.ceiling))
        .cloned()
        .collect();
    if !keep.is_empty() && keep.len() < filtered.len() {
        filtered = keep;
    }

    let ranked: Vec<MemberStat> = match tab.as_str() {
        "trending" => ranking::rank_trending(filtered.clone(), now, &weights, lens.ordered),
        "new" => ranking::rank_new(filtered.clone(), now, &weights, lens.ordered),
        // The monument: the lifetime record, with no lens and no decay (D42). Reachability for a member
        // whose fame has been amortised, and the honest answer to "who has ever been read here".
        "monument" => ranking::rank_monument(filtered.clone()),
        _ => ranking::rank_top_floored(
            filtered.clone(),
            &weights,
            lens.relevance,
            attn,
            ranking::Window::Recent,
            &floors,
        ),
    };
    let mode = match tab.as_str() {
        "trending" => StatMode::Trending,
        "new" => StatMode::New,
        "monument" => StatMode::Monument,
        _ => StatMode::Top,
    };
    // The tail rotates daily, and what the page showed is recorded after the choice.
    let ranked: Vec<MemberStat> = {
        let order: Vec<usize> = (0..ranked.len()).collect();
        let ids: Vec<uuid::Uuid> = ranked.iter().map(|m| m.id).collect();
        let shown = crate::ceiling::rotate(
            &order,
            &order,
            &ids,
            crate::ceiling::day_key(crate::ceiling::day_of(now)),
            &st.cfg.ceiling,
        );
        shown.into_iter().map(|i| ranked[i].clone()).collect()
    };
    let shown_ids: Vec<uuid::Uuid> = ranked.iter().take(100).map(|m| m.id).collect();
    if let Err(e) = store::record_impressions(&st.pool, &surface, &shown_ids).await {
        tracing::warn!("impressions not recorded for {surface}: {e}");
    }

    let rows: Vec<MemberCard> = ranked
        .iter()
        .take(100)
        .enumerate()
        .map(|(i, m)| {
            let mut c = card(m, &ctx.base, i + 1, mode, now);
            // Where this profile was found, carried as `?s=v:<slug>` so the profile page can label
            // the click. Without it every click says "profile" and the dashboard cannot answer
            // "how do people find you" at all.
            c.url = format!("{}?s={}", c.url, urlencode(&format!("v:{}", v.slug)));
            c
        })
        .collect();

    // Reading a category is a weak signal that the viewer cares about it: 0.05 a page, capped.
    if let Err(e) = crate::prefs::visit(&st.pool, &vid, &[(format!("v:{}", v.slug), 0.05)]).await {
        tracing::warn!(error = %e, "vertical view not recorded");
    }
    let mut tuner = crate::routes::prefs::view(&st, &vid, user.as_ref()).await;
    if off {
        tuner.personalized = false;
        tuner.active = false;
    }
    tuner.off = off;

    // M2c: aggregates come from SQL over the vertical, not from the 300 decoded candidates.
    let visitors_total = store::vertical_visitors_total(&st.pool, &v.slug).await?;
    let trending_count = store::vertical_trending_count(&st.pool, &v.slug).await?;
    let mut tags: Vec<TagCount> = store::vertical_tag_counts(&st.pool, &v.slug, 18)
        .await?
        .into_iter()
        .filter(|(t, _)| t != &active_tag)
        .map(|(t, n)| TagCount {
            href: format!("/v/{}?tab={}&tag={}", v.slug, tab, urlencode(&t)),
            slug: t,
            count: n,
        })
        .collect();
    tags.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.slug.cmp(&b.slug)));

    let tabs = vec![
        Tab {
            label: "Top".into(),
            href: format!("/v/{}?tab=top", v.slug),
            active: tab == "top",
            count: member_count,
        },
        Tab {
            label: "Trending".into(),
            href: format!("/v/{}?tab=trending", v.slug),
            active: tab == "trending",
            count: trending_count,
        },
        Tab {
            label: "New".into(),
            href: format!("/v/{}?tab=new", v.slug),
            active: tab == "new",
            count: member_count,
        },
        Tab {
            label: "Monument".into(),
            href: format!("/v/{}?tab=monument", v.slug),
            active: tab == "monument",
            count: member_count,
        },
    ];

    let embed_snippet = format!(
        r#"<iframe src="{}/v/{}/embed?view={}&count=5" width="300" height="360" frameborder="0" style="border:0;border-radius:12px" title="{} leaderboard"></iframe>"#,
        ctx.base, v.slug, tab, v.label
    );

    Ok(VerticalTemplate {
        layout: layout_for(&ctx, &verticals, user.as_ref()),
        v: VerticalHead {
            slug: v.slug.clone(),
            label: v.label.clone(),
            description: v.description.clone(),
            icon: icon_svg(&v.icon),
            members: member_count,
            nsfw: v.nsfw,
            accent: crate::text::accent_for(&v.slug),
            visitors_total,
        },
        tabs,
        tab: tab.clone(),
        rows,
        tags,
        active_tag: active_tag.clone(),
        clear_tag: format!("/v/{}?tab={}", v.slug, tab),
        embed_snippet,
        tuner,
        floor_notes: {
            let mut notes: Vec<String> = floors.report(&members).iter().map(|n| n.sentence(&members)).collect();
            if let Some(e) = floor_error {
                notes.push(e);
            }
            notes
        },
    })
}

// ------------------------------------------------------------------ profile

pub async fn profile_redirect(Path(handle): Path<String>) -> Redirect {
    Redirect::permanent(&format!("/@{handle}"))
}

#[derive(Deserialize)]
pub struct ProfileQuery {
    /// Where the visitor came from: `v:<slug>`, `similar`, `ring`. Absent means a direct link.
    #[serde(default)]
    pub s: Option<String>,
}

pub async fn profile(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    VisitorId(vid): VisitorId,
    Path(handle): Path<String>,
    Query(pq): Query<ProfileQuery>,
    _headers: HeaderMap,
) -> PageResult<Response> {
    let now = Utc::now();
    // Where the click came from, from the ?s= the listing carried. Whitelisted, because it ends up
    // in an analytics column.
    let surface = match pq.s.as_deref().map(|s| s.trim()) {
        Some("similar") => "similar".to_string(),
        Some("ring") => "ring".to_string(),
        Some(v) if v.starts_with("v:") && v.len() > 2 && v.len() <= 40 => v.replace('\'', ""),
        _ => "profile".to_string(),
    };
    let Ok(handle) = normalise_handle(&handle) else {
        return Err(PageError(AppError::NotFound));
    };
    let Some(owner) = store::user_by_handle(&st.pool, &handle).await? else {
        return Err(PageError(AppError::NotFound));
    };
    if owner.hidden {
        return Err(PageError(AppError::NotFound));
    }

    let pairs = store::verticals_of(&st.pool, owner.id).await?;
    let primary = pairs
        .iter()
        .find(|(_, role)| role == "primary")
        .map(|(s, _)| s.clone());
    let primary_nsfw = match &primary {
        Some(slug) => store::vertical_by_slug(&st.pool, slug)
            .await?
            .map(|v| v.nsfw)
            .unwrap_or(false),
        None => false,
    };

    // No segregation: one surface serves every profile, adult verticals included. `primary_nsfw`
    // and `owner.nsfw_enabled` are still read to label the page, not to hide it.
    let ctx_vertical = primary.clone();

    let is_self = user.as_ref().map(|u| u.id) == Some(owner.id);

    // A view is a fact about the visitor's day, not about the request: the
    // INSERT dedupes per (member, session, day) and the owner does not count.
    if !is_self {
        let hash = crate::auth::session_hash(&st.cfg.salt, &vid);
        let _ = store::record_view(
            &st.pool,
            owner.id,
            ctx_vertical.as_deref(),
            &hash,
        )
        .await;
    }

    let links = store::links_for(
        &st.pool,
        owner.id,
        ctx_vertical.as_deref(),
        true,
    )
    .await?;
    let link_cards: Vec<LinkCard> = links
        .iter()
        .enumerate()
        .map(|(i, l)| {
            link_card(
                &ctx.base,
                l,
                surface.as_str(),
                ctx_vertical.as_deref(),
                i + 1,
            )
        })
        .collect();

    let tags = store::tags_of(&st.pool, owner.id).await?;
    let stat = store::member_stat(&st.pool, owner.id, ctx_vertical.as_deref())
        .await?
        .ok_or(PageError(AppError::NotFound))?;
    let mut stat = stat;
    store::attach_follower_ranks(&st.pool, std::slice::from_mut(&mut stat)).await?;

    let badges: Vec<Badge> = pairs
        .iter()
        .map(|(slug, role)| Badge {
            slug: slug.clone(),
            label: pretty_vertical(slug),
            icon: icon_svg(icon_for_slug(slug)),
            href: format!("/v/{slug}"),
            role: role.clone(),
        })
        .collect();

    // D74: the sidebar is one SQL query with a boilerplate floor, not all 62k members scored in
    // Rust on every profile view. "Shared tags, not paid placement" is still the promise: a tag a
    // thousand members carry is not evidence and is dropped from both sides.
    let owner_tags = store::tags_of(&st.pool, owner.id).await?;
    // Reading a profile is the strongest passive signal we take: +0.15 per tag it carries, capped.
    let signal: Vec<(String, f64)> = owner_tags
        .iter()
        .map(|t| (t.clone(), 0.15))
        .collect();
    if let Err(e) = crate::prefs::visit(&st.pool, &vid, &signal).await {
        tracing::warn!(error = %e, "profile view not recorded");
    }
    let (hood_rows, hood_reason) = store::similar_members(&st.pool, owner.id, 5).await?;
    let hood_ids: Vec<uuid::Uuid> = hood_rows.iter().map(|r| r.id).collect();
    let hood_stats = store::member_stats_by_ids(&st.pool, None, &hood_ids).await?;
    let similar: Vec<MemberCard> = hood_rows
        .iter()
        .filter_map(|r| hood_stats.iter().find(|m| m.id == r.id))
        .map(|m| {
            let row = hood_rows.iter().find(|r| r.id == m.id);
            let mut c = card(m, &ctx.base, 0, StatMode::Similar, now);
            let tags: Vec<String> = row
                .map(|r| r.shared_tags.iter().take(3).cloned().collect())
                .unwrap_or_default();
            c.why = match row.and_then(|r| r.costars) {
                Some(n) if n > 0 => format!(
                    "shares {} · {} scene{} together",
                    tags.join(", "),
                    n,
                    if n == 1 { "" } else { "s" }
                ),
                _ => format!("shares {}", tags.join(", ")),
            };
            // The sidebar's contribution to "how do people find you" rides on the link, or the click is
            // indistinguishable from a direct visit.
            c.url = format!("{}?s=similar", c.url);
            c
        })
        .collect();
    let similar_reason = if similar.is_empty() { hood_reason.sentence().to_string() } else { String::new() };

    // Rings: the primary vertical's ring, then the global one.
    // D77: who she has worked with, from the StashDB scene credits (empty until `orbital costars`).
    let costar_rows = store::costar_members(&st.pool, owner.id, 5).await.unwrap_or_default();
    let costars: Vec<Costar> = costar_rows
        .iter()
        .map(|r| Costar {
            handle: r.handle.clone(),
            display_name: r.display_name.clone(),
            url: format!("{}/@{}", ctx.base, r.handle),
            why: if r.scenes == 1 { "1 scene together".to_string() } else { format!("{} scenes together", r.scenes) },
        })
        .collect();

    let mut rings: Vec<Ring> = Vec::new();
    let hub = store::owner_id(&st.pool).await?;
    let hub_tags = match hub {
        Some(id) => store::tags_of(&st.pool, id).await?,
        None => Vec::new(),
    };
    let day = now.timestamp() / 86_400;
    if let Some(p) = &primary {
        // D74: the ring reads tags and verticals only — never the statistics of every member in the
        // vertical (50,988 of them in nsfw), which is what it used to load on every profile view.
        let members = store::ring_candidates(&st.pool, Some(p)).await?;
        let order = ranking::ring(&members, &hub_tags, &[p.clone()], day);
        let (prev, next) = ranking::neighbours(&order, owner.id);
        rings.push(Ring {
            prev_href: prev.map(|m| format!("{}/@{}", ctx.base, m.ring_handle())).unwrap_or_default(),
            prev_name: prev.map(|m| m.ring_name().to_string()).unwrap_or_default(),
            center: format!("{} directory", pretty_vertical(p)),
            center_href: format!("/v/{p}"),
            next_href: next.map(|m| format!("{}/@{}", ctx.base, m.ring_handle())).unwrap_or_default(),
            next_name: next.map(|m| m.ring_name().to_string()).unwrap_or_default(),
        });
    }
    let all_visible = store::ring_candidates(&st.pool, None).await?;
    let order = ranking::ring(&all_visible, &hub_tags, &[], day);
    let (prev, next) = ranking::neighbours(&order, owner.id);
    rings.push(Ring {
        prev_href: prev.map(|m| format!("{}/@{}", ctx.base, m.ring_handle())).unwrap_or_default(),
        prev_name: prev.map(|m| m.ring_name().to_string()).unwrap_or_default(),
        center: "Everyone".to_string(),
        center_href: "/".to_string(),
        next_href: next.map(|m| format!("{}/@{}", ctx.base, m.ring_handle())).unwrap_or_default(),
        next_name: next.map(|m| m.ring_name().to_string()).unwrap_or_default(),
    });

    let canonical = format!("{}/@{}", ctx.base, owner.handle);
    let same_as: Vec<String> = [
        owner
            .bsky_handle
            .as_ref()
            .map(|h| format!("https://bsky.app/profile/{h}")),
        None,
    ]
    .into_iter()
    .flatten()
    .collect();
    let jsonld = profile_jsonld(
        &owner.display_name,
        &owner.handle,
        &canonical,
        &first_line(&owner.bio, 300),
        owner.avatar_url.as_deref(),
        &same_as,
        &tags,
    );
    let meta_description = if owner.bio.trim().is_empty() {
        format!(
            "{} (@{}) on {} — {}",
            owner.display_name,
            owner.handle,
            SITE_NAME,
            primary.as_deref().map(pretty_vertical).unwrap_or_else(|| "the directory".to_string())
        )
    } else {
        first_line(&owner.bio, 160)
    };
    let total_members = store::member_count(&st.pool, true).await?;

    let view = ProfileView {
        display_name: owner.display_name.clone(),
        handle: owner.handle.clone(),
        custom_domain: String::new(),
        verified: owner.bsky_handle.is_some(),
        bsky_url: owner
            .bsky_handle
            .as_ref()
            .map(|h| format!("https://bsky.app/profile/{h}"))
            .unwrap_or_default(),
        avatar: avatar(&owner.display_name, owner.avatar_url.as_deref(), &owner.accent, 96),
        accent: owner.accent.clone(),
        verticals: badges,
        trust_label: if owner.trust_level >= 2 {
            trust_label(owner.trust_level)
        } else {
            String::new()
        },
        bio: owner.bio.clone(),
        tags: tags.clone(),
        links: link_cards,
        stat_visitors: fmt_count(stat.visitors),
        stat_clicks: fmt_count(stat.clicks),
        stat_7d: fmt_count(stat.visitors_7d),
        stat_joined: month_year(owner.created_at),
        stat_followers: stat
            .followers
            .map(|n| fmt_count(n as i64))
            .unwrap_or_default(),
        rank_badge: match (stat.followers_pct, stat.followers_category.as_deref()) {
            (Some(p), Some(c)) if stat.followers.is_some() => format!("top {p}% in {c}"),
            _ => String::new(),
        },
        is_self,
        nsfw: false,
        jsonld,
        canonical,
        meta_description,
        // The general Atlas realm must not receive a name from an adult profile:
        // no contextual search link on adult verticals or adult-enabled accounts.
        atlas_href: if owner.display_name.trim().is_empty()
            || primary_nsfw
            || owner.nsfw_enabled
        {
            String::new()
        } else {
            crate::render::atlas_person_href(&owner.display_name)
        },
        rings,
        similar,
        similar_reason,
        costars,
        first_name: owner
            .display_name
            .split_whitespace()
            .next()
            .unwrap_or(&owner.display_name)
            .to_string(),
        total_members,
    };

    let verticals = store::populated_verticals(&st.pool, true).await?;
    Ok(ProfileTemplate {
        layout: layout_for(&ctx, &verticals, user.as_ref()),
        p: view,
    }
    .into_response())
}

fn pretty_vertical(slug: &str) -> String {
    match slug {
        "gaming" => "Video Games",
        "podcasters" => "Podcasters",
        "youtube" => "YouTubers",
        "music" => "Musicians",
        "art" => "Visual Artists",
        "dev" => "Developers",
        "writers" => "Writers",
        "vtubers" => "VTubers",
        "indie-web" => "Indie Web",
        "social" => "Social Creators",
        "nsfw" => "Adult Creators",
        other => other,
    }
    .to_string()
}

fn icon_for_slug(slug: &str) -> &'static str {
    match slug {
        "gaming" => "game",
        "podcasters" => "mic",
        "youtube" => "video",
        "music" => "music",
        "art" => "brush",
        "dev" => "code",
        "writers" => "pen",
        "vtubers" => "mask",
        "indie-web" => "globe",
        "social" => "camera",
        "nsfw" => "flame",
        _ => "dot",
    }
}


// ------------------------------------------------------------------ search

#[derive(Deserialize)]
pub struct SearchQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default, deserialize_with = "super::apiv1::adult_flag")]
    pub adult: bool,
    /// D68: the follower floor a reader can pick (0 = any).
    #[serde(default)]
    pub min: Option<i64>,
    /// D67: narrow to one category.
    #[serde(default)]
    pub cat: Option<String>,
    /// D69: "followers" orders by follower count first; anything else is A–Z.
    #[serde(default)]
    pub order: Option<String>,
    /// D71: ISO-2 country, or a region slug (`eu`, `latam`, …).
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub region: Option<String>,
}

pub async fn search(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    Query(q): Query<SearchQuery>,
    headers: HeaderMap,
) -> Result<Response, PageError> {
    let now = Utc::now();
    let verticals = store::populated_verticals(&st.pool, true).await?;
    let query = q.q.trim().to_string();
    // A pasted profile link names a person outright (D65): no ranking, no guessing — the search
    // box accepts a link from any indexed platform and lands on the member's page.
    let social = crate::social::parse(&query);
    if let Some(id) = &social {
        if let Some(hit) = store::entity_by_handle(&st.pool, id.platform, &id.handle).await? {
            if !hit.user_handle.is_empty() {
                return Ok(Redirect::to(&format!("/@{}", hit.user_handle)).into_response());
            }
        }
        // D75: a handle we know on ANOTHER platform is the same name, so x.com/SINFORSILK finds
        // the person whose onlyfans and loyalfans are sinforsilk. One owner only — a handle two
        // people use on two platforms stays a search, exactly like the bare @handle rule (D69).
        if let Some(owner) = store::handle_owner(&st.pool, &id.handle).await? {
            return Ok(Redirect::to(&format!("/@{owner}")).into_response());
        }
    }
    // A bare @handle is the same idea as a pasted link (D69): one owner on one platform is a person.
    if let Some(handle) = query.strip_prefix('@').map(str::trim).filter(|h| !h.is_empty()) {
        if let Some(owner) = store::handle_owner(&st.pool, &handle.to_lowercase()).await? {
            return Ok(Redirect::to(&format!("/@{owner}")).into_response());
        }
    }
    let q_encoded = crate::render::urlencode(&query);
    let cat = q.cat.as_deref().map(str::trim).filter(|c| !c.is_empty()).map(str::to_string);
    let min = q.min.filter(|n| *n > 0);
    let order = q.order.as_deref().filter(|o| *o == "followers").map(str::to_string);
    // D71: a country, or a region turned into its static list of ISO-2 codes.
    let country = q
        .country
        .as_deref()
        .map(str::trim)
        .map(str::to_ascii_uppercase)
        .filter(|c| c.len() == 2 && c.chars().all(|ch| ch.is_ascii_alphabetic()));
    let region = q
        .region
        .as_deref()
        .map(str::trim)
        .filter(|r| crate::geo::region_codes(r).is_some())
        .map(str::to_string);
    let countries: Option<Vec<String>> = match (&country, region.as_deref()) {
        (Some(c), _) => Some(vec![c.clone()]),
        (None, Some(r)) => crate::geo::region_codes(r)
            .map(|codes| codes.iter().map(|c| c.to_string()).collect()),
        _ => None,
    };
    // "In my country" comes from the edge's own header (Cloudflare sets CF-IPCountry); nothing is
    // stored, nothing finer than a country, and an unknown code (XX) is ignored.
    let my_country = headers
        .get("cf-ipcountry")
        .and_then(|v| v.to_str().ok())
        .map(|c| c.trim().to_ascii_uppercase())
        .filter(|c| c.len() == 2 && c.chars().all(|ch| ch.is_ascii_alphabetic()) && c != "XX")
        .unwrap_or_default();
    let (mut members, mut tags) =
        if query.is_empty() && cat.is_none() && min.is_none() && countries.is_none() {
            (Vec::new(), Vec::new())
        } else {
            store::search_filtered(
                &st.pool,
                &query,
                q.adult,
                store::SearchOpts {
                    min_followers: min,
                    category: cat.as_deref(),
                    order: order.as_deref(),
                    countries: countries.as_deref(),
                },
            )
            .await?
        };
    // D69: the rank badge, one query per category on the page.
    store::attach_follower_ranks(&st.pool, &mut members).await?;
    let followers_known = store::followers_known(&st.pool).await?;
    if members.is_empty() && !query.is_empty() && social.is_none() {
        // A clue, not a person: a recording failure must never break a read.
        let _ = store::record_search_gap(&st.pool, &query).await;
    }
    let cards: Vec<MemberCard> = members
        .iter()
        .enumerate()
        .map(|(i, m)| card(m, &ctx.base, i + 1, StatMode::Top, now))
        .collect();
    // M2c: the catalogue is a second, bounded source for the same query — a text match only.
    // D71: with a filter on (category, follower floor, country/region) the catalogue rows would be
    // drawn from outside it (search_entities knows none of those filters), so the section is left
    // out rather than shown unfiltered beside a filtered member list.
    let entity_rows = if !query.is_empty() && cat.is_none() && min.is_none() && countries.is_none() {
        store::search_entities(&st.pool, &query, true, 12).await?
    } else {
        Vec::new()
    };
    let entities: Vec<crate::render::EntityCardView> = entity_rows
        .into_iter()
        .map(|e| crate::render::EntityCardView {
            url: if e.handle.is_empty() {
                format!("/search?q={}", e.slug)
            } else {
                format!("/@{}", e.handle)
            },
            handle: e.handle.clone(),
            title: e.title,
            description: e.description,
            category_label: e.category_label,
            claimed: e.claimed,
        })
        .collect();
    let tag_rows = tags
        .drain(..)
        .map(|(slug, count)| TagCount {
            href: format!("/search?q={}", urlencode(&slug)),
            slug,
            count,
        })
        .collect();
    let quick = verticals
        .iter()
        .filter(|v| !v.nsfw)
        .take(10)
        .map(|v| (v.slug.clone(), v.label.clone()))
        .collect();
    let country_rows: Vec<(String, String)> = store::country_options(&st.pool, q.adult)
        .await?
        .into_iter()
        .map(|(code, n)| {
            let label = crate::geo::country_label(&code);
            (code, format!("{label} ({n})"))
        })
        .collect();
    // The chip is only offered for a country the page would actually list: with the adult gate off
    // a country whose members are all adult-flagged has no option, so it gets no chip either.
    let my_country = if country_rows.iter().any(|(c, _)| *c == my_country) {
        my_country
    } else {
        String::new()
    };

    Ok(SearchTemplate {
        layout: layout_for(&ctx, &verticals, user.as_ref()),
        q: query,
        q_encoded,
        adult: q.adult,
        members: cards,
        entities,
        tags: tag_rows,
        quick,
        cat: cat.unwrap_or_default(),
        min: min.unwrap_or(0),
        order: order.unwrap_or_default(),
        followers_known,
        country: country.unwrap_or_default(),
        region: region.unwrap_or_default(),
        countries: country_rows,
        regions: crate::geo::REGIONS
            .iter()
            .map(|(slug, label)| (slug.to_string(), label.to_string()))
            .collect(),
        my_country: my_country.clone(),
        my_country_label: crate::geo::country_label(&my_country),
        categories: verticals.iter().map(|v| (v.slug.clone(), v.label.clone())).collect(),
        follower_choices: vec![
            (0, "Any followers".to_string()),
            (1_000, "1k+ followers".to_string()),
            (2_000, "2k+ followers".to_string()),
            (10_000, "10k+ followers".to_string()),
            (50_000, "50k+ followers".to_string()),
            (100_000, "100k+ followers".to_string()),
        ],
    }
    .into_response())
}

// ------------------------------------------------------------------ ring

#[derive(Deserialize)]
pub struct NextQuery {
    /// Where the walk started. The ring order is the same one the profile page uses, so entering
    /// from a category page and entering from a profile walk the same circle.
    #[serde(default)]
    pub from: Option<String>,
}

/// `/v/{slug}/next` — the addressable form of the webring. A profile's ring only exists while you
/// are on a profile; this makes the walk something you can link to, share, or crawl, and gives the
/// members ranked 40+ a route to a visitor that does not depend on being near the top.
pub(crate) async fn vertical_next(
    State(st): State<AppState>,
    VisitorId(vid): VisitorId,
    Path(slug): Path<String>,
    Query(q): Query<NextQuery>,
) -> PageResult<Response> {
    let Some(v) = store::vertical_by_slug(&st.pool, &slug).await? else {
        return Err(PageError(AppError::NotFound));
    };
    let mut members: Vec<MemberStat> = store::vertical_members(&st.pool, &v.slug)
        .await?
        .into_iter()
        .filter(|m| visible(m))
        .collect();
    if members.is_empty() {
        return Err(PageError(AppError::NotFound));
    }
    let hub_tags = match store::owner_id(&st.pool).await? {
        Some(id) => store::tags_of(&st.pool, id).await?,
        None => Vec::new(),
    };
    let day = chrono::Utc::now().timestamp() / 86_400;
    members.sort_by(|a, b| a.handle.cmp(&b.handle));
    let order = crate::ranking::ring(&members, &hub_tags, &[v.slug.clone()], day);

    let from = q
        .from
        .as_deref()
        .map(|h| h.trim().trim_start_matches('@').to_ascii_lowercase());
    let current = from.and_then(|f| {
        members
            .iter()
            .find(|m| m.handle.eq_ignore_ascii_case(&f))
            .map(|m| m.id)
    });
    // With weights, the step is the viewer's own walk (SPEC v3 §3): relevance, continuity, novelty.
    // Without them it is the ring order that has always been here.
    let weights = crate::prefs::load(&st.pool, &vid)
        .await
        .map(|v| v.ranking().to_vec())
        .unwrap_or_default();
    let visited = std::collections::HashSet::new();
    let lens = crate::dial::lens(&st, &vid, crate::dial::Surface::Ring).await;
    let personalised =
        current.and_then(|id| crate::ranking::ring_next(&members, id, &weights, &visited, lens.relevance));
    let next = match (personalised, current) {
        (Some(m), _) => m,
        (None, Some(id)) => {
            let pos = order.iter().position(|m| m.id == id);
            match pos {
                Some(i) => order[(i + 1) % order.len()],
                None => order[0],
            }
        }
        (None, None) => order[0],
    };
    Ok(Redirect::to(&format!("/@{}?s=ring", next.handle)).into_response())
}

// ------------------------------------------------------------------ embeds

#[derive(Deserialize)]
pub struct EmbedQuery {
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub count: Option<i64>,
}

pub async fn embed(
    State(st): State<AppState>,
    ctx: Ctx,
    Path(slug): Path<String>,
    Query(q): Query<EmbedQuery>,
) -> PageResult<EmbedTemplate> {
    let now = Utc::now();
    let Some(v) = store::vertical_by_slug(&st.pool, &slug).await? else {
        return Err(PageError(AppError::NotFound));
    };
    if v.nsfw {
        return Err(PageError(AppError::NotFound));
    }
    let count = q.count.unwrap_or(5).clamp(1, 20);
    let view = q.view.unwrap_or_else(|| "top".to_string());
    let members: Vec<MemberStat> = store::vertical_members(&st.pool, &v.slug)
        .await?
        .into_iter()
        .filter(|m| !m.nsfw_enabled)
        .collect();
    // An embed is one artefact served to somebody else's page: personalising it would mean a
    // different iframe per visitor and a cache that can never be shared. Weights stay out.
    let (ranked, mode) = match view.as_str() {
        // No weights means no lens term at all, so the dial cannot change this page's order.
        "trending" => (ranking::rank_trending(members, now, &[], 1.0), StatMode::Trending),
        "new" => (ranking::rank_new(members, now, &[], 1.0), StatMode::New),
        // An embed serves the same bytes to every page that includes it, so it ranks under the
        // declaration's own policy and never a reader's dial.
        _ => (
            ranking::rank_top(members, &[], 1.0, st.cfg.attention.clone(), ranking::Window::Recent),
            StatMode::Top,
        ),
    };
    let cards: Vec<MemberCard> = ranked
        .iter()
        .take(count as usize)
        .enumerate()
        .map(|(i, m)| card(m, &ctx.base, i + 1, mode, now))
        .collect();
    Ok(EmbedTemplate {
        title: v.label.clone(),
        subtitle: match mode {
            StatMode::Trending => "trending this week".to_string(),
            StatMode::New => "newest members".to_string(),
            _ => "all time".to_string(),
        },
        members: cards,
        join_url: format!("{}/app/#/join", ctx.base),
    })
}

// ------------------------------------------------------------------ feeds
//
// All three documents come from `commons-feed`'s one model: the member-to-item mapping is written once and RSS,
// Atom and JSON Feed are renderers over it. Before this the same mapping existed three times and the XML escaped
// each field by hand — the two bugs the crate was written to stop (an unescaped `&` making the document
// unparseable while the server still returns 200, and markdown reaching a reader as asterisks).

fn feed_entries(base: &str, members: &[MemberStat]) -> Vec<FeedEntry> {
    members
        .iter()
        .take(100)
        .map(|m| {
            let url = format!("{base}/@{}", m.handle);
            FeedEntry {
                id: url.clone(),
                link: url,
                title: format!("{} (@{})", m.display_name, m.handle),
                summary: Some(m.bio.clone()),
                author: Some(m.handle.clone()),
                published: Some(m.last_active_at),
                categories: m.tags.clone(),
            }
        })
        .collect()
}

fn site_meta(base: &str) -> FeedMeta {
    FeedMeta {
        title: format!("{SITE_NAME} — everybody"),
        link: format!("{base}/"),
        description: Some(TAGLINE.to_string()),
        language: Some("en".to_string()),
        self_url: Some(format!("{base}/feed.xml")),
        id: Some(format!("{base}#everybody")),
    }
}

fn feed_response(content_type: &'static str, body: String) -> Response {
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

pub async fn feed_json(State(st): State<AppState>, _ctx: Ctx) -> PageResult<Response> {
    let members = store::all_members_limited(&st.pool, true, 100).await?;
    let members: Vec<MemberStat> = members.into_iter().filter(|m| visible(m)).collect();
    let mut meta = site_meta(&st.cfg.public_base);
    meta.self_url = Some(format!("{}/feed.json", st.cfg.public_base));
    Ok(feed_response(
        "application/feed+json; charset=utf-8",
        commons_feed::json_feed(&meta, &feed_entries(&st.cfg.public_base, &members)),
    ))
}

pub(crate) async fn vertical_feed(
    State(st): State<AppState>,
    _ctx: Ctx,
    Path(slug): Path<String>,
) -> PageResult<Response> {
    let Some(v) = store::vertical_by_slug(&st.pool, &slug).await? else {
        return Err(PageError(AppError::NotFound));
    };
    let members: Vec<MemberStat> = store::vertical_members_limited(&st.pool, &v.slug, 100)
        .await?
        .into_iter()
        .filter(|m| visible(m))
        .collect();
    let meta = FeedMeta {
        title: format!("{SITE_NAME} — {}", v.label),
        link: format!("{}/v/{}", st.cfg.public_base, v.slug),
        description: Some(v.description.clone()),
        language: Some("en".to_string()),
        self_url: Some(format!("{}/v/{}/feed.json", st.cfg.public_base, v.slug)),
        id: Some(format!("{}/v/{}", st.cfg.public_base, v.slug)),
    };
    Ok(feed_response(
        "application/feed+json; charset=utf-8",
        commons_feed::json_feed(&meta, &feed_entries(&st.cfg.public_base, &members)),
    ))
}

pub(crate) async fn feed_xml(State(st): State<AppState>, _ctx: Ctx) -> PageResult<Response> {
    let members = store::all_members_limited(&st.pool, true, 100).await?;
    let members: Vec<MemberStat> = members.into_iter().filter(|m| visible(m)).collect();
    Ok(feed_response(
        "application/rss+xml; charset=utf-8",
        commons_feed::rss2(&site_meta(&st.cfg.public_base), &feed_entries(&st.cfg.public_base, &members)),
    ))
}

pub(crate) async fn sitemap(State(st): State<AppState>, _ctx: Ctx) -> PageResult<Response> {
    // One sitemap for one directory: the adult vertical is a category in it, not a separate
    // corpus to keep out of an index.
    let mut body = String::from(
        r#"<?xml version="1.0" encoding="utf-8"?>
<urlset xmlns="http://www.w3.org/1999/xhtml/sitemap/0.9">"#,
    );
    body = body.replace("http://www.w3.org/1999/xhtml/sitemap/0.9", "http://www.sitemaps.org/schemas/sitemap/0.9");
    {
        let base = &st.cfg.public_base;
        body.push_str(&format!(
            "<url><loc>{base}/</loc><changefreq>hourly</changefreq><priority>1.0</priority></url>"
        ));
        body.push_str(&format!(
            "<url><loc>{base}/about</loc><priority>0.5</priority></url>"
        ));
        for v in store::populated_verticals(&st.pool, true).await? {
            // A count answers "is this vertical empty" without decoding its whole roster.
            if store::vertical_member_count(&st.pool, &v.slug).await? == 0 {
                continue;
            }
            body.push_str(&format!(
                "<url><loc>{base}/v/{}</loc><changefreq>hourly</changefreq><priority>0.9</priority></url>",
                v.slug
            ));
        }
        for (handle, updated) in store::sitemap_entries(&st.pool, true).await? {
            body.push_str(&format!(
                "<url><loc>{base}/@{}</loc><lastmod>{}</lastmod><priority>0.8</priority></url>",
                crate::text::esc(&handle),
                updated.format("%Y-%m-%d")
            ));
        }
    }
    body.push_str("</urlset>");
    Ok((
        [(header::CONTENT_TYPE, "application/xml; charset=utf-8")],
        body,
    )
        .into_response())
}

pub(crate) async fn robots(ctx: Ctx) -> Response {
    let body = format!(
        "User-agent: *\nAllow: /\nDisallow: /app\nDisallow: /lens\nDisallow: /prefs\nDisallow: /l/\nDisallow: /api/\n\nSitemap: {}/sitemap.xml\n",
        ctx.base
    );
    (
        [(header::CONTENT_TYPE, "text/plain; charset=utf-8")],
        body,
    )
        .into_response()
}

// ------------------------------------------------------------------ about + report

pub async fn about(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
) -> PageResult<AboutTemplate> {
    let verticals = store::populated_verticals(&st.pool, true).await?;
    Ok(AboutTemplate {
        layout: layout_for(&ctx, &verticals, user.as_ref()),
    })
}

pub async fn report(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    Query(q): Query<ReportQuery>,
) -> PageResult<ReportTemplate> {
    let verticals = store::populated_verticals(&st.pool, true).await?;
    Ok(ReportTemplate {
        layout: layout_for(&ctx, &verticals, user.as_ref()),
        handle: q.u.clone().unwrap_or_default(),
        vertical: q.v.clone().unwrap_or_default(),
        done: false,
        error: String::new(),
    })
}

#[derive(Deserialize)]
pub struct ReportQuery {
    #[serde(default)]
    pub u: Option<String>,
    #[serde(default)]
    pub v: Option<String>,
}

#[derive(Deserialize)]
pub struct ReportForm {
    #[serde(default)]
    pub handle: String,
    #[serde(default)]
    pub vertical: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub detail: String,
}

pub async fn report_post(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    Form(form): Form<ReportForm>,
) -> PageResult<ReportTemplate> {
    let verticals = store::populated_verticals(&st.pool, true).await?;
    let handle = normalise_handle(&form.handle).unwrap_or_default();
    let target = store::user_by_handle(&st.pool, &handle).await?;
    let Some(target) = target else {
        return Ok(ReportTemplate {
            layout: layout_for(&ctx, &verticals, user.as_ref()),
            handle: form.handle.clone(),
            vertical: form.vertical.clone(),
            done: false,
            error: "No profile with that handle.".to_string(),
        });
    };
    let reason = if form.reason.trim().is_empty() {
        "other".to_string()
    } else {
        crate::text::truncate(&form.reason, 60)
    };
    let vertical = if form.vertical.trim().is_empty() {
        None
    } else {
        Some(form.vertical.trim().to_string())
    };
    store::create_flag(
        &st.pool,
        user.as_ref().map(|u| u.id),
        target.id,
        vertical.as_deref(),
        &reason,
        &crate::text::truncate(&form.detail, 2000),
    )
    .await?;
    Ok(ReportTemplate {
        layout: layout_for(&ctx, &verticals, user.as_ref()),
        handle,
        vertical: String::new(),
        done: true,
        error: String::new(),
    })
}

// ------------------------------------------------------------------ helpers


#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    fn member(verticals: &[&str], trust: i16) -> MemberStat {
        MemberStat {
            id: Uuid::new_v4(),
            handle: "h".into(),
            display_name: "H".into(),
            bio: String::new(),
            accent: "#7c5cff".into(),
            avatar_url: None,
            trust_level: trust,
            bsky_handle: None,
            nsfw_enabled: verticals.contains(&"nsfw"),
            created_at: chrono::Utc::now(),
            last_active_at: chrono::Utc::now(),
            role: "primary".into(),
            followers: None,
            followers_category: None,
            followers_pct: None,
            country: None,
            visitors: 0,
            visitors_7d: 0,
            visitors_prev: 0,
            clicks: 0,
            endorse: 0.0,
            attention: 0.0,
            recent: 0.0,
            tags: Vec::new(),
            verticals: verticals.iter().map(|v| v.to_string()).collect(),
        }
    }

    #[test]
    fn every_profile_is_listed_on_the_one_surface() {
        // Three cases that used to be told apart by a bool: a SFW primary with an adult
        // secondary, an adult primary, and a TL0 adult account. All three are members of one
        // directory now, which is the point of retiring the second surface.
        assert!(visible(&member(&["dev", "nsfw"], 2)));
        assert!(visible(&member(&["nsfw", "dev"], 3)));
        assert!(
            visible(&member(&["nsfw"], 0)),
            "trust gates nothing: a TL0 adult profile is listed like any other"
        );
        assert!(visible(&member(&["gaming"], 1)));
    }

    #[test]
    fn a_title_that_would_break_the_xml_is_escaped_in_the_document() {
        // The crate escapes; this test is that orbital's mapping actually goes through it. A display name with an
        // ampersand and an angle bracket is ordinary ("Tom & Jerry", "<3"), and an unescaped one makes the whole
        // feed unparseable while the server still answers 200.
        let mut m = member(&["gaming"], 1);
        m.handle = "tom".into();
        m.display_name = "Tom & Jerry <fan>".into();
        m.bio = "**bold** and <script>".into();
        let entries = feed_entries("https://example.test", &[m]);
        let body = commons_feed::rss2(&site_meta("https://example.test"), &entries);
        assert!(body.contains("Tom &amp; Jerry &lt;fan&gt;"), "title escaped: {body}");
        assert!(!body.contains("Tom & Jerry"), "the raw ampersand must not appear");
        assert!(body.contains("https://example.test/@tom"), "the item link is the profile");
    }

    #[test]
    fn rss_and_json_feed_describe_the_same_items() {
        // One model, two renderers: a member in one document has to be the same member in the other, or a reader
        // that switched format would see a different directory.
        let ms: Vec<MemberStat> = (0..3)
            .map(|i| {
                let mut m = member(&["gaming"], 1);
                m.handle = format!("h{i}");
                m
            })
            .collect();
        let entries = feed_entries("https://example.test", &ms);
        let rss = commons_feed::rss2(&site_meta("https://example.test"), &entries);
        let json = commons_feed::json_feed(&site_meta("https://example.test"), &entries);
        for i in 0..3 {
            assert!(rss.contains(&format!("/@h{i}")), "rss carries h{i}");
            assert!(json.contains(&format!("/@h{i}")), "json carries h{i}");
        }
    }
}
