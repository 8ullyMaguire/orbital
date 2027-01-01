//! Ranking, similarity and ring ordering. Pure functions over rows the store
//! hands back, so the maths is testable without a database.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use crate::overlap::cosine;
#[cfg(test)]
use crate::overlap::tag_relevance;
use chrono::{DateTime, Utc};
use uuid::Uuid;

use crate::models::MemberStat;

pub fn trust_mult(level: i16) -> f64 {
    match level {
        0 => 0.5,
        1 => 0.8,
        2 => 1.0,
        _ => 1.1,
    }
}

pub fn age_days(created: DateTime<Utc>, now: DateTime<Utc>) -> f64 {
    let secs = (now - created).num_seconds().max(0) as f64;
    secs / 86_400.0
}

/// Click velocity, normalised against the busiest member in the vertical,
/// with a logarithmic new-account boost and a trust damper.
///
/// A member with no visitors in the window scores 0 and is dropped by the
/// caller: a "rising" list padded with the unengaged is a recency list.
pub fn trending_score(visitors_7d: i64, max_7d: i64, age_days: f64, trust: i16) -> f64 {
    if visitors_7d <= 0 || max_7d <= 0 {
        return 0.0;
    }
    let velocity = visitors_7d as f64 / max_7d as f64;
    let boost = 1.0 + 0.15 / ((age_days + 2.0).log2());
    velocity * boost * trust_mult(trust)
}

/// The same weighted share, but a member's verticals count too.
///
/// A passive signal from browsing a category is stored as `v:<slug>`, and a member's tags never
/// contain that string — so matching only against tags made every vertical visit influence nothing.
/// A weight on `v:music` now means "show me people in music", which is what the visitor meant.
pub fn relevance(m: &MemberStat, weights: &[(String, f64)]) -> f64 {
    let total: f64 = weights.iter().map(|(_, w)| w.max(0.0)).sum();
    if total <= 0.0 {
        return 0.0;
    }
    let hit: f64 = weights
        .iter()
        .filter(|(k, w)| {
            if *w <= 0.0 {
                return false;
            }
            if let Some(slug) = k.strip_prefix("v:") {
                m.verticals.iter().any(|v| v == slug)
            } else {
                m.tags.iter().any(|t| t == k)
            }
        })
        .map(|(_, w)| *w)
        .sum();
    (hit / total).clamp(0.0, 1.0)
}

/// Half-life decay on a member's own last activity.
///
/// **Uncalled today, on purpose.** Its only caller was `similarity`, the sidebar blend D49 replaced with the
/// neighbourhood; nothing else in the ranking reads `last_active_at`, so an absent owner currently ranks exactly
/// like an active one with the same audience. This function is the seam the activity step (ROADMAP §4) will wire,
/// with the weight chosen by `orbital eval` — it is left here, with its test, rather than deleted and retyped.
pub fn recency(last_active: DateTime<Utc>, now: DateTime<Utc>) -> f64 {
    let days = (now - last_active).num_seconds().max(0) as f64 / 86_400.0;
    0.5f64.powf(days / 30.0)
}

pub fn vertical_match(candidate_primary: Option<&str>, context: Option<&str>) -> f64 {
    match (candidate_primary, context) {
        (Some(c), Some(ctx)) if c == ctx => 1.0,
        (_, None) => 0.0,
        (None, _) => 0.0,
        _ => 0.0,
    }
}

pub fn vertical_match_full(candidate_verticals: &[String], context: Option<&str>) -> f64 {
    let Some(ctx) = context else { return 0.0 };
    match candidate_verticals.first().map(|s| s.as_str()) {
        Some(primary) if primary == ctx => 1.0,
        _ => {
            if candidate_verticals.iter().any(|v| v == ctx) {
                0.5
            } else {
                0.0
            }
        }
    }
}

/// Top: 60% all-time attention, 40% "is this what the viewer asked for".
///
/// With no viewer weights the second term is absent and the ordering is exactly the click ranking
/// it has always been — the regression this function is tested against.
/// Which fame a surface ranks by (D42). `Top` reads the 90-day half-life; the monument tab reads the
/// lifetime total, and the two are different questions: "who is being read now" and "who has ever been".
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Recent,
    Lifetime,
}

