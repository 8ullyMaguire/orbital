//! The yearly creator awards (D64): ranked ballots, truncated Borda, no traffic signal.
//!
//! A ballot is an ordered list of 2..=10 eligible candidates for ONE category in ONE award year.
//! Scoring is truncated Borda: on a ballot of length L the candidate at 1-based position p scores
//! L + 1 - p, so everything a voter ranked beats everything they left unranked and the last ranked
//! candidate still scores 1. Nothing in this module (or in any query the awards routes call) reads
//! a click, a visit or an impression: the award is a statement by voters, and the site's
//! most-popular surfaces already exist as a different noun.
//!
//! The cycle is data, not a switch: `window(year)` says when that year's ballots open, when they
//! close and when the ranking is published. The default is vote 1-31 December, publish 1 January.

use chrono::{DateTime, Datelike, TimeZone, Utc};
use uuid::Uuid;

pub const MIN_RANKED: usize = 2;
pub const MAX_RANKED: usize = 10;
pub const FIRST_AWARD_YEAR: i32 = 2026;
pub const LAST_AWARD_YEAR: i32 = 2999;

/// The ONE eligibility rule for a ballot (D64). `e` is the `entities` alias in every query that
/// asks who is on a ballot: the category count, the candidate search and the POST's slug
/// resolution all interpolate this string, so the rule cannot disagree with itself.
///
/// Today: every visible person entity in the category. The owner's later rule is "only entities
/// with a claimed subject": prepend
/// `EXISTS (SELECT 1 FROM entity_people ep JOIN users u ON u.id = ep.user_id
///          WHERE ep.entity_id = e.id AND ep.role = 'subject' AND u.claimed_at IS NOT NULL) AND `
/// here, and add the claim rows to the fixtures in `tests/awards.rs`.
pub const ELIGIBILITY: &str = "e.kind = 'person' AND e.hidden = false AND e.merged_into IS NULL";

/// One candidate as the ballot page needs it.
#[derive(Debug, Clone, PartialEq, Eq, sqlx::FromRow)]
pub struct Candidate {
    pub slug: String,
    pub title: String,
}

/// How many candidates one ballot deals a voter: the longest ranking a ballot may carry, so a
/// voter can rank the whole hand.
pub const HAND_SIZE: usize = MAX_RANKED;

/// How many hands a voter may turn over. A reshuffle is a fresh random draw; the cap keeps one
/// voter to a bounded number of looks at a category that holds tens of thousands of candidates.
pub const MAX_DEAL: i64 = 10;

/// A hand's seed: fixed per (year, category, voter, deal), so a page reload deals the same ten and
/// the POST recomputes the hand the voter saw. The voter key is the account id or the visitor
/// hash — the same identity the one-ballot rule uses.
pub fn hand_seed(year: i32, category: &str, voter_key: &str, deal: i64) -> String {
    format!("{year}:{category}:{voter_key}:{deal}")
}

/// One row of a tally. `rank` is the competition rank: equal points share it (1, 1, 3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Standing {
    pub slug: String,
    pub title: String,
    pub points: i64,
    pub firsts: i64,
    pub ranked_on: i64,
    pub rank: i64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BallotError {
    TooFew,
    TooMany,
    Duplicate,
    Ineligible,
}

impl BallotError {
    pub fn message(&self) -> &'static str {
        match self {
            BallotError::TooFew => "rank at least two candidates",
            BallotError::TooMany => "rank at most ten candidates",
            BallotError::Duplicate => "a candidate may appear only once",
            BallotError::Ineligible => "that candidate is not on this category's ballot",
        }
    }
}

/// One award year's schedule: when ballots open, when they close, when the ranking is published.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub opens_at: DateTime<Utc>,
    pub closes_at: DateTime<Utc>,
    pub published_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Upcoming,
    Open,
    /// Voting closed, results written but not due yet.
    Counting,
    Published,
}

pub fn year_of(now: DateTime<Utc>) -> i32 {
    now.year()
}

