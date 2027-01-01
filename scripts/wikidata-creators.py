#!/usr/bin/env python3
"""Wikidata -> a staging CSV in the shape scripts/creator-sources/import.sql loads (D67).

Every human on Wikidata who has an occupation in CREATOR_OCCUPATIONS *and* at least one handle on
X, Instagram, TikTok, YouTube or Twitch. The wiki half of the web: a public, machine-readable
registry of creators, so the catalogue gains the non-adult verticals it never had (youtube, gaming,
social) without a crawl of anybody's site.

    python3 scripts/wikidata-creators.py --taken /tmp/existing-handles.txt --out /tmp/stage-wikidata.csv

The staging CSV is the SAME shape build.py writes (handle, display_name, bio, accent, avatar_url,
vertical, tags, links), so the same import.sql loads it — one loader, two sources.

License note: Wikidata is CC0. Each row keeps the QID in the bio so an edit on Wikidata can be
traced back.
"""
import argparse
import csv
import hashlib
import json
import re
import sys
import time
import urllib.parse
import urllib.request

ENDPOINT = "https://query.wikidata.org/sparql"
AGENT = "orbital-creator-import/1.0 (https://orbital.polarisocial.xyz)"

# QID -> (name, vertical). The vertical is decided HERE, not from a label: the label service
# does not survive GROUP BY, and a missing label would silently file every YouTuber as "social".
CREATOR_OCCUPATIONS = {
    "Q17125263": ("YouTuber", "youtube"),
    "Q94791573": ("TikToker", "social"),
    "Q57414145": ("online streamer", "gaming"),
    "Q50279140": ("Twitch streamer", "gaming"),
    "Q2045208": ("internet celebrity", "social"),
    "Q488111": ("pornographic film actor", "nsfw"),
    "Q110990999": ("Instagrammer", "social"),
    "Q4110598": ("vlogger", "youtube"),
    "Q2906862": ("influencer", "social"),
}

# platform key, SPARQL var, URL template, link label, icon
PLATFORMS = [
    ("x", "x", "https://x.com/{}", "X", "x"),
    ("instagram", "ig", "https://instagram.com/{}", "Instagram", "camera"),
    ("tiktok", "tt", "https://www.tiktok.com/@{}", "TikTok", "music"),
    ("youtube", "ytc", "https://www.youtube.com/{}", "YouTube", "youtube"),
    ("twitch", "tw", "https://twitch.tv/{}", "Twitch", "twitch"),
]

QUERY = """
SELECT ?item ?itemLabel ?desc (GROUP_CONCAT(DISTINCT ?occ; separator="|") AS ?occs)
       ?x ?ig ?tt ?ytc ?tw
WHERE {
  VALUES ?occ { %s }
  ?item wdt:P31 wd:Q5 ; wdt:P106 ?occ .
  OPTIONAL { ?item wdt:P2002 ?x }
  OPTIONAL { ?item wdt:P2003 ?ig }
  OPTIONAL { ?item wdt:P7085 ?tt }
  OPTIONAL { ?item wdt:P2397 ?ytc }
  OPTIONAL { ?item wdt:P6973 ?tw }
  FILTER(BOUND(?x) || BOUND(?ig) || BOUND(?tt) || BOUND(?ytc) || BOUND(?tw))
  OPTIONAL { ?item schema:description ?desc FILTER(LANG(?desc) = "en") }
  SERVICE wikibase:label { bd:serviceParam wikibase:language "en". }
}
GROUP BY ?item ?itemLabel ?desc ?x ?ig ?tt ?ytc ?tw
ORDER BY ?item
LIMIT %d OFFSET %d
"""

HANDLE_OK = re.compile(r"^[A-Za-z0-9][A-Za-z0-9._-]{1,63}$")
SITE_HANDLE_OK = re.compile(r"^[a-z0-9][a-z0-9.-]{1,29}$")


def sparql(offset: int, limit: int) -> list[dict]:
    q = QUERY % (" ".join("wd:" + o for o in CREATOR_OCCUPATIONS), limit, offset)
    url = ENDPOINT + "?" + urllib.parse.urlencode({"query": q, "format": "json"})
    req = urllib.request.Request(url, headers={"User-Agent": AGENT})
    for attempt in range(4):
        try:
            with urllib.request.urlopen(req, timeout=180) as r:
                return json.load(r)["results"]["bindings"]
        except Exception as e:  # rate limit / timeout: back off and retry
            if attempt == 3:
                raise
            print(f"  retry after {e}", file=sys.stderr)
            time.sleep(5 * (attempt + 1))
    return []


def clean_handle(raw: str) -> str | None:
    h = (raw or "").strip().lstrip("@").strip("/")
    if not h or not HANDLE_OK.match(h):
        return None
    return h


def site_handle(base: str, taken: set[str], qid: str) -> str:
    """A users.handle the site accepts (2-30 chars of [a-z0-9.-]) that no one holds yet."""
    b = re.sub(r"[^a-z0-9.-]+", "-", base.lower()).strip("-.")
    if len(b) < 2:
        b = "creator-" + b
    b = b[:24].rstrip("-.")
    if b not in taken:
        return b
    suffix = "-" + qid.rsplit("Q", 1)[-1]
    candidate = (b[: 30 - len(suffix)] + suffix).rstrip("-.")
    return candidate


def occ_names(raw: str) -> list[str]:
    """The occupation URIs Wikidata returned -> names, in priority order (nsfw first)."""
    qids = [u.rsplit("/", 1)[-1] for u in raw.split("|") if u]
    return [CREATOR_OCCUPATIONS[q][0] for q in qids if q in CREATOR_OCCUPATIONS]


