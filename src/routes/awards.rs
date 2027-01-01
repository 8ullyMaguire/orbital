//! The yearly creator awards: the pages, the ballot builder and the one write (D64).
//!
//! A ballot is built without JavaScript: every "Add" and "Remove" is a link whose `p` parameter is
//! the ordered comma-separated list so far, and the final submit is a form POST of that same list.
//! One parameter instead of a repeated key because `serde_urlencoded` cannot deserialize a
//! repeated key into a `Vec`.

use axum::extract::{Form, Path, Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::get;
use axum::Router;
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use crate::auth::{Ctx, MaybeUser, PageUser, VisitorId};
use crate::contribution::{self, ClientKey};
use crate::error::{AppError, PageError, PageResult};
use crate::models::User;
use crate::render::*;
use crate::routes::public::layout_for;
use crate::store;
use crate::AppState;

pub const ACTION_VOTE: &str = "award.vote";
const CANDIDATES_SHOWN: i64 = 50;

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/awards", get(index))
        .route("/awards/{year}", get(year_page))
        .route("/awards/{year}/{category}", get(category_page).post(cast))
}

#[derive(Deserialize)]
pub struct AwardQuery {
    #[serde(default)]
    pub q: String,
    #[serde(default)]
    pub p: String,
    #[serde(default)]
    pub cast: Option<String>,
    #[serde(default)]
    pub adult: Option<String>,
}

/// The awards open on the cycle in progress (or just closed); `/awards` is that year.
pub async fn index() -> Redirect {
    Redirect::to(&format!("/awards/{}", crate::awards::default_year(Utc::now())))
}

fn layout_at(ctx: &Ctx, verticals: &[crate::models::VerticalRow], me: Option<&User>) -> Layout {
    layout_for(ctx, verticals, me)
}

/// The four phase flags the templates switch on, from the year's own window.
struct Flags {
    open: bool,
    upcoming: bool,
    counting: bool,
    published: bool,
}

fn flags(year: i32, now: chrono::DateTime<Utc>) -> Flags {
    use crate::awards::Phase;
    match crate::awards::phase(year, now) {
        Phase::Open => Flags { open: true, upcoming: false, counting: false, published: false },
        Phase::Upcoming => Flags { open: false, upcoming: true, counting: false, published: false },
        Phase::Counting => Flags { open: false, upcoming: false, counting: true, published: false },
        Phase::Published => Flags { open: false, upcoming: false, counting: false, published: true },
    }
}

/// `2027-12-31 23:59 UTC` — language-neutral on purpose, so one date reads the same in both
/// languages without a month-name table.
fn stamp(t: Option<chrono::DateTime<Utc>>) -> String {
    t.map(|t| t.format("%Y-%m-%d %H:%M UTC").to_string()).unwrap_or_default()
}

/// The ballot-building link: `/awards/{year}/{category}?p=<ordered slugs>&q=<search>`.
fn award_href(year: i32, category: &str, q: &str, p: &str) -> String {
    let mut href = format!("/awards/{year}/{category}?p={}", urlencode(p));
    if !q.is_empty() {
        href.push_str(&format!("&q={}", urlencode(q)));
    }
    href
}

pub async fn year_page(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    Path(year): Path<i32>,
    Query(query): Query<AwardQuery>,
) -> PageResult<AwardsTemplate> {
    if !(2000..=2999).contains(&year) {
        return Err(PageError(AppError::NotFound));
    }
    let now = Utc::now();
    let verticals = store::populated_verticals(&st.pool, true).await?;
    let include_nsfw = query.adult.as_deref() == Some("1");
    let categories = store::award_categories(&st.pool, year, include_nsfw).await?;
    let years = store::award_years(&st.pool, crate::awards::default_year(now)).await?;
    let f = flags(year, now);
    let w = crate::awards::window(year);
    Ok(AwardsTemplate {
        layout: layout_at(&ctx, &verticals, user.as_ref()),
        year,
        open: f.open,
        upcoming: f.upcoming,
        counting: f.counting,
        published: f.published,
        opens: stamp(w.map(|w| w.opens_at)),
        closes: stamp(w.map(|w| w.closes_at)),
        publishes: stamp(w.map(|w| w.published_at)),
        categories,
        years,
    })
}