pub fn rank_top(
    members: Vec<MemberStat>,
    weights: &[(String, f64)],
    lens: f64,
    attention: crate::attention::Config,
    window: Window,
) -> Vec<MemberStat> {
    // The no-floors case, and the only entry point that existed before D51. Kept as a call rather than a copy so
    // there is still exactly one arithmetic: a caller with no floors gets the ordering it always got.
    rank_top_floored(
        members,
        weights,
        lens,
        attention,
        window,
        &crate::floors::Floors::none(),
    )
}

/// `rank_top` with the reader's and the instance's floors applied (D51). The floor multiplies the finished score,
/// so it takes a share of a member's *standing* — everything the ranker weighed — rather than of one term, and the
/// caps keep it from ever becoming a filter.
pub fn rank_top_floored(
    members: Vec<MemberStat>,
    weights: &[(String, f64)],
    lens: f64,
    attention: crate::attention::Config,
    window: Window,
    floors: &crate::floors::Floors,
) -> Vec<MemberStat> {
    // The reader's dial, as a fraction of this surface's ceiling. 1.0 is the ordering the site has
    // always served (`x * 1.0 == x` exactly), 0.0 removes the lens term entirely.
    // `raw` with no lens is the arithmetic of every version before this one: visitors, then clicks, then
    // the older account. It is kept exactly, because that is what the identity gate compares against.
    // `damped` with no lens still has to obey its own window — a stranger's Top is a recent list, not a
    // lifetime visitor count — so it falls through to the scored path with no relevance term.
    let raw_mode_early = attention.mode == crate::attention::Mode::Raw;
    // The early return is the pre-lens arithmetic; a floor is a lens, so it must not take that path.
    if weights.is_empty() && raw_mode_early && floors.is_empty() {
        let mut members = members;
        members.sort_by(|a, b| {
            b.visitors
                .cmp(&a.visitors)
                .then_with(|| b.clicks.cmp(&a.clicks))
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
        return members;
    }
    // What a click is worth is a declaration (D41). `raw` reads the **raw count** and nothing else — the
    // corrected column is not even consulted, which is what makes it byte-for-byte the arithmetic this
    // function shipped before the declaration existed. `damped` reads the corrected column: an audience
    // counted once per session, credited by where each click was seen, and compressed by `alpha`.
    let raw_mode = attention.mode == crate::attention::Mode::Raw;
    let fame = |m: &MemberStat| match window {
        Window::Recent => m.recent,
        Window::Lifetime => m.attention,
    };
    // Two normalisations, one per column, because an exempt member (D47) is scored on the raw count against
    // the raw maximum and everybody else on the corrected column against its own. Mixing them under one
    // maximum would make an exemption change every other member's score, which is not what a list of names is
    // for.
    let max_raw = members
        .iter()
        .map(|m| m.clicks as f64)
        .fold(0.0f64, f64::max)
        .max(1.0);
    let max_fame = members.iter().map(fame).fold(0.0f64, f64::max).max(1.0);

    let mut scored: Vec<(f64, MemberStat)> = members
        .into_iter()
        .map(|m| {
            // The guardrail's property, in one place: a member is scored by one declaration or the other,
            // never by a mixture, and never by a number that is not in the table.
            let clicks = if raw_mode || attention.is_exempt(&m.handle) {
                m.clicks as f64 / max_raw
            } else {
                attention.share(fame(&m), max_fame)
            };
            let rel = if weights.is_empty() { 0.0 } else { relevance(&m, weights) };
            // Endorsements are a separate term, not a bigger `rel`: relevance saturates at 1.0 for a
            // member who holds every tag in the lens, so adding inside it did nothing for exactly
            // the members it was meant to reward. 0.4 x 0.2 is the same +0.08 the relevance term
            // would have given, and it cannot swamp clicks: 0.6 is six times its ceiling.
            let endorse = crate::governance::ENDORSE_BOOST * m.endorse.clamp(0.0, 1.0);
            let score = 0.6 * clicks + 0.4 * lens * rel + 0.4 * endorse;
            // The floor multiplies the finished score: every term the ranker weighed, not one of them.
            (floors.apply(&m, score).0, m)
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.handle.cmp(&b.1.handle))
    });
    scored.into_iter().map(|(_, m)| m).collect()
}

/// Momentum (D46): this week against the member's own trailing three-week baseline, smoothed so a member
/// with no history is not infinite and a member with a large flat audience is not zero. `+1` on both sides is
/// the whole smoothing: a new member with two visitors scores 3.0, a member with a hundred every week scores
/// 1.0, and neither number is rewritten to say so.
pub fn momentum(m: &MemberStat) -> f64 {
    let baseline = m.visitors_prev as f64 / 3.0;
    (m.visitors_7d as f64 + 1.0) / (baseline + 1.0)
}

/// The monument: who has ever been read, by lifetime clicks, with no lens and no decay. D39 exempts the
/// monument from the damping band because a monument is the point of a monument; the tab exists so that
/// amortising fame costs a member position, never reachability. Ties break by handle so two members with
/// the same record never swap places between two requests.
pub fn rank_monument(members: Vec<MemberStat>) -> Vec<MemberStat> {
    let mut members = members;
    members.sort_by(|a, b| {
        b.clicks
            .cmp(&a.clicks)
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.handle.cmp(&b.handle))
    });
    members
}

