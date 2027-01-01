//! View structs and the templates that render them. Everything a template
//! shows is pre-computed here: a template that calls a formatter is a template
//! that can be given the wrong one.

use askama::Template;
use askama_web::WebTemplate;
use chrono::{DateTime, Utc};

use crate::html::{avatar, icon_svg};
use crate::models::{LinkRow, MemberStat, User, VerticalRow};
use crate::text::{first_line, pretty_url};

pub const SITE_NAME: &str = "Orbital";
pub const TAGLINE: &str = "A directory of people, sorted by what they make";

pub struct NavItem {
    pub slug: String,
    pub label: String,
    pub icon: String,
}

pub struct NavUser {
    pub display_name: String,
}

pub struct Layout {
    pub base: String,
    pub lang: crate::i18n::Lang,
    pub nsfw: bool,
    pub site_name: String,
    pub tagline: String,
    pub nav: Vec<NavItem>,
    pub me: Option<NavUser>,
}

impl Layout {
    /// The string for a key in this page's language. Templates call `layout.t("nav.search")`.
    pub fn t(&self, key: &str) -> &'static str {
        crate::i18n::t(self.lang, key)
    }

    /// Where the language switch points: the other language, always.
    pub fn lang_switch_href(&self) -> &'static str {
        match self.lang {
            crate::i18n::Lang::En => "/lang/es",
            crate::i18n::Lang::Es => "/lang/en",
        }
    }

    /// "Español" while reading English, "English" while reading Spanish.
    pub fn lang_switch_label(&self) -> &'static str {
        match self.lang {
            crate::i18n::Lang::En => "Español",
            crate::i18n::Lang::Es => "English",
        }
    }

    pub fn with_lang(mut self, lang: crate::i18n::Lang) -> Self {
        self.lang = lang;
        self
    }

    pub fn new(
        base: &str,
        nsfw: bool,
        verticals: &[VerticalRow],
        me: Option<&User>,
    ) -> Self {
        Self {
            base: base.to_string(),
            lang: crate::i18n::Lang::En,
            nsfw,
            site_name: SITE_NAME.to_string(),
            tagline: TAGLINE.to_string(),
            nav: verticals
                .iter()
                .filter(|v| !v.nsfw)
                .map(|v| NavItem {
                    slug: v.slug.clone(),
                    label: v.label.clone(),
                    icon: icon_svg(&v.icon),
                })
                .collect(),
            me: me.map(|u| NavUser {
                display_name: u.display_name.clone(),
            }),
        }
    }
}

#[derive(Clone)]
pub struct MemberCard {
    /// The member's id, for the things a page does with what it showed (impressions, D45). Not rendered.
    pub member_id: Option<uuid::Uuid>,
    pub url: String,
    pub handle: String,
    pub display_name: String,
    pub tagline: String,
    pub avatar: String,
    pub avatar_mini: String,
    pub accent: String,
    pub tags: Vec<String>,
    pub rank: usize,
    /// Search results can include adult profiles under an explicit opt-in; label them there and
    /// on every card, so the layer is never shown unmarked.
    pub is_adult: bool,
    pub is_new: bool,
    pub verified: bool,
    pub role: String,
    /// "1.2k followers" when the member's subject entity has a measured count (D68), else empty.
    pub followers: String,
    /// "top 5% in youtube" when the count sits that high in its category's measured list (D69).
    pub rank_badge: String,
    pub stat: String,
    pub stat_value: String,
    pub stat_label: String,
    pub why: String,
}

/// The exact number with thin thousands separators: the monument's whole promise is that the record is
/// still there, and "10.0k" is a summary where "10,000" is the record.
pub fn fmt_exact(n: i64) -> String {
    let digits = n.abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        format!("-{out}")
    } else {
        out
    }
}

pub fn fmt_count(n: i64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}m", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

pub fn month_year(t: DateTime<Utc>) -> String {
    t.format("%b %Y").to_string()
}

pub fn is_new(t: DateTime<Utc>, now: DateTime<Utc>) -> bool {
    (now - t).num_days() < 14
}

