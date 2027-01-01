//! A creator's profile on somebody else's platform (D65).
//!
//! One parser for "the person behind this link": a URL on a known platform answers the platform
//! and the handle it names — the same identity on both sides of a lookup (the handle stored from a
//! member's links and the one a reader pastes into search). A profile page is not the only thing a
//! host carries: `/home`, `/p/<id>`, `/status/<n>`, a video, a subreddit — a route that names
//! something other than a person yields no identity, so a pasted link never becomes a bogus handle.

use url::Url;

/// host suffix → platform. The longest suffix wins, and a host has to equal the suffix or end with
/// `.` + suffix (so `notx.com` is not `x.com`).
const PLATFORMS: &[(&str, &str)] = &[
    ("x.com", "x"),
    ("twitter.com", "x"),
    ("instagram.com", "instagram"),
    ("tiktok.com", "tiktok"),
    ("youtube.com", "youtube"),
    ("twitch.tv", "twitch"),
    ("kick.com", "kick"),
    ("onlyfans.com", "onlyfans"),
    ("fansly.com", "fansly"),
    ("manyvids.com", "manyvids"),
    ("loyalfans.com", "loyalfans"),
    ("justfor.fans", "justforfans"),
    ("fanvue.com", "fanvue"),
    ("sextpanther.com", "sextpanther"),
    ("subscribestar.adult", "subscribestar"),
    ("clips4sale.com", "clips4sale"),
    ("chaturbate.com", "chaturbate"),
    ("reddit.com", "reddit"),
    ("bsky.app", "bluesky"),
    ("github.com", "github"),
    ("gitlab.com", "gitlab"),
    ("codeberg.org", "codeberg"),
    ("patreon.com", "patreon"),
    ("facebook.com", "facebook"),
    ("threads.net", "threads"),
    ("t.me", "telegram"),
    ("linktr.ee", "linktree"),
    ("snapchat.com", "snapchat"),
    ("soundcloud.com", "soundcloud"),
    ("spotify.com", "spotify"),
    ("bandcamp.com", "bandcamp"),
    ("substack.com", "substack"),
    ("medium.com", "medium"),
    ("vimeo.com", "vimeo"),
    ("pinterest.com", "pinterest"),
];

/// Path segments that name a route, a listing or a post rather than a person. Kept as one list so
/// a new platform's `/<anything>` fallback cannot turn "instagram.com/p/abc" into a handle.
const ROUTE_WORDS: &[&str] = &[
    "home", "search", "i", "intent", "share", "hashtag", "status", "explore", "jobs", "settings",
    "in", "profile", "user", "users", "u", "p", "reel", "reels", "tv", "stories", "accounts",
    "directory", "about", "pricing", "login", "signup", "watch", "feed", "servers", "invite",
    "help", "privacy", "terms", "marketplace", "discover", "add", "model", "models", "page",
    "pages", "index", "site", "c", "channel", "dashboard", "notifications", "messages", "compose",
    "trending", "live", "videos", "shorts", "playlist", "results", "tags", "tag", "comments",
];

/// What a profile URL says: the platform and the handle, already normalised.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub platform: &'static str,
    pub handle: String,
}

pub fn platform_for_host(host: &str) -> Option<&'static str> {
    let host = host.trim().to_lowercase();
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    let mut best: Option<(&str, &str)> = None;
    for (suffix, platform) in PLATFORMS {
        let hit = host == *suffix || host.ends_with(&format!(".{suffix}"));
        if hit && best.map_or(true, |(b, _)| suffix.len() > b.len()) {
            best = Some((suffix, platform));
        }
    }
    best.map(|(_, platform)| platform)
}

/// Lowercase, strip `@`, refuse anything that is not a handle-shaped token.
fn clean(raw: &str) -> Option<String> {
    let h = raw.trim().trim_start_matches('@').trim_end_matches('/').to_lowercase();
    if h.len() < 2 || h.len() > 64 {
        return None;
    }
    if !h.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return None;
    }
    if h.chars().next().is_some_and(|c| c == '.' || c == '-') {
        return None;
    }
    Some(h)
}

/// A platform profile URL (with or without the scheme) → the identity it names. `None` for a URL
/// that is not a profile on a known platform: a post, a listing, a bare search page, a plain site.
pub fn parse(raw: &str) -> Option<Identity> {
    let raw = raw.trim();
    if raw.is_empty() || raw.contains(char::is_whitespace) {
        return None;
    }
    let candidate = if raw.contains("://") { raw.to_string() } else { format!("https://{raw}") };
    let url = Url::parse(&candidate).ok()?;
    let host = url.host_str()?.to_lowercase();
    let platform = platform_for_host(&host)?;
    let segs: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let first = *segs.first()?;
    let second = segs.get(1).copied().unwrap_or("");
    let raw_handle: &str = match platform {
        "tiktok" | "threads" => first.strip_prefix('@')?,
        "youtube" => match first {
            "channel" | "c" | "user" => second,
            _ => first.strip_prefix('@')?,
        },
        "reddit" => match first.to_lowercase().as_str() {
            "u" | "user" => second,
            _ => return None,
        },
        "bluesky" => match first {
            "profile" => second,
            _ => return None,
        },
        "snapchat" => match first {
            "add" => second,
            _ => first.strip_prefix('@')?,
        },
        "manyvids" => {
            if first.eq_ignore_ascii_case("profile") {
                second
            } else {
                return None;
            }
        }
        "telegram" | "linktree" => first,
        _ => {
            if ROUTE_WORDS.contains(&first.to_lowercase().as_str()) {
                return None;
            }
            first.strip_prefix('@').unwrap_or(first)
        }
    };
    Some(Identity { platform, handle: clean(raw_handle)? })
}