pub async fn category_page(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    VisitorId(vid): VisitorId,
    Path((year, category)): Path<(i32, String)>,
    Query(query): Query<AwardQuery>,
) -> PageResult<AwardCategoryTemplate> {
    if !(2000..=2999).contains(&year) {
        return Err(PageError(AppError::NotFound));
    }
    let now = Utc::now();
    let verticals = store::populated_verticals(&st.pool, true).await?;
    let include_nsfw = query.adult.as_deref() == Some("1");
    // The category must exist, have two eligible candidates and (unless adult is opted in) not be
    // an adult category — the listing query is the same one the year page used.
    let Some(cat) = store::award_categories(&st.pool, year, include_nsfw)
        .await?
        .into_iter()
        .find(|c| c.slug == category)
    else {
        return Err(PageError(AppError::NotFound));
    };

    let f = flags(year, now);
    let w = crate::awards::window(year);

    // The pick list the voter is building. Every slug is re-resolved on every render: a slug that
    // is not (or no longer) eligible is dropped, so the page cannot show or submit a candidate the
    // POST would refuse.
    let wanted: Vec<String> = query
        .p
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let resolved = if wanted.is_empty() {
        Vec::new()
    } else {
        store::resolve_ballot(&st.pool, &category, &wanted).await?
    };
    let mut picked: Vec<crate::awards::Candidate> = Vec::new();
    for slug in &wanted {
        if picked.len() >= crate::awards::MAX_RANKED {
            break;
        }
        if picked.iter().any(|c| &c.slug == slug) {
            continue;
        }
        if let Some((_, title, _)) = resolved.iter().find(|(s, _, _)| s == slug) {
            picked.push(crate::awards::Candidate { slug: slug.clone(), title: title.clone() });
        }
    }
    let p_csv = picked.iter().map(|c| c.slug.as_str()).collect::<Vec<_>>().join(",");

    let picked_links: Vec<BallotLink> = picked
        .iter()
        .map(|c| {
            let rest: Vec<&str> = picked
                .iter()
                .filter(|o| o.slug != c.slug)
                .map(|o| o.slug.as_str())
                .collect();
            BallotLink {
                title: c.title.clone(),
                href: award_href(year, &category, &query.q, &rest.join(",")),
            }
        })
        .collect();

    let candidates: Vec<BallotLink> =
        store::ballot_candidates(&st.pool, &category, &query.q, CANDIDATES_SHOWN)
            .await?
            .into_iter()
            .filter(|c| !picked.iter().any(|p| p.slug == c.slug))
            .map(|c| {
                let next = if p_csv.is_empty() {
                    c.slug.clone()
                } else {
                    format!("{p_csv},{}", c.slug)
                };
                BallotLink { title: c.title, href: award_href(year, &category, &query.q, &next) }
            })
            .collect();

    let visitor_hash = crate::prefs::visitor_hash(&vid);
    let (voter_id, voter_hash) = match user.as_ref() {
        Some(u) => (Some(u.id), None),
        None => (None, Some(visitor_hash.as_str())),
    };
    let voted = store::has_award_ballot(&st.pool, year, &category, voter_id, voter_hash).await?;

    // The tally is published only once the window's publish instant has passed (D64): live
    // standings while ballots are still arriving would turn the award into a bandwagon, which is
    // the "most popular" reading this feature exists not to be.
    let standings = if f.published {
        store::award_ranking(&st.pool, year, &category).await?
    } else {
        Vec::new()
    };

    Ok(AwardCategoryTemplate {
        layout: layout_at(&ctx, &verticals, user.as_ref()),
        year,
        category_slug: category,
        category_label: cat.label,
        open: f.open,
        upcoming: f.upcoming,
        counting: f.counting,
        published: f.published,
        opens: stamp(w.map(|w| w.opens_at)),
        closes: stamp(w.map(|w| w.closes_at)),
        publishes: stamp(w.map(|w| w.published_at)),
        ballots: cat.ballots,
        voted,
        cast_ok: query.cast.as_deref() == Some("1"),
        picked: picked_links,
        p_csv,
        q: query.q,
        candidates,
        standings,
    })
}