pub fn member_card(
    m: &MemberStat,
    base: &str,
    rank: usize,
    mode: StatMode,
    now: DateTime<Utc>,
) -> MemberCard {
    let url = format!("{base}/@{}", m.handle);
    let (value, label, stat) = match mode {
        StatMode::Top => (
            fmt_count(m.visitors),
            "visitors".to_string(),
            format!("{} visitors", fmt_count(m.visitors)),
        ),
        StatMode::Monument => (
            fmt_exact(m.clicks),
            "clicks, all time".to_string(),
            format!("{} clicks, all time", fmt_exact(m.clicks)),
        ),
        StatMode::Trending => (
            fmt_count(m.visitors_7d),
            "this week".to_string(),
            format!("{} this week", fmt_count(m.visitors_7d)),
        ),
        StatMode::New => (
            fmt_count(m.visitors),
            "visitors".to_string(),
            format!("joined {}", short_age(m.created_at, now)),
        ),
        StatMode::Similar => (
            fmt_count(m.visitors),
            "visitors".to_string(),
            String::new(),
        ),
    };
    MemberCard {
        member_id: Some(m.id),
        url,
        handle: m.handle.clone(),
        display_name: m.display_name.clone(),
        tagline: first_line(&m.bio, 90),
        avatar: avatar(&m.display_name, m.avatar_url.as_deref(), &m.accent, 44),
        avatar_mini: avatar(&m.display_name, m.avatar_url.as_deref(), &m.accent, 22),
        accent: m.accent.clone(),
        tags: m.tags.iter().take(4).cloned().collect(),
        rank,
        is_adult: m.nsfw_enabled,
        is_new: is_new(m.created_at, now),
        verified: false,
        role: m.role.clone(),
        followers: m
            .followers
            .map(|n| format!("{} followers", fmt_count(n as i64)))
            .unwrap_or_default(),
        rank_badge: match (m.followers_pct, m.followers_category.as_deref()) {
            (Some(p), Some(c)) if m.followers.is_some() => format!("top {p}% in {c}"),
            _ => String::new(),
        },
        stat,
        stat_value: value,
        stat_label: label,
        why: String::new(),
    }
}

pub fn short_age(created: DateTime<Utc>, now: DateTime<Utc>) -> String {
    let days = (now - created).num_days();
    match days {
        d if d <= 0 => "today".to_string(),
        1 => "yesterday".to_string(),
        d if d < 30 => format!("{d} days ago"),
        d if d < 365 => format!("{} months ago", d / 30),
        d => format!("{} years ago", d / 365),
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum StatMode {
    Top,
    /// The lifetime record: the number the monument tab claims, and the one a member never loses.
    Monument,
    Trending,
    New,
    Similar,
}

// ------------------------------------------------------------------ home

pub struct VerticalCard {
    pub slug: String,
    pub label: String,
    pub description: String,
    pub icon: String,
    pub members: i64,
    pub accent: String,
    pub top: Vec<MemberCard>,
}

#[derive(Debug, Clone)]
pub struct HostStatusRow {
    pub host: String,
    pub label: String,
    pub up: bool,
    pub status: String,
    pub millis: u128,
}

#[derive(Template, WebTemplate)]
#[template(path = "status.html")]
pub struct StatusTemplate {
    pub layout: Layout,
    pub hosts: Vec<HostStatusRow>,
    pub up: usize,
    pub total: usize,
    pub generated: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "home.html")]
pub struct HomeTemplate {
    pub layout: Layout,
    pub verticals: Vec<VerticalCard>,
    /// The three shelves `src/shelf.rs` composes. An empty pool yields no shelves, not empty headings.
    pub shelves: Vec<ShelfView>,
    /// M2a: six rows read from `entities` with an explicit LIMIT, independent of roster size.
    pub catalogue: Vec<EntityCardView>,
    pub total_members: i64,
    pub total_clicks: i64,
    pub quick: Vec<(String, String)>,
    pub q: String,
    pub tuner: crate::prefs::TunerView,
    /// One line per declared floor, including the ones that matched nothing (D51). Empty is the common case and
    /// renders no block at all.
    pub floor_notes: Vec<String>,
}

/// One card in the bounded catalogue shelf. The URL points at the subject's existing profile when
/// there is one, otherwise at search; there is no entity page to link to yet.
#[derive(Clone)]
pub struct EntityCardView {
    pub url: String,
    pub handle: String,
    pub title: String,
    pub description: String,
    pub category_label: String,
    pub claimed: bool,
}

/// One shelf as the template receives it: a heading, a subtitle that is a claim about the arithmetic,
/// and cards whose `why` line cites only observable facts.
pub struct ShelfView {
    pub key: String,
    pub title: String,
    pub subtitle: String,
    pub cards: Vec<MemberCard>,
}

// ------------------------------------------------------------------ lens

#[derive(Template, WebTemplate)]
#[template(path = "lens.html")]
pub struct LensTemplate {
    pub layout: Layout,
    pub verticals: Vec<crate::models::VerticalRow>,
    /// (stored key, human label, 0..10)
    pub rows: Vec<(String, String, i64)>,
    pub suggestions: Vec<String>,
    /// "your account" or "this browser"
    pub scope: String,
    pub pages_seen: i64,
    pub warmup: i64,
}

// ------------------------------------------------------------------ vertical

pub struct VerticalHead {
    pub slug: String,
    pub label: String,
    pub description: String,
    pub icon: String,
    pub members: i64,
    pub nsfw: bool,
    pub accent: String,
    pub visitors_total: i64,
}

pub struct Tab {
    pub label: String,
    pub href: String,
    pub active: bool,
    pub count: i64,
}

pub struct TagCount {
    pub slug: String,
    pub count: i64,
    pub href: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "vertical.html")]