/// The name a person reads, for a "found via" line.
pub fn label(platform: &str) -> &'static str {
    match platform {
        "x" => "X",
        "instagram" => "Instagram",
        "tiktok" => "TikTok",
        "youtube" => "YouTube",
        "twitch" => "Twitch",
        "kick" => "Kick",
        "onlyfans" => "OnlyFans",
        "fansly" => "Fansly",
        "manyvids" => "ManyVids",
        "loyalfans" => "LoyalFans",
        "justforfans" => "JustFor.Fans",
        "fanvue" => "Fanvue",
        "sextpanther" => "SextPanther",
        "subscribestar" => "SubscribeStar",
        "clips4sale" => "Clips4Sale",
        "chaturbate" => "Chaturbate",
        "reddit" => "Reddit",
        "bluesky" => "Bluesky",
        "github" => "GitHub",
        "gitlab" => "GitLab",
        "codeberg" => "Codeberg",
        "patreon" => "Patreon",
        "facebook" => "Facebook",
        "threads" => "Threads",
        "telegram" => "Telegram",
        "linktree" => "Linktree",
        "snapchat" => "Snapchat",
        "soundcloud" => "SoundCloud",
        "spotify" => "Spotify",
        "bandcamp" => "Bandcamp",
        "substack" => "Substack",
        "medium" => "Medium",
        "vimeo" => "Vimeo",
        "pinterest" => "Pinterest",
        _ => "link",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(raw: &str) -> Option<(&'static str, String)> {
        parse(raw).map(|i| (i.platform, i.handle))
    }

    #[test]
    fn a_profile_link_on_a_known_platform_names_the_person() {
        assert_eq!(id("https://x.com/JennaJameson"), Some(("x", "jennajameson".into())));
        assert_eq!(id("https://twitter.com/jennajameson/"), Some(("x", "jennajameson".into())));
        assert_eq!(id("instagram.com/jennacantlose"), Some(("instagram", "jennacantlose".into())));
        assert_eq!(id("https://www.tiktok.com/@sashagrey"), Some(("tiktok", "sashagrey".into())));
        assert_eq!(id("https://www.twitch.tv/someone"), Some(("twitch", "someone".into())));
        assert_eq!(id("https://onlyfans.com/Someone"), Some(("onlyfans", "someone".into())));
        assert_eq!(id("https://www.youtube.com/@Handle"), Some(("youtube", "handle".into())));
        assert_eq!(
            id("https://www.youtube.com/channel/UCpq8BJImzW5v87cKMQdE2qA/videos"),
            Some(("youtube", "ucpq8bjimzw5v87ckmqde2qa".into()))
        );
        assert_eq!(id("https://reddit.com/u/someone"), Some(("reddit", "someone".into())));
        assert_eq!(
            id("https://bsky.app/profile/criticalnexus.bsky.social"),
            Some(("bluesky", "criticalnexus.bsky.social".into()))
        );
        assert_eq!(id("https://github.com/someone?tab=repos"), Some(("github", "someone".into())));
        assert_eq!(id("https://linktr.ee/someone"), Some(("linktree", "someone".into())));
        assert_eq!(
            id("https://manyvids.com/Profile/123456/Someone/x"),
            Some(("manyvids", "123456".into()))
        );
    }

    #[test]
    fn a_link_to_a_post_a_listing_or_a_route_is_not_a_person() {
        assert_eq!(id("https://x.com/home"), None);
        assert_eq!(id("https://x.com/i/status/123"), None);
        assert_eq!(id("https://www.instagram.com/p/Cabc123/"), None);
        assert_eq!(id("https://www.instagram.com/explore/tags/rust/"), None);
        assert_eq!(id("https://www.tiktok.com/tag/cats"), None);
        assert_eq!(id("https://www.reddit.com/r/rust/"), None);
        assert_eq!(id("https://www.youtube.com/watch?v=abc"), None);
        assert_eq!(id("https://youtu.be/abc"), None);
        assert_eq!(id("https://example.com/someone"), None);
        assert_eq!(id("not a link"), None);
        assert_eq!(id(""), None);
        assert_eq!(id("notx.com/someone"), None);
        assert_eq!(id("https://example.com/"), None);
    }

    #[test]
    fn hosts_match_by_label_not_by_substring() {
        assert_eq!(platform_for_host("www.x.com"), Some("x"));
        assert_eq!(platform_for_host("mobile.twitter.com"), Some("x"));
        assert_eq!(platform_for_host("notx.com"), None);
        assert_eq!(platform_for_host("x.com.evil.test"), None);
        assert_eq!(platform_for_host("m.youtube.com"), Some("youtube"));
        assert_eq!(platform_for_host("music.youtube.com"), Some("youtube"));
    }
}
