//! Follower counts from the platforms that publish one without an account (D68).
//!
//! Two sources answer anonymously and deterministically:
//!
//! * **Bluesky** — `public.api.bsky.app/xrpc/app.bsky.actor.getProfile` returns `followersCount`.
//! * **YouTube** — the InnerTube `browse` call the channel's About tab makes (browseId = channel id,
//!   params = the about tab) returns `subscriberCountText.simpleText` ("208K subscribers").
//!
//! Everything else (X, Instagram, TikTok, OnlyFans, Fanvue, …) has no anonymous count. Those are
//! never guessed and never written as zero: no row means "not measurable here".
//!
//! The text parse is the part worth testing: the platforms hand over strings like "1.2M
//! subscribers", "1,234 followers", "12.3 thousand".

use std::time::Duration;

/// A count as the platforms print it: "1,234", "12.3K", "208 thousand", "1.5M subscribers".
pub fn parse_count(raw: &str) -> Option<i64> {
    let text = raw.trim().to_lowercase();
    // The first number-shaped token, with thousands separators.
    let start = text.find(|c: char| c.is_ascii_digit())?;
    let tail = &text[start..];
    let num_end = tail
        .find(|c: char| !(c.is_ascii_digit() || c == ',' || c == '.'))
        .unwrap_or(tail.len());
    let number = tail[..num_end].replace(',', "");
    let number: f64 = number.parse().ok()?;
    let rest = tail[num_end..].trim_start();
    let mult: f64 = if rest.starts_with("billion") || rest.starts_with('b') {
        1_000_000_000.0
    } else if rest.starts_with("million") || rest.starts_with('m') {
        1_000_000.0
    } else if rest.starts_with("thousand") || rest.starts_with('k') {
        1_000.0
    } else {
        1.0
    };
    let value = (number * mult).round();
    if value.is_finite() && value >= 0.0 {
        Some(value as i64)
    } else {
        None
    }
}

/// The channel id inside a YouTube channel URL, keeping its case (channel ids are case-sensitive
/// and the handle index lowercases everything for matching).
pub fn youtube_channel_id(url: &str) -> Option<String> {
    let u = url::Url::parse(url.trim()).ok()?;
    let host = u.host_str()?.to_lowercase();
    if !(host == "youtube.com" || host.ends_with(".youtube.com")) {
        return None;
    }
    let segs: Vec<&str> = u.path_segments()?.filter(|s| !s.is_empty()).collect();
    if segs.first() == Some(&"channel") {
        let id = segs.get(1).copied()?;
        if id.len() >= 16 {
            return Some(id.to_string());
        }
    }
    None
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("orbital-followers/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// Bluesky's public AppView: no key, no login. `GET /xrpc/app.bsky.actor.getProfile?actor=<handle>`.
pub async fn bluesky(http: &reqwest::Client, handle: &str) -> Option<i64> {
    let url = reqwest::Url::parse_with_params(
        "https://public.api.bsky.app/xrpc/app.bsky.actor.getProfile",
        &[("actor", handle)],
    )
    .ok()?;
    let res = http.get(url).send().await.ok()?;
    if !res.status().is_success() {
        return None;
    }
    let v: serde_json::Value = res.json().await.ok()?;
    v.get("followersCount")?.as_i64().filter(|n| *n >= 0)
}

/// YouTube's public web client: the About tab of a channel (browseId + about params). Returns the
/// subscriber count parsed from `subscriberCountText.simpleText`; `None` when the call is blocked,
/// the channel is gone, or the count is not printed (a hidden subscriber count).
pub async fn youtube(http: &reqwest::Client, channel_id: &str) -> Option<i64> {
    // The public web-client key and client version the YouTube site uses for its own browse calls.
    const KEY: &str = "AIzaSyAO_FJ2SlqU8Q4STEHLGCilw_Y9_11qcW8";
    const ABOUT_PARAMS: &str = "EgVhYm91dPIGBAoCEgA%3D";
    let body = serde_json::json!({
        "context": {"client": {"clientName": "WEB", "clientVersion": "2.20250101.00.00", "hl": "en", "gl": "US"}},
        "browseId": channel_id,
        "params": ABOUT_PARAMS,
    });
    let res = http
        .post(format!("https://www.youtube.com/youtubei/v1/browse?key={KEY}&prettyPrint=false"))
        .header("content-type", "application/json")
        .body(body.to_string())
        .send()
        .await
        .ok()?;
    if !res.status().is_success() {
        return None;
    }
    let text = res.text().await.ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let simple = v
        .pointer("/header/c4TabbedHeaderRenderer/subscriberCountText/simpleText")
        .or_else(|| v.pointer("/contents/twoColumnBrowseResultsRenderer/tabs/0/tabRenderer/content/aboutChannelViewModel/subscriberCountText/simpleText"))
        .and_then(|s| s.as_str());
    if let Some(s) = simple {
        return parse_count(s);
    }
    // Fall back to the first "N subscribers" string anywhere in the payload: the field name moves
    // between clients and a missing field is not a reason to lose a number that is on the page.
    let needle = "\"subscriberCountText\"";
    let at = text.find(needle)?;
    let window = &text[at..(at + 400).min(text.len())];
    let slim;
    let s = if let Some(p) = window.find("\"label\":\"") {
        let from = &window[p + 9..];
        let end = from.find('"')?;
        slim = from[..end].to_string();
        slim.as_str()
    } else if let Some(p) = window.find("\"simpleText\":\"") {
        let from = &window[p + 14..];
        let end = from.find('"')?;
        slim = from[..end].to_string();
        slim.as_str()
    } else {
        return None;
    };
    parse_count(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_are_read_from_the_way_the_platforms_print_them() {
        assert_eq!(parse_count("1,234 followers"), Some(1234));
        assert_eq!(parse_count("208K subscribers"), Some(208_000));
        assert_eq!(parse_count("1.2M subscribers"), Some(1_200_000));
        assert_eq!(parse_count("1.5 billion subscribers"), Some(1_500_000_000));
        assert_eq!(parse_count("12.3 thousand followers"), Some(12_300));
        assert_eq!(parse_count("595301"), Some(595_301));
        assert_eq!(parse_count("208 thousand subscribers"), Some(208_000));
        assert_eq!(parse_count("no number here"), None);
        assert_eq!(parse_count(""), None);
        assert_eq!(parse_count("0 followers"), Some(0));
    }

    #[test]
    fn a_youtube_channel_id_keeps_its_case() {
        assert_eq!(
            youtube_channel_id("https://www.youtube.com/channel/UCXaJXxhfNfWnhP2szUiA5nw"),
            Some("UCXaJXxhfNfWnhP2szUiA5nw".to_string())
        );
        assert_eq!(
            youtube_channel_id("https://www.youtube.com/channel/UCXaJXxhfNfWnhP2szUiA5nw/videos"),
            Some("UCXaJXxhfNfWnhP2szUiA5nw".to_string())
        );
        assert_eq!(youtube_channel_id("https://www.youtube.com/@someone"), None);
        assert_eq!(youtube_channel_id("https://example.com/channel/UCXaJXxhfNfWnhP2szUiA5nw"), None);
    }
}
