//! Location at country granularity (D71): the only granularity the sources actually publish.
//!
//! The stash-box crawl wrote the performer's `country` (ISO-2, e.g. `US`) into the bio as the
//! sentence `Based in US.` — 38,177 of 62,317 members carry it, and until now it was prose nobody
//! could filter on. Location is never guessed and never finer than a country: no coordinates, no
//! city, nothing an IP could pin. A country that is not in the bio stays NULL ("not known").
//!
//! Regions are static lists of ISO-2 codes so "Europe" needs no database.

/// The phrase `scripts/creator-sources/build.py` writes into a bio: `Based in <ISO-2>.`
/// The single definition of it — the SQL backfill and the Rust parser both read this.
pub const BASED_IN_SQL: &str = r"Based in ([A-Z]{2})\.";

/// `Based in ES.` → `Some("ES")`. Accepts the phrase anywhere in the text, case-insensitive on the
/// words, and requires two ASCII letters followed by a full stop so a sentence such as
/// "Based in the USA." does not become a code.
pub fn parse_country(text: &str) -> Option<String> {
    let lower = text.to_lowercase();
    let mut from = 0usize;
    while let Some(rel) = lower[from..].find("based in ") {
        let after = from + rel + "based in ".len();
        let rest = &text[after.min(text.len())..];
        let mut chars = rest.chars();
        let a = chars.next()?;
        let b = chars.next()?;
        let dot = chars.next()?;
        if a.is_ascii_alphabetic() && b.is_ascii_alphabetic() && dot == '.' {
            return Some(format!("{a}{b}").to_uppercase());
        }
        from = after;
    }
    None
}

/// The regions a reader may pick, in the order the select shows them.
pub const REGIONS: &[(&str, &str)] = &[
    ("eu", "Europe"),
    ("na", "North America"),
    ("latam", "Latin America"),
    ("asia", "Asia"),
    ("africa", "Africa"),
    ("oceania", "Oceania"),
];

/// Europe (ISO-2). RU is on both sides of the Urals and is placed here, the usual convention.
const EUROPE: &[&str] = &[
    "AD", "AL", "AT", "BA", "BE", "BG", "BY", "CH", "CY", "CZ", "DE", "DK", "EE", "ES", "FI", "FR",
    "GB", "GR", "HR", "HU", "IE", "IS", "IT", "LI", "LT", "LU", "LV", "MC", "MD", "ME", "MK", "MT",
    "NL", "NO", "PL", "PT", "RO", "RS", "RU", "SE", "SI", "SK", "SM", "TR", "UA", "VA", "XK",
];
const NORTH_AMERICA: &[&str] = &["US", "CA", "MX", "GL", "BM", "PM"];
const LATAM: &[&str] = &[
    "MX", "BZ", "GT", "HN", "SV", "NI", "CR", "PA", "CU", "DO", "HT", "JM", "TT", "PR", "BS", "BB",
    "AR", "BO", "BR", "CL", "CO", "EC", "GY", "PY", "PE", "SR", "UY", "VE",
];
const ASIA: &[&str] = &[
    "AF", "AM", "AZ", "BD", "BH", "BN", "BT", "CN", "GE", "HK", "ID", "IL", "IN", "IQ", "IR", "JO",
    "JP", "KG", "KH", "KP", "KR", "KW", "KZ", "LA", "LB", "LK", "MM", "MN", "MO", "MV", "MY", "NP",
    "OM", "PH", "PK", "QA", "SA", "SG", "SY", "TH", "TJ", "TM", "TR", "TW", "UZ", "VN", "YE",
];
const AFRICA: &[&str] = &[
    "AO", "BF", "BI", "BJ", "BW", "CD", "CF", "CG", "CI", "CM", "CV", "DJ", "DZ", "EG", "EH", "ER",
    "ET", "GA", "GH", "GM", "GN", "GQ", "GW", "KE", "KM", "LR", "LS", "LY", "MA", "MG", "ML", "MR",
    "MU", "MW", "MZ", "NA", "NE", "NG", "RE", "RW", "SC", "SD", "SL", "SN", "SO", "SS", "ST", "SZ",
    "TD", "TG", "TN", "TZ", "UG", "ZA", "ZM", "ZW",
];
const OCEANIA: &[&str] = &["AU", "NZ", "FJ", "PG", "SB", "VU", "WS", "TO", "KI", "FM", "MH", "PW", "NR", "TV"];