pub struct VerticalTemplate {
    pub layout: Layout,
    pub v: VerticalHead,
    pub tabs: Vec<Tab>,
    pub tab: String,
    pub rows: Vec<MemberCard>,
    pub tags: Vec<TagCount>,
    pub active_tag: String,
    pub clear_tag: String,
    pub embed_snippet: String,
    pub tuner: crate::prefs::TunerView,
    /// One line per declared floor, including the ones that matched nothing (D51).
    pub floor_notes: Vec<String>,
}

// ------------------------------------------------------------------ profile

pub struct Badge {
    pub slug: String,
    pub label: String,
    pub icon: String,
    pub href: String,
    pub role: String,
}

pub struct LinkCard {
    pub id: String,
    pub href: String,
    pub label: String,
    pub host: String,
    pub icon: String,
    pub clicks: i64,
    pub clicks_label: String,
    /// Three consecutive failed checks. The card says so instead of sending a visitor to a dead
    /// site and letting them find out.
    pub dead: bool,
    /// A short line under the card when the link is unreachable, e.g. "no answer (3 checks)".
    pub dead_hint: String,
    /// The page's own title, when we fetched one: a link list reads better as names than as URLs.
    pub title: String,
    /// The page's icon, when we fetched one. Empty means "no icon", never "broken image".
    pub favicon: String,
}

pub struct Ring {
    pub prev_href: String,
    pub prev_name: String,
    pub center: String,
    pub center_href: String,
    pub next_href: String,
    pub next_name: String,
}

/// One row of "Worked with": a member credited in the same StashDB scene (D77).
pub struct Costar {
    pub handle: String,
    pub display_name: String,
    pub url: String,
    /// "12 scenes together" or "1 scene together".
    pub why: String,
}

pub struct ProfileView {
    pub display_name: String,
    pub handle: String,
    pub custom_domain: String,
    pub verified: bool,
    pub bsky_url: String,
    pub avatar: String,
    pub accent: String,
    pub verticals: Vec<Badge>,
    pub trust_label: String,
    pub bio: String,
    pub tags: Vec<String>,
    pub links: Vec<LinkCard>,
    pub stat_visitors: String,
    pub stat_clicks: String,
    pub stat_7d: String,
    pub stat_joined: String,
    /// "1.2k" when the profile's subject entity has a measured follower count (D68), else empty.
    pub stat_followers: String,
    /// "top 5% in youtube" (D69), else empty.
    pub rank_badge: String,
    pub is_self: bool,
    pub nsfw: bool,
    pub jsonld: String,
    pub canonical: String,
    pub meta_description: String,
    /// General-realm Atlas person search; empty when the profile is an adult surface.
    pub atlas_href: String,
    pub rings: Vec<Ring>,
    pub similar: Vec<MemberCard>,
    /// Why `similar` is empty, in one sentence, or empty when the list is there. Three different facts
    /// (no tags / nothing shared / nobody else) must not render as the same empty box (D49).
    pub similar_reason: String,
    /// Members credited in the same scenes on StashDB (D77); empty when no credits are imported yet.
    pub costars: Vec<Costar>,
    pub first_name: String,
    pub total_members: i64,
}

