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

/// YouTube's public web client: the About tab of a channel (browseId + about params). The count
/// comes from `subscriberCountText` when this client shape carries it, and from the About panel's
/// `metadataParts` string ("13.7K subscribers") when it does not — both appear in the wild.
/// `None` when the call is blocked, the channel is gone, or the count is hidden.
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
    youtube_count_from_json(&text)
}

/// Read the subscriber count out of a YouTube browse payload: the explicit field first, then any
/// string literal that is exactly "<number> ... subscribers" (the About panel's metadata row and
/// its accessibility label are both such strings).
pub fn youtube_count_from_json(text: &str) -> Option<i64> {
    if let Ok(v) = serde_json::from_str::<serde_json::Value>(text) {
        if let Some(s) = v
            .pointer("/header/c4TabbedHeaderRenderer/subscriberCountText/simpleText")
            .or_else(|| v.pointer("/header/pageHeaderViewModel/metadata/metadataRows/0/metadataParts/0/text/content"))
            .and_then(|s| s.as_str())
        {
            if let Some(n) = parse_count(s) {
                return Some(n);
            }
        }
    }
    let needle = " subscribers";
    let mut from = 0usize;
    while let Some(rel) = text[from..].find(needle) {
        let at = from + rel;
        // A clean "<count> subscribers" literal: the string closes right after the word.
        if text[at + needle.len()..].starts_with('"') {
            if let Some(open) = text[..at].rfind('"') {
                let candidate = &text[open + 1..at];
                if let Some(n) = parse_count(candidate) {
                    return Some(n);
                }
            }
        }
        from = at + 1;
    }
    None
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
    fn a_youtube_payload_yields_its_subscriber_count_in_the_shapes_it_arrives() {
        // The About panel's metadata row (the shape a live browse call returned for a creator).
        let about = r#"{"contents":{"twoColumnBrowseResultsRenderer":{"tabs":[{"tabRenderer":{"content":{"aboutChannelViewModel":{"metadataParts":[{"text":{"content":"13.7K subscribers"},"accessibilityLabel":"13.7 thousand subscribers"},{"text":{"content":"1.4K videos"}}]}}}}]}}}"#;
        assert_eq!(youtube_count_from_json(about), Some(13_700));
        // The older explicit field.
        let field = r#"{"header":{"c4TabbedHeaderRenderer":{"subscriberCountText":{"simpleText":"208K subscribers"}}}}"#;
        assert_eq!(youtube_count_from_json(field), Some(208_000));
        // The order with a space and a JSON-ish payload that names a number without the word.
        let none = r#"{"header":{"c4TabbedHeaderRenderer":{"title":"Just a channel"}}}"#;
        assert_eq!(youtube_count_from_json(none), None);
        // A hidden count: the panel has no subscriber row at all.
        let hidden = r#"{"contents":{"aboutChannelViewModel":{"metadataParts":[{"text":{"content":"42 videos"}}]}}}"#;
        assert_eq!(youtube_count_from_json(hidden), None);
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