/// The ISO-2 codes of a region slug (`eu`, `latam`, …), or None for an unknown slug.
pub fn region_codes(region: &str) -> Option<&'static [&'static str]> {
    match region.trim().to_ascii_lowercase().as_str() {
        "eu" | "europe" => Some(EUROPE),
        "na" | "north-america" => Some(NORTH_AMERICA),
        "latam" | "latin-america" => Some(LATAM),
        "asia" => Some(ASIA),
        "africa" => Some(AFRICA),
        "oceania" => Some(OCEANIA),
        _ => None,
    }
}

/// A readable name for a country code where one is known, else the code itself.
pub fn country_label(code: &str) -> String {
    const NAMES: &[(&str, &str)] = &[
        ("US", "United States"), ("GB", "United Kingdom"), ("JP", "Japan"), ("BR", "Brazil"),
        ("CA", "Canada"), ("RU", "Russia"), ("DE", "Germany"), ("CO", "Colombia"), ("ES", "Spain"),
        ("FR", "France"), ("AU", "Australia"), ("IT", "Italy"), ("MX", "Mexico"), ("AR", "Argentina"),
        ("PL", "Poland"), ("IN", "India"), ("NL", "Netherlands"), ("SE", "Sweden"), ("KR", "South Korea"),
        ("CN", "China"), ("PH", "Philippines"), ("CZ", "Czechia"), ("HU", "Hungary"), ("RO", "Romania"),
        ("UA", "Ukraine"), ("CL", "Chile"), ("VE", "Venezuela"), ("PE", "Peru"),
        ("TH", "Thailand"), ("ID", "Indonesia"), ("PT", "Portugal"), ("BE", "Belgium"), ("CH", "Switzerland"),
        ("AT", "Austria"), ("DK", "Denmark"), ("NO", "Norway"), ("FI", "Finland"), ("IE", "Ireland"),
        ("GR", "Greece"), ("TR", "Türkiye"), ("IL", "Israel"), ("ZA", "South Africa"), ("NG", "Nigeria"),
        ("NZ", "New Zealand"), ("SG", "Singapore"), ("MY", "Malaysia"), ("VN", "Vietnam"), ("TW", "Taiwan"),
        ("HK", "Hong Kong"), ("EC", "Ecuador"), ("UY", "Uruguay"), ("PY", "Paraguay"), ("BO", "Bolivia"),
        ("CR", "Costa Rica"), ("PA", "Panama"), ("DO", "Dominican Republic"), ("CU", "Cuba"), ("PR", "Puerto Rico"),
    ];
    NAMES
        .iter()
        .find(|(c, _)| *c == code)
        .map(|(_, n)| n.to_string())
        .unwrap_or_else(|| code.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_country_is_read_only_from_the_phrase_the_crawl_wrote() {
        assert_eq!(parse_country("Trans performer. 12 scenes catalogued. Based in ES."), Some("ES".into()));
        assert_eq!(parse_country("Based in US."), Some("US".into()));
        assert_eq!(parse_country("based in gb. and elsewhere"), Some("GB".into()));
        // Not a code: a name, a sentence, or no full stop.
        assert_eq!(parse_country("Based in the USA."), None);
        assert_eq!(parse_country("Based in Spain"), None);
        assert_eq!(parse_country("Lives in Madrid"), None);
        assert_eq!(parse_country(""), None);
    }

    #[test]
    fn a_region_is_a_static_list_of_codes() {
        assert!(region_codes("eu").unwrap().contains(&"ES"));
        assert!(region_codes("Europe").unwrap().contains(&"DE"));
        assert!(region_codes("latam").unwrap().contains(&"BR"));
        assert!(region_codes("na").unwrap().contains(&"US"));
        assert!(region_codes("asia").unwrap().contains(&"JP"));
        assert!(region_codes("oceania").unwrap().contains(&"AU"));
        assert_eq!(region_codes("mars"), None);
    }

    #[test]
    fn a_label_falls_back_to_the_code() {
        assert_eq!(country_label("ES"), "Spain");
        assert_eq!(country_label("ZZ"), "ZZ");
    }
}