#[derive(Template, WebTemplate)]
#[template(path = "profile.html")]
pub struct ProfileTemplate {
    pub layout: Layout,
    pub p: ProfileView,
}

// ------------------------------------------------------------------ search

#[derive(Template, WebTemplate)]
#[template(path = "search.html")]
pub struct SearchTemplate {
    pub layout: Layout,
    pub q: String,
    /// Addressable opt-in state for the Adult chip; no cookie, no viewer-specific cache.
    pub adult: bool,
    pub q_encoded: String,
    pub members: Vec<MemberCard>,
    /// M2c: bounded catalogue matches, rendered beside the member results.
    pub entities: Vec<EntityCardView>,
    pub tags: Vec<TagCount>,
    pub quick: Vec<(String, String)>,
    /// D68/D67/D69 filters: the category, the follower floor and the order the query was run with.
    pub cat: String,
    pub min: i64,
    pub order: String,
    pub categories: Vec<(String, String)>,
    pub follower_choices: Vec<(i64, String)>,
    /// How many creators have a follower count at all, for the line that says what is not known.
    pub followers_known: i64,
    /// D71: the country/region the query was narrowed by, the options, and the visitor's own
    /// country from the edge header (for the "in my country" chip).
    pub country: String,
    pub region: String,
    pub countries: Vec<(String, String)>,
    pub regions: Vec<(String, String)>,
    pub my_country: String,
    pub my_country_label: String,
}

// ------------------------------------------------------------------ embed

#[derive(Template, WebTemplate)]
#[template(path = "embed.html")]
pub struct EmbedTemplate {
    pub title: String,
    pub subtitle: String,
    pub members: Vec<MemberCard>,
    pub join_url: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "about.html")]
pub struct AboutTemplate {
    pub layout: Layout,
}

#[derive(Template, WebTemplate)]
#[template(path = "report.html")]
pub struct ReportTemplate {
    pub layout: Layout,
    pub handle: String,
    pub vertical: String,
    pub done: bool,
    pub error: String,
}

/// Tracked outbound URL: the click is what feeds every leaderboard, so a
/// profile link never points straight at the third party.
pub fn tracked_link(base: &str, link: &LinkRow, surface: &str, ctx: Option<&str>, pos: usize) -> String {
    let mut url = format!(
        "{base}/l/{}?s={}&p={}",
        link.id,
        urlencode(surface),
        pos
    );
    if let Some(ctx) = ctx {
        url.push_str(&format!("&c={}", urlencode(ctx)));
    }
    url
}

pub fn urlencode(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '~') {
                c.to_string()
            } else {
                format!("%{:02X}", c as u32 as u8)
            }
        })
        .collect()
}

/// A general-realm Atlas search URL for a person name. Uses form encoding so
/// non-ASCII names keep every byte; quotes are escaped by the encoder.
pub fn atlas_person_href(name: &str) -> String {
    let query = format!("person:\"{}\"", name.replace('"', "").trim());
    let encoded: String = url::form_urlencoded::byte_serialize(query.as_bytes()).collect();
    format!("https://atlas.polarisocial.xyz/search?q={encoded}")
}

pub fn link_card(base: &str, link: &LinkRow, surface: &str, ctx: Option<&str>, pos: usize) -> LinkCard {
    LinkCard {
        id: link.id.to_string(),
        href: tracked_link(base, link, surface, ctx, pos),
        label: link.label.clone(),
        host: pretty_url(&link.url),
        icon: icon_svg(&link.icon),
        clicks: link.click_count,
        clicks_label: fmt_count(link.click_count),
        dead: link.fail_count >= crate::health::FAIL_THRESHOLD,
        title: link.title.clone().unwrap_or_default(),
        favicon: link.favicon.clone().unwrap_or_default(),
        dead_hint: match link.last_status {
            Some(code) if code > 0 => format!("HTTP {code} on the last {} checks", link.fail_count),
            _ if link.fail_count > 0 => "no answer on the last checks".to_string(),
            _ => String::new(),
        },
    }
}