#[derive(Deserialize)]
pub struct BallotForm {
    #[serde(default)]
    pub ranking: String,
}

/// Guard, bucket, validate, write — in that order, and the write is the unique index's answer,
/// never a SELECT-then-INSERT.
pub async fn cast(
    State(st): State<AppState>,
    MaybeUser(user): MaybeUser,
    VisitorId(vid): VisitorId,
    ClientKey(client): ClientKey,
    Path((year, category)): Path<(i32, String)>,
    Form(form): Form<BallotForm>,
) -> Result<Response, PageError> {
    let now = Utc::now();
    if !crate::awards::can_vote(year, now) {
        let open_year = crate::awards::default_year(now);
        return Err(PageError(AppError::Conflict(format!(
            "ballots for {year} are not open; check /awards (now {open_year})"
        ))));
    }
    let categories = store::award_categories(&st.pool, year, true).await?;
    if !categories.iter().any(|c| c.slug == category) {
        return Err(PageError(AppError::NotFound));
    }

    contribution::gate(&st, user.as_ref(), ACTION_VOTE).map_err(|e| PageError(e.0))?;
    st.cfg
        .contribution
        .check(&client, contribution::CLASS_AWARD, std::time::Instant::now())
        .map_err(|secs| PageError(AppError::RateLimited(secs)))?;

    let slugs: Vec<String> = form
        .ranking
        .split(',')
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    let resolved = store::resolve_ballot(&st.pool, &category, &slugs).await?;
    let eligible: Vec<String> = resolved.iter().map(|(s, _, _)| s.clone()).collect();
    crate::awards::validate_ranking(&slugs, &eligible)
        .map_err(|e| PageError(AppError::Validation(e.message().to_string())))?;
    let ranking: Vec<Uuid> = crate::awards::ordered_ids(&slugs, &resolved);

    let visitor_hash = crate::prefs::visitor_hash(&vid);
    let (voter_id, voter_hash) = match user.as_ref() {
        Some(u) => (Some(u.id), None),
        None => (None, Some(visitor_hash.as_str())),
    };
    let inserted =
        store::cast_award_ballot(&st.pool, year, &category, voter_id, voter_hash, &ranking).await?;

    let subject = format!("{year}:{category}");
    let entry = |decision: &'static str,
                 reason: &'static str,
                 after: Option<serde_json::Value>| contribution::Entry {
        action: ACTION_VOTE,
        decision,
        actor: user.as_ref(),
        actor_handle: user.as_ref().map(|u| u.handle.as_str()),
        visitor_hash: voter_hash,
        subject_type: Some("award"),
        subject_id: Some(&subject),
        before: None,
        after,
        reason,
        gate: contribution::gate_mode(&st, ACTION_VOTE),
        client_hash: Some(client.as_str()),
        request_id: None,
    };

    match inserted {
        None => {
            let _ = contribution::record(&st.pool, entry("refused", "already voted", None)).await;
            Err(PageError(AppError::Conflict(format!(
                "already voted in {category} for {year}"
            ))))
        }
        Some(id) => {
            let _ = contribution::record(
                &st.pool,
                entry(
                    "applied",
                    "",
                    Some(serde_json::json!({"ballot_id": id, "ranked": ranking.len()})),
                ),
            )
            .await;
            Ok(Redirect::to(&format!("/awards/{year}/{category}?cast=1")).into_response())
        }
    }
}