def vertical_for(raw: str) -> str:
    """Adult wins over everything (an adult performer must never land in an SFW vertical), then
    streaming, then video, then the feed-native vertical."""
    order = ["nsfw", "gaming", "youtube", "social"]
    vs = [CREATOR_OCCUPATIONS[q][1] for q in (u.rsplit("/", 1)[-1] for u in raw.split("|") if u)
          if q in CREATOR_OCCUPATIONS]
    for v in order:
        if v in vs:
            return v
    return "social"


def tags_for(occs: list[str], platform_keys: list[str]) -> list[str]:
    tags = []
    for o in occs:
        slug = re.sub(r"[^a-z0-9]+", "-", o.lower()).strip("-")
        if slug and slug not in tags:
            tags.append(slug)
    for p in platform_keys:
        if p not in tags:
            tags.append(p)
    return tags[:8]


def accent_for(handle: str) -> str:
    palette = ["#7c5cff", "#3ec7a0", "#f2a65a", "#5aa9f2", "#f25aa9", "#c8f25a", "#f2735a",
               "#5af2e0", "#a95af2", "#f2d75a"]
    h = int(hashlib.sha256(handle.encode()).hexdigest()[:8], 16)
    return palette[h % len(palette)]


def row_from(binding: dict, taken: set[str], used: set[str]) -> dict | None:
    qid = binding["item"]["value"].rsplit("/", 1)[-1]
    name = binding.get("itemLabel", {}).get("value", "").strip()
    if not name or name == qid or name.startswith("Q"):
        return None
    handles = {}
    for key, var, _tmpl, _label, _icon in PLATFORMS:
        h = clean_handle(binding.get(var, {}).get("value", ""))
        if h:
            handles[key] = h
    if not handles:
        return None

    base = handles.get("x") or handles.get("instagram") or handles.get("tiktok") or handles.get("youtube") or ""
    if base == handles.get("youtube") and base.startswith("UC"):
        base = "yt-" + base[2:10]
    handle = site_handle(base, taken | used, qid)
    if not SITE_HANDLE_OK.match(handle):
        return None
    used.add(handle)

    links = []
    for key, _var, tmpl, label, icon in PLATFORMS:
        h = handles.get(key)
        if not h:
            continue
        if key == "youtube":
            url = ("https://www.youtube.com/channel/" + h) if h.startswith("UC") else ("https://www.youtube.com/@" + h)
        else:
            url = tmpl.format(h)
        links.append({"url": url, "label": label, "icon": icon})

    occs = occ_names(binding.get("occs", {}).get("value", ""))
    vertical = vertical_for(binding.get("occs", {}).get("value", ""))
    desc = binding.get("desc", {}).get("value", "").strip()
    bio = desc or (" / ".join(occs[:3]) if occs else "Creator")
    bio = (bio[:220] + (" — Wikidata " + qid if len(bio) <= 210 else "")).strip()
    return {
        "handle": handle,
        "display_name": name[:80],
        "bio": bio,
        "accent": accent_for(handle),
        "avatar_url": "",
        "vertical": vertical,
        "tags": json.dumps(tags_for(occs, list(handles))),
        "links": json.dumps(links),
    }


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default="/tmp/stage-wikidata.csv")
    ap.add_argument("--taken", default="", help="file of existing users.handle values, one per line")
    ap.add_argument("--limit", type=int, default=0, help="stop after N rows (for a probe)")
    ap.add_argument("--page", type=int, default=1500)
    ap.add_argument("--qids", default="", help="txt file of QIDs, only those (re-run a slice)")
    args = ap.parse_args()

    taken = set()
    if args.taken:
        with open(args.taken) as f:
            taken = {line.strip() for line in f if line.strip()}
    only = set()
    if args.qids:
        with open(args.qids) as f:
            only = {line.strip() for line in f if line.strip()}

    used: set[str] = set()
    rows: list[dict] = []
    seen_qids: set[str] = set()
    offset = 0
    while True:
        page = sparql(offset, args.page)
        for b in page:
            qid = b["item"]["value"].rsplit("/", 1)[-1]
            if qid in seen_qids:
                continue
            seen_qids.add(qid)
            if only and qid not in only:
                continue
            row = row_from(b, taken, used)
            if row:
                rows.append(row)
                if args.limit and len(rows) >= args.limit:
                    break
        print(f"  offset {offset}: {len(page)} binding(s), {len(rows)} row(s)", file=sys.stderr)
        if len(page) < args.page or (args.limit and len(rows) >= args.limit):
            break
        offset += args.page
        time.sleep(1)

    # No header row and \n line ends: this is the file build.py writes and import.sql \copy's,
    # which does not take a HEADER option.
    cols = ["handle", "display_name", "bio", "accent", "avatar_url", "vertical", "tags", "links"]
    with open(args.out, "w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        for r in rows:
            w.writerow([r[c] for c in cols])
    by_vertical: dict[str, int] = {}
    for r in rows:
        by_vertical[r["vertical"]] = by_vertical.get(r["vertical"], 0) + 1
    print(f"wrote {len(rows)} row(s) to {args.out}: {by_vertical}")

    taken_out = args.out.rsplit(".", 1)[0] + "-qids.txt"
    with open(taken_out, "w") as f:
        f.write("\n".join(sorted(seen_qids - set())))
    print(f"qids -> {taken_out}")


if __name__ == "__main__":
    main()