pub fn rank_trending(
    members: Vec<MemberStat>,
    now: DateTime<Utc>,
    weights: &[(String, f64)],
    lens: f64,
) -> Vec<MemberStat> {
    rank_trending_floored(members, now, weights, lens, &crate::floors::Floors::none())
}

/// `rank_trending` with the reader's floors (D51). A floor is a preference about a list, not about one ranker, so
/// every discovery surface takes it — a member the reader ranked away must not reappear higher on `Rising` or `New`.
pub fn rank_trending_floored(
    members: Vec<MemberStat>,
    now: DateTime<Utc>,
    weights: &[(String, f64)],
    lens: f64,
    floors: &crate::floors::Floors,
) -> Vec<MemberStat> {
    let max_7d = members.iter().map(|m| m.visitors_7d).max().unwrap_or(0);
    let mut scored: Vec<(f64, MemberStat)> = members
        .into_iter()
        .map(|m| {
            let s = if weights.is_empty() {
                trending_score(
                    m.visitors_7d,
                    max_7d,
                    age_days(m.created_at, now),
                    m.trust_level,
                )
            } else {
                let velocity = if max_7d > 0 {
                    0.5 * (m.visitors_7d as f64 / max_7d as f64)
                } else {
                    0.0
                };
                let boost = 0.1 * (1.0 + 0.15 / ((age_days(m.created_at, now) + 2.0).log2()));
                0.3 * lens * relevance(&m, weights) + velocity + boost + 0.1 * trust_mult(m.trust_level)
            };
            (floors.apply(&m, s).0, m)
        })
        .filter(|(s, _)| *s > 0.0)
        .collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().map(|(_, m)| m).collect()
}

/// New: recency first, but a fresh profile matching the viewer rises above one that does not.
pub fn rank_new(
    members: Vec<MemberStat>,
    now: DateTime<Utc>,
    weights: &[(String, f64)],
    lens: f64,
) -> Vec<MemberStat> {
    rank_new_floored(members, now, weights, lens, &crate::floors::Floors::none())
}

/// `rank_new` with the reader's floors (D51), for the same reason as `rank_trending_floored`.
pub fn rank_new_floored(
    members: Vec<MemberStat>,
    now: DateTime<Utc>,
    weights: &[(String, f64)],
    lens: f64,
    floors: &crate::floors::Floors,
) -> Vec<MemberStat> {
    if weights.is_empty() && floors.is_empty() {
        let mut members = members;
        members.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        return members;
    }
    let mut scored: Vec<(f64, MemberStat)> = members
        .into_iter()
        .map(|m| {
            let rec = 0.5f64.powf(age_days(m.created_at, now) / 14.0);
            let base = if weights.is_empty() {
                rec
            } else {
                0.7 * rec + 0.3 * lens * relevance(&m, weights)
            };
            (floors.apply(&m, base).0, m)
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| b.1.created_at.cmp(&a.1.created_at))
    });
    scored.into_iter().map(|(_, m)| m).collect()
}

