use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct User {
    pub id: Uuid,
    pub handle: String,
    pub display_name: String,
    pub bio: String,
    pub accent: String,
    pub avatar_url: Option<String>,
    pub bsky_handle: Option<String>,
    pub bsky_verified_at: Option<DateTime<Utc>>,
    pub verify_token: String,
    pub trust_level: i16,
    pub nsfw_enabled: bool,
    pub is_owner: bool,
    pub hidden: bool,
    pub created_at: DateTime<Utc>,
    pub last_active_at: DateTime<Utc>,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct LinkRow {
    pub id: Uuid,
    pub user_id: Uuid,
    pub vertical_slug: Option<String>,
    pub url: String,
    pub label: String,
    pub icon: String,
    pub position: i32,
    pub click_count: i64,
    pub hidden: bool,
    pub created_at: DateTime<Utc>,
    /// Last HTTP status a checker saw, if it ever saw one. NULL means "never checked", which is
    /// a different thing from "checked and unreachable".
    pub last_status: Option<i32>,
    /// When the checker last looked. NULL means never.
    pub last_checked: Option<DateTime<Utc>>,
    /// Consecutive failures. The profile shows a badge at 3, and a success clears it, so no
    /// moderator has to undo a transient outage.
    pub fail_count: i32,
    /// What the page calls itself, fetched once. A list of names reads better than a list of URLs.
    pub title: Option<String>,
    /// The page's icon, fetched with the title.
    pub favicon: Option<String>,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct VerticalRow {
    pub slug: String,
    pub label: String,
    pub description: String,
    pub icon: String,
    pub nsfw: bool,
    pub sort: i32,
    pub min_members: i32,
}

/// One member, measured **in one vertical's context**. `vertical_slug` is the
/// context the stats were computed for; it is empty for queries that do not
/// have one.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct MemberStat {
    pub id: Uuid,
    pub handle: String,
    pub display_name: String,
    pub bio: String,
    pub accent: String,
    pub avatar_url: Option<String>,
    pub trust_level: i16,
    pub bsky_handle: Option<String>,
    pub nsfw_enabled: bool,
    pub created_at: DateTime<Utc>,
    pub last_active_at: DateTime<Utc>,
    pub role: String,
    /// Follower count on the platform that publishes one (D68); NULL when none of theirs does.
    #[sqlx(default)]
    pub followers: Option<i32>,
    /// The category of that subject entity ("youtube", "gaming", …) — the cohort the rank badge
    /// measures inside (D69).
    #[sqlx(default)]
    pub followers_category: Option<String>,
    /// Top-percent of the follower count inside that category's measured list (1..=100); None when
    /// there is no count or the cohort is under `store::RANK_COHORT` (D69).
    #[sqlx(default)]
    pub followers_pct: Option<i32>,
    /// ISO-2 country from the bio's "Based in XX." phrase (D71); NULL when the bio names none.
    #[sqlx(default)]
    pub country: Option<String>,
    pub visitors: i64,
    pub visitors_7d: i64,
    /// Distinct visitors in the three weeks *before* the last seven days: the member's own trailing baseline
    /// (D46). Momentum is this week against that, so a small member who is growing can outrank a large one
    /// who is flat — without either number being rewritten.
    #[sqlx(default)]
    pub visitors_prev: i64,
    pub clicks: i64,
    pub tags: Vec<String>,
    pub verticals: Vec<String>,
    /// 0..1: how strongly this member's own tags are seconded by other members. Filled by the
    /// stats fragment, defaulted everywhere else so a query that does not care still decodes.
    #[sqlx(default)]
    pub endorse: f64,
    /// What this member's attention is worth after the correction (D41): distinct sessions, weighted by
    /// where the click was seen and log-normalised by the ranker. `clicks` stays the honest raw count the
    /// pages print; this field exists only to be ranked.
    #[sqlx(default)]
    pub attention: f64,
    /// The same measurement on a 90-day half-life (D42): what `Top` ranks by. `attention` is the lifetime
    /// total, which the monument tab keeps reachable.
    #[sqlx(default)]
    pub recent: f64,
}

#[derive(Debug, Clone, sqlx::FromRow)]
pub struct VerticalCount {
    pub slug: String,
    pub label: String,
    pub description: String,
    pub icon: String,
    pub nsfw: bool,
    pub sort: i32,
    pub min_members: i32,
    pub members: i64,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct DayPoint {
    pub day: NaiveDate,
    pub views: i64,
    pub clicks: i64,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct LinkStat {
    pub id: Uuid,
    pub label: String,
    pub url: String,
    pub clicks: i64,
    pub visitors: i64,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct Bucket {
    pub key: String,
    pub clicks: i64,
    pub visitors: i64,
}

#[derive(Debug, Clone, sqlx::FromRow, Serialize)]
pub struct FlagRow {
    pub id: Uuid,
    pub target_user_id: Uuid,
    pub target_handle: String,
    pub vertical_slug: Option<String>,
    pub reason: String,
    pub detail: String,
    pub status: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Deserialize)]
pub struct RegisterInput {
    pub handle: String,
    pub password: String,
    #[serde(default)]
    pub display_name: String,
    pub vertical: String,
    #[serde(default)]
    pub bio: String,
}

#[derive(Debug, Deserialize)]
pub struct LoginInput {
    pub handle: String,
    pub password: String,
}

#[derive(Debug, Deserialize, Default)]
pub struct ProfilePatch {
    pub display_name: Option<String>,
    pub bio: Option<String>,
    pub accent: Option<String>,
    pub avatar_url: Option<String>,
    pub primary_vertical: Option<String>,
    pub secondary_verticals: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub nsfw_enabled: Option<bool>,
    /// Hide the profile from the directory and its pages without deleting the account.
    pub hidden: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct LinkInput {
    pub url: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub vertical_slug: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct LinkPatch {
    pub url: Option<String>,
    pub label: Option<String>,
    pub icon: Option<String>,
    pub vertical_slug: Option<Option<String>>,
    pub hidden: Option<bool>,
}

#[derive(Debug, Deserialize)]
pub struct ReorderInput {
    pub order: Vec<Uuid>,
}

/// Where a member actually stands in each vertical they belong to. The dashboard
/// shows this instead of raw click totals: "3rd of 47 in Developers, up from 5th"
/// is a decision, a lifetime click count is trivia.
#[derive(Debug, Clone, Serialize)]
pub struct Standing {
    pub vertical: String,
    pub label: String,
    pub role: String,
    pub members: i64,
    pub top_rank: i64,
    pub trending_rank: i64,
    pub clicks_7d: i64,
    pub visitors_7d: i64,
}

/// What the catalogue looks like right now. `shells` counts imported rows with no way to log in;
/// `subjects` counts shells that already have a catalogue row. The doctor gate is `shells <= subjects`.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct CatalogueComposition {
    pub shells: i64,
    pub claimed: i64,
    pub entities: i64,
    pub subjects: i64,
    pub receipts: i64,
}

/// The four numbers one backfill run is accountable for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackfillCounts {
    pub seen: i64,
    pub inserted: i64,
    pub conflicts: i64,
    pub tags: i64,
}

/// One bounded catalogue entry for the home shelf. `claimed` comes from the users behind the
/// subject link, not from the entity: an imported shell is visible but cannot rank or be indexed.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct EntitySummary {
    pub id: Uuid,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub category_label: String,
    pub nsfw: bool,
    pub claimed: bool,
    pub handle: String,
}

/// Proof that the claimant controls the external profile: the PDS resolved the handle and the
/// profile carried the shell's one-time token. Constructed only after both checks pass.
#[derive(Debug, Clone)]
pub struct ClaimProof {
    pub did: String,
    pub handle: String,
}

/// What one erasure touched. The second run must report all zeros, which is the idempotency gate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EraseReport {
    pub user: i64,
    pub entities: i64,
    pub links: i64,
    pub tags: i64,
    pub visits: i64,
}

impl std::fmt::Display for EraseReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "user {}, entities {}, links {}, tags {}, visits {}",
            self.user, self.entities, self.links, self.tags, self.visits
        )
    }
}