/// The cycle for `year`.
///
/// Default: vote 1-31 December of the award year, publish 1 January of the next year.
/// The 2026 award ran late (owner, 2027-01-01): the feature shipped after its December, so 2026
/// votes in January 2027 and publishes on 1 February 2027. That exception is data HERE and
/// nowhere else; 2027 onward is the default.
pub fn window(year: i32) -> Option<Window> {
    let (oy, om, od, cy, cm, cd, py, pm, pd) = match year {
        2026 => (2027, 1, 1, 2027, 1, 31, 2027, 2, 1),
        y if (2027..=LAST_AWARD_YEAR).contains(&y) => (y, 12, 1, y, 12, 31, y + 1, 1, 1),
        _ => return None,
    };
    let opens_at = Utc.with_ymd_and_hms(oy, om, od, 0, 0, 0).single()?;
    let closes_at = Utc.with_ymd_and_hms(cy, cm, cd, 23, 59, 59).single()?;
    let published_at = Utc.with_ymd_and_hms(py, pm, pd, 0, 0, 0).single()?;
    Some(Window { opens_at, closes_at, published_at })
}

pub fn phase(year: i32, now: DateTime<Utc>) -> Phase {
    match window(year) {
        Some(w) if now < w.opens_at => Phase::Upcoming,
        Some(w) if now <= w.closes_at => Phase::Open,
        Some(w) if now < w.published_at => Phase::Counting,
        _ => Phase::Published,
    }
}

pub fn can_vote(year: i32, now: DateTime<Utc>) -> bool {
    phase(year, now) == Phase::Open
}

/// The award year `/awards` should open on: the first award whose results are not yet published
/// (the cycle in progress or just closed), else the latest award year.
pub fn default_year(now: DateTime<Utc>) -> i32 {
    for y in FIRST_AWARD_YEAR..=(year_of(now) + 1) {
        if let Some(w) = window(y) {
            if w.published_at > now {
                return y;
            }
        }
    }
    year_of(now)
}

// The Borda score (last place 1, top of a ten 10) is computed in SQL — `store::award_ranking`:
// `sum(array_length(ranking, 1) + 1 - u.pos)` — so there is ONE implementation of the rule and the
// tally test pins the numbers. A second copy here would be a second definition of the same word,
// free to drift.

/// Checks an ordered slug list against the category's eligible slugs. Ordered and total: the first
/// refusal is returned so the page can say what to fix.
pub fn validate_ranking(slugs: &[String], eligible: &[String]) -> Result<(), BallotError> {
    if slugs.len() < MIN_RANKED {
        return Err(BallotError::TooFew);
    }
    if slugs.len() > MAX_RANKED {
        return Err(BallotError::TooMany);
    }
    let mut seen = std::collections::HashSet::new();
    for s in slugs {
        if !seen.insert(s.as_str()) {
            return Err(BallotError::Duplicate);
        }
        if !eligible.iter().any(|e| e == s) {
            return Err(BallotError::Ineligible);
        }
    }
    Ok(())
}

/// Assigns shared ranks to rows the query already ordered by points desc, firsts desc,
/// ranked_on desc, slug asc. Ranks come from points only: a tie on points is a tie, not a
/// tie-break the site invents.
pub fn with_competition_ranks(rows: Vec<Standing>) -> Vec<Standing> {
    let mut out = Vec::with_capacity(rows.len());
    let mut last_points: Option<i64> = None;
    let mut last_rank = 0i64;
    for (i, mut row) in rows.into_iter().enumerate() {
        if last_points != Some(row.points) {
            last_rank = i as i64 + 1;
            last_points = Some(row.points);
        }
        row.rank = last_rank;
        out.push(row);
    }
    out
}