pub fn trust_label(level: i16) -> String {
    match level {
        0 => "new".to_string(),
        1 => "member".to_string(),
        2 => "trusted".to_string(),
        _ => "curator".to_string(),
    }
}

/// JSON-LD for a profile: the thing a search engine reads to know that this
/// page is a person and where else they exist.
pub fn profile_jsonld(
    name: &str,
    handle: &str,
    url: &str,
    bio: &str,
    avatar_url: Option<&str>,
    same_as: &[String],
    tags: &[String],
) -> String {
    let mut doc = serde_json::json!({
        "@context": "https://schema.org",
        "@type": "ProfilePage",
        "mainEntity": {
            "@type": "Person",
            "name": name,
            "alternateName": format!("@{handle}"),
            "url": url,
            "description": bio,
            "knowsAbout": tags,
        }
    });
    if let Some(a) = avatar_url.filter(|a| !a.is_empty()) {
        doc["mainEntity"]["image"] = serde_json::Value::String(a.to_string());
    }
    if !same_as.is_empty() {
        doc["mainEntity"]["sameAs"] = serde_json::Value::Array(
            same_as
                .iter()
                .map(|s| serde_json::Value::String(s.clone()))
                .collect(),
        );
    }
    serde_json::to_string(&doc).unwrap_or_else(|_| "{}".to_string())
}

// `similarity_reason` lived here: "3 shared tags" or "same vertical", written for the sidebar blend that D49
// replaced with the tag-overlap neighbourhood. The neighbourhood names the actual tags ("shares rust, cli"), so
// this became a second, quieter way to explain the same list — deleted rather than kept as a fallback nobody calls.

// ---- awards (D64) --------------------------------------------------------------------------

#[derive(Template, WebTemplate)]
#[template(path = "awards.html")]
pub struct AwardsTemplate {
    pub layout: Layout,
    pub year: i32,
    pub open: bool,
    pub upcoming: bool,
    pub counting: bool,
    pub published: bool,
    pub opens: String,
    pub closes: String,
    pub publishes: String,
    pub categories: Vec<crate::store::AwardCategoryRow>,
    pub years: Vec<i32>,
}

/// One clickable candidate on the ballot page. `href` is built in Rust so the template never
/// concatenates or encodes a query string itself; the same struct is used for an "Add" link and
/// for a "Remove" link.
#[derive(Clone)]
pub struct BallotLink {
    pub title: String,
    pub href: String,
}

#[derive(Template, WebTemplate)]
#[template(path = "award_category.html")]
pub struct AwardCategoryTemplate {
    pub layout: Layout,
    pub year: i32,
    pub category_slug: String,
    pub category_label: String,
    pub open: bool,
    pub upcoming: bool,
    pub counting: bool,
    pub published: bool,
    pub opens: String,
    pub closes: String,
    pub publishes: String,
    pub ballots: i64,
    pub voted: bool,
    pub cast_ok: bool,
    pub picked: Vec<BallotLink>,
    pub p_csv: String,
    /// The hand's deal number: it travels in the form so the POST recomputes the same ten.
    pub deal: i64,
    pub hand: Vec<BallotLink>,
    /// "Deal another ten" — empty on the last deal the cap allows.
    pub next_href: String,
    pub standings: Vec<crate::awards::Standing>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_short_and_never_wrong_by_an_order_of_magnitude() {
        assert_eq!(fmt_count(0), "0");
        assert_eq!(fmt_count(999), "999");
        assert_eq!(fmt_count(1000), "1.0k");
        assert_eq!(fmt_count(1234), "1.2k");
        assert_eq!(fmt_count(2_000_000), "2.0m");
    }

    #[test]
    fn urlencode_keeps_slugs_readable() {
        assert_eq!(urlencode("indie-web"), "indie-web");
        assert_eq!(urlencode("a b"), "a%20b");
    }

    #[test]
    fn atlas_person_href_encodes_unicode_and_quotes() {
        let href = atlas_person_href("Alice \"Al\" Café");
        assert_eq!(
            href,
            "https://atlas.polarisocial.xyz/search?q=person%3A%22Alice+Al+Caf%C3%A9%22"
        );
    }
}