/// The claim conversion snapshot M3b fixed before M4 could import more rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaimConversion {
    pub days: i64,
    pub receipts: i64,
    pub claims: i64,
    pub shells: i64,
    pub erasures: i64,
}

impl ClaimConversion {
    /// People who claimed are no longer shells, so add them back to count the population that had
    /// the chance to convert. `None` is the same NO VERDICT rule M6 applies to thin samples.
    pub fn ratio(&self) -> Option<f64> {
        let denominator = self.shells + self.claims;
        if denominator <= 0 {
            None
        } else {
            Some(self.claims as f64 / denominator as f64)
        }
    }
}

impl std::fmt::Display for ClaimConversion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.ratio() {
            Some(r) => write!(
                f,
                "claims {} day(s): receipts {}, claims {}, shells {}, erasures {}, conversion {:.2}%",
                self.days,
                self.receipts,
                self.claims,
                self.shells,
                self.erasures,
                r * 100.0
            ),
            None => write!(
                f,
                "claims {} day(s): receipts {}, claims {}, shells {}, erasures {}, NO VERDICT (empty population)",
                self.days, self.receipts, self.claims, self.shells, self.erasures
            ),
        }
    }
}

/// The denominator behind the failing-link count. Coverage is printed, not judged: a directory can
/// be mostly unchecked without being wrongly green or spuriously red.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkCoverage {
    pub total: i64,
    pub checked: i64,
    pub unchecked: i64,
    pub failing: i64,
    pub clicked: i64,
}

impl std::fmt::Display for LinkCoverage {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let pct = if self.total > 0 {
            self.unchecked as f64 / self.total as f64 * 100.0
        } else {
            0.0
        };
        write!(
            f,
            "{} total, {} unchecked ({:.2}%), {} failing, {} clicked",
            self.total, self.unchecked, pct, self.failing, self.clicked
        )
    }
}
