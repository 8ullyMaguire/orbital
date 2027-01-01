//! The yearly creator awards: the pages, the ballot builder and the one write (D64, D66).
//!
//! The ballot is a hand of ten candidates dealt at random from the category (D66), never a search:
//! with tens of thousands of entries a search box would only ever find whoever the reader already
//! had in mind, and the pop lists in front of it would make traffic decide the shortlist. A voter
//! ranks at least two of the ten; the seed fixes the hand per (year, category, voter, deal), so a
//! reload deals the same ten and the POST recomputes the hand the voter saw.
//!
//! The ballot builder is JavaScript-free: every "Add" and "Remove" is a link whose `p` parameter is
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

pub fn router() -> Router<AppState> {
    Router::new()
        .route("/awards", get(index))
        .route("/awards/{year}", get(year_page))
        .route("/awards/{year}/{category}", get(category_page).post(cast))
}

#[derive(Deserialize)]
pub struct AwardQuery {
    #[serde(default)]
    pub p: String,
    /// Which hand of ten: 1 is the hand a first visit deals.
    #[serde(default)]
    pub d: Option<i64>,
    #[serde(default)]
    pub cast: Option<String>,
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

/// The ballot-building link: `/awards/{year}/{category}?d=<deal>&p=<ordered slugs>`.
fn award_href(year: i32, category: &str, deal: i64, p: &str) -> String {
    format!("/awards/{year}/{category}?d={deal}&p={}", urlencode(p))
}

/// The hand's deal number, clamped: a voter may reshuffle a bounded number of times.
fn deal_of(d: Option<i64>) -> i64 {
    d.unwrap_or(1).clamp(1, crate::awards::MAX_DEAL)
}

/// The identity a hand is dealt to — the same key the one-ballot rule uses.
fn voter_key(user: Option<&User>, vid: &str) -> String {
    match user {
        Some(u) => format!("u:{}", u.id),
        None => format!("v:{}", crate::prefs::visitor_hash(vid)),
    }
}

pub async fn year_page(
    State(st): State<AppState>,
    ctx: Ctx,
    PageUser(user): PageUser,
    Path(year): Path<i32>,
) -> PageResult<AwardsTemplate> {
    if !(2000..=2999).contains(&year) {
        return Err(PageError(AppError::NotFound));
    }
    let now = Utc::now();
    let verticals = store::populated_verticals(&st.pool, true).await?;
    let categories = store::award_categories(&st.pool, year).await?;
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
    // One surface (D9): the adult category is a category like any other, not a wall. The category
    // must exist and have two eligible candidates — the listing query the year page used.
    let Some(cat) = store::award_categories(&st.pool, year)
        .await?
        .into_iter()
        .find(|c| c.slug == category)
    else {
        return Err(PageError(AppError::NotFound));
    };

    let f = flags(year, now);
    let w = crate::awards::window(year);

    let deal = deal_of(query.d);
    let key = voter_key(user.as_ref(), &vid);
    let seed = crate::awards::hand_seed(year, &category, &key, deal);
    let hand = store::award_hand(&st.pool, &category, &seed, crate::awards::HAND_SIZE as i64).await?;

    // The pick list the voter is building, restricted to the hand dealt: a slug that is not on this
    // hand is dropped, so the page cannot show or submit a candidate the POST would refuse.
    let wanted: Vec<String> = query
        .p
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    let mut picked: Vec<crate::awards::Candidate> = Vec::new();
    for slug in &wanted {
        if picked.len() >= crate::awards::MAX_RANKED {
            break;
        }
        if picked.iter().any(|c| &c.slug == slug) {
            continue;
        }
        if let Some(c) = hand.iter().find(|c| &c.slug == slug) {
            picked.push(c.clone());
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
                href: award_href(year, &category, deal, &rest.join(",")),
            }
        })
        .collect();

    let hand_links: Vec<BallotLink> = hand
        .iter()
        .filter(|c| !picked.iter().any(|p| p.slug == c.slug))
        .map(|c| {
            let next = if p_csv.is_empty() { c.slug.clone() } else { format!("{p_csv},{}", c.slug) };
            BallotLink { title: c.title.clone(), href: award_href(year, &category, deal, &next) }
        })
        .collect();
    let next_href = if deal < crate::awards::MAX_DEAL {
        format!("/awards/{year}/{category}?d={}", deal + 1)
    } else {
        String::new()
    };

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
        deal,
        hand: hand_links,
        next_href,
        standings,
    })
}

#[derive(Deserialize)]
pub struct BallotForm {
    #[serde(default)]
    pub ranking: String,
    /// The deal the voter was looking at; the hand is recomputed from it, never taken on trust.
    #[serde(default)]
    pub deal: Option<i64>,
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
    let categories = store::award_categories(&st.pool, year).await?;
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
    // The ballot must be drawn from the hand this voter was dealt (D66): the hand is recomputed
    // from the same seed the page used, so a crafted POST cannot vote for anyone it likes and a
    // voter cannot wait for a favourite — the ten were random, the ordering is theirs.
    let deal = deal_of(form.deal);
    let key = voter_key(user.as_ref(), &vid);
    let seed = crate::awards::hand_seed(year, &category, &key, deal);
    let hand = store::award_hand(&st.pool, &category, &seed, crate::awards::HAND_SIZE as i64).await?;
    let hand_slugs: Vec<String> = hand.iter().map(|c| c.slug.clone()).collect();
    crate::awards::validate_ranking(&slugs, &hand_slugs)
        .map_err(|e| PageError(AppError::Validation(e.message().to_string())))?;
    let resolved = store::resolve_ballot(&st.pool, &category, &slugs).await?;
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