/// Deterministic 0..1 from a string. Used for the ring's daily noise, so the
/// order is stable within a day and reshuffles on the next one.
pub fn hash01(s: &str) -> f64 {
    let mut h = DefaultHasher::new();
    s.hash(&mut h);
    (h.finish() % 10_000) as f64 / 10_000.0
}

/// Ring order: similarity to the hub owner plus noise. Nothing is permanently
/// first, and nothing is permanently last.
/// What a ring orders by (D74): its tag set and its verticals. The generic `ring` / `neighbours`
/// take anything that can answer these — a `MemberStat` on the vertical pages, and
/// `store::RingCandidate` on the profile page, which must not load statistics for everyone.
pub trait RingItem {
    fn ring_id(&self) -> Uuid;
    fn ring_handle(&self) -> &str;
    fn ring_name(&self) -> &str;
    fn ring_tags(&self) -> &[String];
    fn ring_verticals(&self) -> &[String];
}

impl RingItem for MemberStat {
    fn ring_id(&self) -> Uuid {
        self.id
    }
    fn ring_handle(&self) -> &str {
        &self.handle
    }
    fn ring_name(&self) -> &str {
        &self.display_name
    }
    fn ring_tags(&self) -> &[String] {
        &self.tags
    }
    fn ring_verticals(&self) -> &[String] {
        &self.verticals
    }
}

impl RingItem for crate::store::RingCandidate {
    fn ring_id(&self) -> Uuid {
        self.id
    }
    fn ring_handle(&self) -> &str {
        &self.handle
    }
    fn ring_name(&self) -> &str {
        &self.display_name
    }
    fn ring_tags(&self) -> &[String] {
        &self.tags
    }
    fn ring_verticals(&self) -> &[String] {
        &self.verticals
    }
}

pub fn ring<'a, T: RingItem>(
    members: &'a [T],
    owner_tags: &[String],
    owner_verticals: &[String],
    day: i64,
) -> Vec<&'a T> {
    let mut scored: Vec<(f64, &T)> = members
        .iter()
        .map(|m| {
            let affinity = 0.7 * cosine(m.ring_tags(), owner_tags)
                + 0.3 * vertical_match_full(m.ring_verticals(), owner_verticals.first().map(|s| s.as_str()));
            let noise = hash01(&format!("{}:{}", m.ring_id(), day)) * 0.35;
            (affinity + noise, m)
        })
        .collect();
    scored.sort_by(|a, b| {
        b.0.partial_cmp(&a.0)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.1.ring_handle().cmp(b.1.ring_handle()))
    });
    scored.into_iter().map(|(_, m)| m).collect()
}

/// The preference-aware ring step: where `next` goes for *this* viewer.
///
/// 0.6 what the viewer asked for, 0.3 continuity from where they are now, 0.1 novelty (an
/// unvisited member). With no weights it returns `None` and the caller falls back to ring order.
pub fn ring_next<'a>(
    members: &'a [MemberStat],
    current: Uuid,
    weights: &[(String, f64)],
    visited: &std::collections::HashSet<Uuid>,
    lens: f64,
) -> Option<&'a MemberStat> {
    if weights.is_empty() {
        return None;
    }
    let anchor = members.iter().find(|m| m.id == current)?;
    let best = members
        .iter()
        .filter(|m| m.id != current)
        .map(|m| {
            let novelty = if visited.contains(&m.id) { 0.0 } else { 1.0 };
            let score = 0.6 * lens * relevance(m, weights)
                + 0.3 * cosine(&m.tags, &anchor.tags)
                + 0.1 * novelty;
            (score, m)
        })
        .max_by(|a, b| {
            a.0.partial_cmp(&b.0)
                .unwrap_or(std::cmp::Ordering::Equal)
                // Deterministic tie-break: a ring that reshuffles on equal scores feels random.
                .then_with(|| b.1.handle.cmp(&a.1.handle))
        });
    best.map(|(_, m)| m)
}