/// The id list for a ballot, in the order the voter gave. Only called after `validate_ranking`
/// passed, so every slug resolves.
pub fn ordered_ids(slugs: &[String], resolved: &[(String, String, Uuid)]) -> Vec<Uuid> {
    slugs
        .iter()
        .filter_map(|s| resolved.iter().find(|(slug, _, _)| slug == s).map(|(_, _, id)| *id))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    fn standing(slug: &str, points: i64) -> Standing {
        Standing {
            slug: slug.to_string(),
            title: slug.to_uppercase(),
            points,
            firsts: 1,
            ranked_on: 2,
            rank: 0,
        }
    }

    #[test]
    fn a_ranking_is_two_to_ten_distinct_eligible_slugs() {
        let eligible: Vec<String> = ["a", "b", "c"].iter().map(|s| s.to_string()).collect();
        let v = |xs: &[&str]| xs.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(validate_ranking(&v(&["a", "b"]), &eligible), Ok(()));
        assert_eq!(validate_ranking(&v(&["a"]), &eligible), Err(BallotError::TooFew));
        assert_eq!(validate_ranking(&v(&["a", "a"]), &eligible), Err(BallotError::Duplicate));
        assert_eq!(validate_ranking(&v(&["a", "x"]), &eligible), Err(BallotError::Ineligible));
        let eleven: Vec<String> = (0..11).map(|i| format!("c{i}")).collect();
        assert_eq!(validate_ranking(&eleven, &[]), Err(BallotError::TooMany));
    }

    #[test]
    fn the_default_cycle_votes_in_december_and_publishes_on_new_year() {
        let w = window(2027).expect("2027 has a window");
        assert_eq!(w.opens_at, t("2027-12-01T00:00:00Z"));
        assert_eq!(w.closes_at, t("2027-12-31T23:59:59Z"));
        assert_eq!(w.published_at, t("2028-01-01T00:00:00Z"));
        assert_eq!(phase(2027, t("2027-11-30T23:59:59Z")), Phase::Upcoming);
        assert_eq!(phase(2027, t("2027-12-01T00:00:00Z")), Phase::Open);
        assert_eq!(phase(2027, t("2027-12-31T23:59:59Z")), Phase::Open);
        assert!(can_vote(2027, t("2027-12-15T00:00:00Z")));
        assert_eq!(phase(2027, t("2028-01-01T00:00:00Z")), Phase::Published);
    }

    #[test]
    fn the_2026_award_runs_late_in_january_2027() {
        let w = window(2026).expect("2026 has a window");
        assert_eq!(w.opens_at, t("2027-01-01T00:00:00Z"));
        assert_eq!(w.closes_at, t("2027-01-31T23:59:59Z"));
        assert_eq!(w.published_at, t("2027-02-01T00:00:00Z"));
        assert_eq!(phase(2026, t("2027-01-01T00:00:00Z")), Phase::Open);
        assert_eq!(phase(2026, t("2027-01-31T23:59:59Z")), Phase::Open);
        assert_eq!(phase(2026, t("2027-02-01T00:00:00Z")), Phase::Published);
        assert_eq!(phase(2026, t("2026-12-15T00:00:00Z")), Phase::Upcoming);
    }

    #[test]
    fn the_index_opens_on_the_cycle_in_progress() {
        // On 1 January 2027 the 2026 award is the open one.
        assert_eq!(default_year(t("2027-01-01T12:00:00Z")), 2026);
        assert_eq!(default_year(t("2027-01-31T12:00:00Z")), 2026);
        // Once 2026 has published, the next cycle is the one worth opening.
        assert_eq!(default_year(t("2027-02-01T00:00:00Z")), 2027);
        assert_eq!(default_year(t("2027-12-10T00:00:00Z")), 2027);
    }

    #[test]
    fn a_year_before_the_awards_existed_has_no_window() {
        assert!(window(2025).is_none());
        assert!(!can_vote(2025, t("2027-01-01T00:00:00Z")));
    }

    #[test]
    fn equal_points_share_a_rank() {
        let ranked = with_competition_ranks(vec![
            standing("a", 10),
            standing("b", 10),
            standing("c", 5),
        ]);
        assert_eq!(ranked.iter().map(|r| r.rank).collect::<Vec<_>>(), vec![1, 1, 3]);
    }
}