pub fn neighbours<'a, T: RingItem>(
    ring: &[&'a T],
    id: Uuid,
) -> (Option<&'a T>, Option<&'a T>) {
    let Some(pos) = ring.iter().position(|m| m.ring_id() == id) else {
        return (None, None);
    };
    if ring.len() < 2 {
        return (None, None);
    }
    let prev = ring[(pos + ring.len() - 1) % ring.len()];
    let next = ring[(pos + 1) % ring.len()];
    (Some(prev), Some(next))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attention::Config;
    use chrono::{Duration, TimeZone};

    /// The dial's whole job: the lens term scales with it, and at 0.0 it is gone. Measured as the
    /// relative order of two members — one the lens favours, one the clicks favour — because who is
    /// first overall depends on a third member who sets the normalisation.
    #[test]
    fn the_lens_term_scales_with_the_dial_and_zero_means_no_lens() {
        let mut tagged = member("tagged", 100, 200, 1, &["rust"]);
        tagged.clicks = 1;
        tagged.attention = 1 as f64;
        let mut popular = member("popular", 1000, 200, 1, &["gardening"]);
        popular.clicks = 6;
        popular.attention = 6 as f64;
        let mut loud = member("loud", 5000, 200, 1, &["music"]);
        loud.clicks = 10;
        loud.attention = 10 as f64;
        let members = vec![popular.clone(), tagged.clone(), loud];
        let weights = vec![("rust".to_string(), 1.0)];
        let position = |order: &[MemberStat], handle: &str| {
            order
                .iter()
                .position(|m| m.handle == handle)
                .unwrap_or_else(|| panic!("{handle} must be in the order"))
        };

        let full = rank_top(members.clone(), &weights, 1.0, Config::raw(), Window::Lifetime);
        assert!(
            position(&full, "tagged") < position(&full, "popular"),
            "a full lens lifts the tag-matched member over the one with six times the clicks: {:?}",
            full.iter().map(|m| &m.handle).collect::<Vec<_>>()
        );

        let none = rank_top(members.clone(), &weights, 0.0, Config::raw(), Window::Lifetime);
        assert!(
            position(&none, "popular") < position(&none, "tagged"),
            "no lens means the clicks order, and the tag match stops counting"
        );
        assert_eq!(
            none.iter().map(|m| m.handle.clone()).collect::<Vec<_>>(),
            rank_top(members, &[], 1.0, Config::raw(), Window::Lifetime)
                .iter()
                .map(|m| m.handle.clone())
                .collect::<Vec<_>>(),
            "a zero dial must be the unpersonalised order, not an approximation of it"
        );
    }

    #[test]
    fn the_ring_step_also_honours_the_dial() {
        let mut anchor_member = member("anchor", 10, 100, 1, &["rust"]);
        anchor_member.clicks = 1;
        anchor_member.attention = 1 as f64;
        let mut attuned = member("attuned", 10, 100, 1, &["rust"]);
        attuned.clicks = 1;
        attuned.attention = 1 as f64;
        let mut neighbour = member("neighbour", 10, 100, 1, &["rust", "compilers"]);
        neighbour.clicks = 1;
        neighbour.attention = 1 as f64;
        let mut stranger = member("stranger", 10, 100, 1, &["gardening"]);
        stranger.clicks = 1;
        stranger.attention = 1 as f64;
        let members = vec![
            anchor_member.clone(),
            attuned.clone(),
            neighbour.clone(),
            stranger.clone(),
        ];
        let weights = vec![("rust".to_string(), 1.0)];
        let visited = std::collections::HashSet::new();

        let full = ring_next(&members, anchor_member.id, &weights, &visited, 1.0)
            .map(|m| m.handle.clone());
        assert_eq!(full.as_deref(), Some("attuned"), "a lens-led ring follows the tags");

        let none = ring_next(&members, anchor_member.id, &weights, &visited, 0.0)
            .map(|m| m.handle.clone());
        assert!(
            none.is_some(),
            "with no lens the ring still walks — it just stops pretending to know the reader"
        );
    }


    fn member(handle: &str, visitors_7d: i64, age: i64, trust: i16, tags: &[&str]) -> MemberStat {
        let now = Utc::now();
        MemberStat {
            id: Uuid::new_v4(),
            handle: handle.to_string(),
            display_name: handle.to_string(),
            bio: String::new(),
            accent: "#000000".into(),
            avatar_url: None,
            trust_level: trust,
            bsky_handle: None,
            nsfw_enabled: false,
            created_at: now - Duration::days(age),
            last_active_at: now - Duration::days(1),
            role: "primary".into(),
            followers: None,
            followers_category: None,
            followers_pct: None,
            country: None,
            visitors: visitors_7d,
            visitors_7d,
            visitors_prev: 0,
            clicks: visitors_7d,
            tags: tags.iter().map(|s| s.to_string()).collect(),
            verticals: vec!["dev".into()],
            endorse: 0.0,
            attention: visitors_7d as f64,
            recent: visitors_7d as f64,
        }
    }

    #[test]
    fn a_person_with_no_visitors_does_not_rise() {
        let now = Utc::now();
        let out = rank_trending(
            vec![member("quiet", 0, 2, 2, &[]), member("loud", 9, 400, 2, &[])],
            now,
            &[],
            1.0,
        );
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].handle, "loud");
    }

    #[test]
    fn trending_is_empty_when_nobody_has_traffic() {
        let now = Utc::now();
        let out = rank_trending(vec![member("a", 0, 1, 0, &[])], now, &[], 1.0);
        assert!(out.is_empty(), "a zero-traffic vertical must hide the tab");
    }

    #[test]
    fn newer_accounts_get_a_bigger_boost_than_old_ones() {
        let new = trending_score(5, 10, 1.0, 2);
        let old = trending_score(5, 10, 400.0, 2);
        assert!(new > old, "{new} should beat {old}");
        // It stays modest: the boost is 1.0..1.15 of the velocity term, so it
        // can reorder near-ties but never rewrite the leaderboard.
        let ratio = new / old;
        assert!(ratio > 1.0 && ratio < 1.10, "boost ratio {ratio}");
    }

    #[test]
    fn trust_dampens_but_does_not_erase() {
        assert!(trending_score(5, 10, 100.0, 0) < trending_score(5, 10, 100.0, 3));
        assert!(trending_score(5, 10, 100.0, 0) > 0.0);
    }

    #[test]
    fn set_overlap_matches_the_adapter() {
        let a = vec!["rust".to_string(), "cli".to_string()];
        let b = vec!["rust".to_string(), "cli".to_string()];
        assert!((cosine(&a, &b) - 1.0).abs() < 1e-9);
        let c = vec!["rust".to_string()];
        assert!((cosine(&a, &c) - 0.7071).abs() < 1e-3);
        assert_eq!(cosine(&a, &[]), 0.0);
    }

    #[test]
    fn vertical_match_rewards_primary_then_secondary() {
        assert_eq!(vertical_match_full(&["dev".into()], Some("dev")), 1.0);
        assert_eq!(
            vertical_match_full(&["dev".into(), "art".into()], Some("art")),
            0.5
        );
        assert_eq!(vertical_match_full(&["dev".into()], Some("art")), 0.0);
        assert_eq!(vertical_match_full(&["dev".into()], None), 0.0);
    }

    #[test]
    fn the_ring_is_stable_within_a_day_and_moves_between_days() {
        let members: Vec<MemberStat> = (0..6)
            .map(|i| member(&format!("m{i}"), 0, 10, 1, &["x"]))
            .collect();
        let tags = vec!["x".to_string()];
        let day1 = ring(&members, &tags, &["dev".to_string()], 20_000);
        let day1b = ring(&members, &tags, &["dev".to_string()], 20_000);
        let day2 = ring(&members, &tags, &["dev".to_string()], 20_001);
        let a: Vec<_> = day1.iter().map(|m| m.handle.clone()).collect();
        let b: Vec<_> = day1b.iter().map(|m| m.handle.clone()).collect();
        let c: Vec<_> = day2.iter().map(|m| m.handle.clone()).collect();
        assert_eq!(a, b);
        assert_ne!(a, c, "the noise must actually move day to day");
        assert_eq!(a.len(), 6);
    }

    #[test]
    fn neighbours_wrap_around() {
        let members: Vec<MemberStat> = (0..3).map(|i| member(&format!("m{i}"), 0, 1, 0, &[])).collect();
        let order = ring(&members, &[], &[], 1);
        let (prev, next) = neighbours(&order, order[0].id);
        assert_eq!(prev.unwrap().id, order[2].id);
        assert_eq!(next.unwrap().id, order[1].id);
        let (prev, next) = neighbours(&order, Uuid::new_v4());
        assert!(prev.is_none() && next.is_none());
    }

    #[test]
    fn recency_halves_each_month() {
        let now = Utc.with_ymd_and_hms(2026, 1, 31, 0, 0, 0).unwrap();
        let thirty = now - Duration::days(30);
        assert!((recency(thirty, now) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn relevance_ignores_absent_tags_and_is_zero_without_evidence() {
        // M73-04 moved tag_relevance onto polaris-affinity's weighted mean of EVIDENCE. A tag the
        // member does not hold is absent evidence, not zero evidence: it drops out of both the
        // numerator and the denominator. The old assertion here (0.5 for one held/one absent equal
        // weight) described the previous arithmetic and was stale after that adoption.
        let tags = vec!["chiptune".to_string(), "godot".to_string()];
        assert_eq!(tag_relevance(&tags, &[]), 0.0, "no weights, no opinion");
        assert_eq!(
            tag_relevance(&tags, &[("chiptune".into(), 1.0)]),
            1.0,
            "one asked-for tag, present"
        );
        assert_eq!(
            tag_relevance(&tags, &[("jazz".into(), 1.0)]),
            0.0,
            "asked for something they do not have"
        );
        // The absent half contributes nothing, so the held half is the whole answer.
        assert_eq!(
            tag_relevance(&tags, &[("chiptune".into(), 0.5), ("jazz".into(), 0.5)]),
            1.0,
            "absent evidence is excluded, not scored as zero"
        );
        // Every present component carries value 1.0, so the weighted mean stays at 1.0 however the
        // declared weights are split. The M73-04 adapter uses weight only to decide whether a tag
        // counts as evidence; preserving magnitude would be a separate product decision.
        let both = vec!["chiptune".to_string(), "jazz".to_string()];
        assert_eq!(
            tag_relevance(&both, &[("chiptune".into(), 0.25), ("jazz".into(), 0.75)]),
            1.0,
            "declared weights gate presence, not magnitude"
        );
    }

    #[test]
    fn the_tuner_lifts_a_matching_member_above_a_busier_one() {
        // Clicks are 60% of the score, so the lens wins only where the attention gap is close —
        // which is the honest claim. A member with a tenth of the clicks is still tenth.
        let mut a = member("matching", 1, 40, 2, &["chiptune"]);
        a.clicks = 70;
        a.attention = 70 as f64;
        let mut b = member("busier", 1, 40, 2, &["podcast"]);
        b.clicks = 100;
        b.attention = 100 as f64;
        let weights = vec![("chiptune".to_string(), 1.0)];

        let plain = rank_top(vec![a.clone(), b.clone()], &[], 1.0, Config::raw(), Window::Lifetime);
        assert_eq!(plain[0].handle, "busier", "clicks decide without a lens");

        let tuned = rank_top(vec![a.clone(), b.clone()], &weights, 1.0, Config::raw(), Window::Lifetime);
        assert_eq!(tuned[0].handle, "matching", "a full weight on a held tag flips a narrow lead");

        // ...and it cannot flip a wide one.
        let mut far = member("quiet", 1, 40, 2, &["chiptune"]);
        far.clicks = 1;
        far.attention = 1 as f64;
        let mut loud = member("loud", 1, 40, 2, &["podcast"]);
        loud.clicks = 100;
        loud.attention = 100 as f64;
        let tuned = rank_top(vec![far, loud], &weights, 1.0, Config::raw(), Window::Lifetime);
        assert_eq!(tuned[0].handle, "loud", "relevance is 40%, not a veto");
    }

    #[test]
    fn no_weights_reproduces_the_old_ordering_exactly() {
        // visitors, then clicks, then the older account: `c` is older than `a`, both have 5 clicks.
        let mut a = member("a", 10, 1, 2, &["x"]);
        a.clicks = 5;
        a.attention = 5 as f64;
        let mut b = member("b", 10, 5, 2, &["x"]);
        b.clicks = 90;
        b.attention = 90 as f64;
        let mut c = member("c", 10, 9, 2, &["x"]);
        c.clicks = 5;
        c.attention = 5 as f64;
        let order = rank_top(vec![a, b, c], &[], 1.0, Config::raw(), Window::Lifetime);
        assert_eq!(
            order.iter().map(|m| m.handle.as_str()).collect::<Vec<_>>(),
            vec!["b", "c", "a"],
            "clicks first, then the older account, as before"
        );
    }

    #[test]
    fn an_endorsed_tag_is_worth_a_little_more() {
        // Same clicks, so the relevance term decides; the handles are ordered so that a tie would
        // go to `aaa`. Three endorsements (endorse = 1.0) must be enough to flip it, and the cap
        // means they cannot flip much more than that.
        let mut plain = member("aaa", 1, 40, 2, &["chiptune"]);
        plain.clicks = 70;
        plain.attention = 70 as f64;
        let mut liked = member("zzz", 1, 40, 2, &["chiptune"]);
        liked.clicks = 70;
        liked.attention = 70 as f64;
        liked.endorse = 1.0;
        let weights = vec![("chiptune".to_string(), 1.0)];
        // Both hold the tag, so relevance is saturated for both: the endorsement is the only
        // difference, which is exactly the case the additive term exists for.

        let order = rank_top(vec![plain.clone(), liked.clone()], &weights, 1.0, Config::raw(), Window::Lifetime);
        assert_eq!(order[0].handle, "zzz", "an endorsed tag lifts its member");

        // Without the endorsement the same pair falls back to the tie-break.
        let mut liked_plain = liked.clone();
        liked_plain.endorse = 0.0;
        let order = rank_top(vec![plain, liked_plain], &weights, 1.0, Config::raw(), Window::Lifetime);
        assert_eq!(order[0].handle, "aaa", "no endorsement, no lift");
    }

    #[test]
    fn a_vertical_weight_matches_members_of_that_vertical() {
        // A passive signal from browsing /v/music is stored as `v:music`, and a member's tags never
        // contain that string - so matching only tags made every vertical visit influence nothing.
        let mut dev = member("dever", 0, 5, 2, &["rust"]);
        dev.verticals = vec!["dev".into()];
        let mut muso = member("muso", 0, 5, 2, &["chiptune"]);
        muso.verticals = vec!["music".into()];
        let weights = vec![("v:music".to_string(), 1.0)];

        assert_eq!(relevance(&dev, &weights), 0.0);
        assert_eq!(relevance(&muso, &weights), 1.0);
        let order = rank_top(vec![dev, muso], &weights, 1.0, Config::raw(), Window::Lifetime);
        assert_eq!(order[0].handle, "muso");
    }

    #[test]
    fn the_ring_step_prefers_what_the_viewer_asked_for() {
        let start = member("start", 0, 40, 2, &["chiptune"]);
        let podcast = member("podcast-person", 0, 40, 2, &["podcast"]);
        let chiptune = member("chiptune-person", 0, 40, 2, &["chiptune"]);
        let all = vec![start.clone(), podcast.clone(), chiptune.clone()];

        // No weights: no opinion, and the caller keeps its ring order.
        assert!(ring_next(&all, start.id, &[], &Default::default(), 1.0).is_none());

        let next = ring_next(
            &all,
            start.id,
            &[("chiptune".to_string(), 1.0)],
            &Default::default(),
            1.0,
        )
        .expect("a personalised step");
        assert_eq!(next.handle, "chiptune-person");
    }
}
