<!-- uniform-docs: refusals and decision register; current state -> docs/STATUS.md -->
> Refusals and the decision register: the original repo record is retained below unchanged. 0 ADR records under `docs/adr/` were counted 2026-11-26. Current state is `docs/STATUS.md`; do not add a second status list here.

# Decisions

Short records of the choices that are expensive to reverse. Each one names the alternative that
was rejected, because the alternative is what a future reader will propose again.

## D1 — Rank by distinct visitors, not by clicks

**Context.** The leaderboard is the product, so whatever it counts is what members will optimise.
A raw click counter costs one `curl` per second to inflate.

**Decision.** Every click writes a `source_hits` row carrying a `session_hash` (an HMAC of the
visitor cookie, not an IP). Top counts *distinct sessions per profile*; Trending counts distinct
sessions inside the trailing window.

**Consequences.** A refresh loop buys nothing, so the cheap attack is gone. A session farm is still
possible — that is what D4's trust multiplier and the proposed anomaly detection address. Clicks
are still stored, and shown beside distinct visitors, because "12 clicks from 3 people" is a
different signal from "12 clicks from 12 people" and both are worth seeing.

## D2 — Two surfaces, one process *(superseded by D9)*

**Context.** Adult profiles must not appear beside all-ages ones. CSS is not a wall: a crawler, a
link preview or a reader without the stylesheet sees everything.

**Decision.** The `Host` header decides the surface before any handler runs. One binary, one port,
one database; `orbital.polarisocial.xyz` serves the SFW directory and `orbitalnsfw.polarisocial.xyz`
serves the adult one behind `/gate`, with `X-Robots-Tag: noindex` and an empty sitemap.

**Consequences.** Nothing to keep in sync, and no way for a page to render the wrong list — the
middleware decides before rendering, so a bug in a template cannot leak. The adult hostname is
`orbitalnsfw.polarisocial.xyz` rather than `nsfw.orbital.polarisocial.xyz` because Cloudflare's
Universal SSL covers one label; the two-level name fails the TLS handshake with no certificate and
no useful error.

**Why it was retired.** Read D9. In short: the directory stores a URL and a label, never media, so
there was no adult content for a wall to hold back — only an adult *category*, which the destination
site already gates. The wall cost a second hostname, a second cookie jar, a split sitemap, and one
real bug (the `X-Robots-Tag` check matched a `nsfw.` prefix and never fired for the real host, so a
crawler could index the surface the middleware believed it was hiding).

## D3 — Server-rendered public pages, SPA only where it earns its weight

**Context.** A directory of links is read on phones, on slow connections, and by unfurlers.

**Decision.** Every public page is HTML from the server (Askama-style rendering in `src/render.rs`,
`templates/*.html`). The only JavaScript application is the member dashboard at `/app/`, and its
assets — like every template and the CSS — are embedded in the binary with `rust-embed`.

**Consequences.** A profile link unfurls correctly, a profile is readable with JS disabled, and
"deployed" means "built": there is no on-disk frontend bundle to go stale. The cost is that
interactive edits need the dashboard; a profile cannot be edited in place.

## D4 — Trending is velocity × recency boost × trust

```
trending = (distinct_visitors_7d / max_in_vertical)
         × (1 + 0.15 × (1 / log2(account_age_days + 2)))
         × trust_multiplier(TL0 0.5, TL1 0.8, TL2 1.0, TL3 1.1)
```

**Context.** An all-time counter is a monument to whoever arrived first; a naive 7-day window is a
monument to whoever arrived first *and* is still posting.

**Decision.** Normalise the window against the vertical's own maximum, add a logarithmic boost that
is meaningful in week one and negligible by month two, and multiply by trust.

**Consequences.** New members can rise, and the boost cannot be farmed into permanence because it
decays. Trust is set by verification (D7), so the multiplier is anchored in something a sockpuppet
cannot manufacture quickly.

## D5 — Verticals are a curated enum; tags are freeform

**Context.** Freeform tags make discovery a spelling problem ("game-dev", "gamedev", "games"), and a
directory whose categories are whatever members typed has no leaderboard worth reading.

**Decision.** Ten starting verticals (`gaming`, `podcasters`, `youtube`, `music`, `art`, `dev`,
`writers`, `vtubers`, `indie-web`, `nsfw`) are a database table with a slug; a profile has one
primary vertical and up to two secondaries. Freeform taste tags still exist (3–10) for the
similar-profiles score, not for navigation.

**Consequences.** Every leaderboard compares like with like. Expanding the list needs a migration or
the proposed TL3 proposal + quorum flow; it is not a form field. The enum is also what makes the
`nsfw` vertical a real boundary rather than a label someone can mistype.

## D6 — One transport for posting, shared with everything else

**Context.** Two implementations of the same API is the bug: they drift, and the one you are not
reading is the one that breaks.

**Decision.** Announcements go out through the `socialite` crate's `socialctl` (Bluesky, Mastodon,
Lemmy, and eight more providers), configured from `~/.config/socialite/accounts.toml`. Orbital
itself never speaks to a social API.

**Consequences.** A credential lives in one place and a provider is written once. When the daily
repost needed a refresh (unrepost + repost, because a repost keeps its original timestamp), the
capability went into the crate rather than into a script beside it.

## D7 — Verification is a token you publish

**Context.** A directory of handles that anyone can claim proves nothing: impersonation costs one
form submission.

**Decision.** A member gets a `verify_token`, puts `orbital-verify:<token>` in their Bluesky bio, and
the server reads the public profile through the AppView to confirm it. Verifying sets the trust
level that D4's multiplier uses.

**Consequences.** Trust is anchored in an identity the member already controls elsewhere, without
Orbital holding an OAuth grant for anyone. The limitation is honest: only Bluesky is verifiable
today, so a self-hosted identity is second class until the proposed domain-claim flow exists.

## D8 — The SFW surface never links an adult property *(narrowed by D9)*

**Context.** The two accounts (`@criticalnexus`, `@steeltitan`) and the two hostnames exist to keep
audiences apart. A single cross-link defeats both.

**Decision.** The SFW profile lists only SFW sites; adult properties live on the adult account and
carry no SFW footer. The check is mechanical: the SFW page's bytes are grepped for the adult
hostnames, and the adult page's for the SFW ones.

**Narrowed by D9.** With one surface, this is a *profile* convention for `@criticalnexus`, not a
rule the platform enforces — a member may list whatever they choose, adult or not. The mechanical
grep still applies to `@criticalnexus`'s page and to the footer script, because that account's whole
value is being safe to open at work.

**Consequences.** Some traffic is left on the table by design. A reader who wants both has to find
them separately, which is the point.

## D9 — One surface: `nsfw` is a vertical, not a wall

**Context.** D2 put adult profiles behind a second hostname and an age gate. The premise was that
adult listings must not sit beside all-ages ones. Two measurements undermined it, and one incident
did:

- The schema has no media column. A link is `url`, `label`, `icon`, `position`. The platform hosts
  no adult content at all, so the gate protected a category name, not a corpus.
- The gate was enforced in one place and *encoded* in five others (`visible()`, `verticals()`,
  `all_members()`, the sitemap, the feeds) — five places for a rule to be forgotten, and one of them
  already was: `X-Robots-Tag` compared against a `nsfw.` prefix, never matched
  `orbitalnsfw.polarisocial.xyz`, and shipped.

**Decision.** One hostname, one surface. `nsfw` is a row in `verticals` like `gaming`; any profile
may hold it as a primary or a secondary and appears in the directory, the leaderboards, the search,
the feeds and the sitemap on the same terms as everyone else. There is no age gate, no second
cookie, no `X-Robots-Tag`, and no `Host`-dependent behaviour anywhere. Age verification belongs to
the destination site, reachable only by an explicit click on a link.

**Consequences, recorded honestly.**

- The all-ages surface now contains the words its members choose, including adult-vertical labels.
  Where D2 could claim "zero adult strings on this host", D9 cannot. That is the price of the
  decision, not an oversight: the mitigation is a content policy (no imagery, no explicit labels),
  not a hostname.
- A reader who wants the adult side blocked can no longer block one hostname. That lever is gone;
  blocking the directory also blocks the all-ages parts. This was the strongest argument for D2 and
  it was overruled deliberately.
- Search classification is now a domain-wide risk rather than a per-host one. Keeping labels
  descriptive-but-not-explicit and never storing images is what keeps the domain out of adult
  classification.
- Reversal is one-way in practice: if thumbnails or uploads ever arrive, a wall has to be rebuilt
  onto an already-classified domain rather than starting clean.
- `orbitalnsfw.polarisocial.xyz` keeps answering with a 301 to the same path on the main host, so
  links already shared are not orphaned.

## D10 — A link's health is recorded, and a failed HEAD is not evidence

**Context.** The directory sells one thing: links that work. Nothing recorded whether a URL
resolved, so a dead link looked exactly like a live one until a visitor clicked it and found out.

**Decision.** `links` carries `last_status`, `last_checked` and `fail_count`. A daily checker walks
the directory oldest-checked-first, asks each URL, and records what it saw. The profile shows a
muted card with the reason at three consecutive failures; a success resets the count.

**Consequences.** Three things were learned the hard way and are now rules:

- **A failing HEAD proves nothing.** Measured in production on the first run: `bsky.app` answers
  `HEAD /profile/<handle>` with 404 and `GET` with 200, so the checker marked two live profiles as
  broken. Every status that would stop the walk (0, 400, 403, 404, 405, 501) is now confirmed with
  a one-byte ranged `GET`, and only the GET's answer counts.
- **A link checker is an SSRF gadget.** Member-supplied URLs point at whatever the member likes,
  including `http://127.0.0.1:8041/healthz`. Loopback, private, link-local, carrier-NAT and
  cloud-metadata addresses are refused, the guard is re-applied to every redirect hop (redirects
  are followed by hand, not by the client), and a refusal is recorded as a *skip* that does not
  raise `fail_count` — the member is not punished for our own caution.
- **A counter, not a flag.** Sites go down for an hour. A boolean would have needed a moderator to
  clear it; a counter clears itself.

## D11 — Referrer host only

**Context.** `source_hits` recorded which of our pages a click came from (`surface`) and nothing
about where the visitor came from, so "did the Bluesky announcement or the Mastodon one work" was
unanswerable.

**Decision.** A click stores the *host* of the `Referer` header, lowercased, alphanumerics plus
dots and hyphens, truncated at 100 characters, and nothing else. Our own hosts are dropped (an
internal navigation is not an attribution), and the dashboard shows the result as
`by_referrer`, where a missing referrer reads `direct`.

**Consequences.** The useful question gets an answer and the dangerous one stays unanswerable by
construction: we never learn the path a visitor was on, the post they clicked, or the query they
searched. Many apps strip `Referer` entirely, so `direct` will be large and it means "unknown",
not "typed the URL".

## D12 — A public read API, and an MCP server that is only a client of it

**Context.** The rankings and the directory are worth building on only if someone else can read
them, and the first consumer turned out to be an agent: Hermes, through MCP. Two ways to expose it —
an MCP server that talks to Postgres directly, or one that talks to a public HTTP API.

**Decision.** `/api/v1` is the surface: read-only, unauthenticated, 60-second cache, and the same
facts the HTML pages show. The MCP server (`mcp/orbital_mcp.py`) is a thin client of it and holds no
credentials. Write access stays on the session-cookie API until member tokens exist.

**Consequences.**

- One place decides what is public. An MCP tool cannot leak a hidden member, because the endpoint
  it calls already 404s for one — and that is asserted, not assumed: removing the hidden check
  turns the API test red.
- The server runs anywhere the site is reachable, which is what let it run on this workstation
  against production without database access.
- `api_tokens` still does not exist, so no MCP tool writes, and the honest tool list is seven reads
  rather than a write API wearing a read-only label.

## D13 — The read API carries no identity

**Context.** D12 published `/api/v1` with `Cache-Control: public, max-age=60`. The middleware that
mints the visitor cookie did not know about it, so every API response carried
`Set-Cookie: orbital_v=…`. Measured in production: `cf-cache-status: DYNAMIC` on a response that
claimed a 60-second cache, and nginx refused to cache it for the same reason. The advertised cache
lifetime was a lie, and every scrape became an origin hit.

**Decision.** No `Set-Cookie` under `/api/v1/`. HTML pages still mint the visitor id, because view
deduplication depends on it.

**Consequences.**

- The response is now cacheable by Cloudflare and by any intermediary that respects
  `Cache-Control` — which is what makes a public read API survivable at all.
- A conditional request reaches the app and gets a real 304, so the validator is worth something.
- There is **no nginx `proxy_cache`** in front of the API, and that is deliberate: a cache in front
  of an ETag answers 200 and never consults it, which turns a conditional request into a full one.
  Cloudflare's edge absorbs the burst; the per-client rate limit (60/min, `CF-Connecting-IP`, 429
  with `Retry-After`) absorbs the abuse.
- View counts and referrer attribution never see API reads. That is correct — an API consumer is not
  a visitor — but it means the numbers on a profile describe the site, not the API.

## D14 — The anonymous preference vector lives in Postgres, not in a cookie

**Context.** SPEC v3 §5 stores the visitor's discovery weights in "an encrypted cookie, 30-day TTL"
and keeps a `PreferenceWeight` table whose identity column is a nullable session hash. Both halves of
that are worse than they look. A cookie is a client-controlled blob: signing it correctly is real
cryptography we would have to write twice (once to sign, once to verify), and anything we get wrong
is a viewer choosing their own ranking weights at best. It is also size-capped — roughly forty tag
weights before browsers start dropping it, which is a silent failure at exactly the point the feature
becomes interesting.

**Decision.** One table, two owners: `preference_weights(owner_kind ∈ {user, visitor}, owner_id, tag,
weight, source)`. The visitor's `owner_id` is a SHA-256 of the existing `orbital_v` cookie, truncated
to 32 hex characters. The cookie keeps doing the only thing it ever did — naming a returning browser.
Nothing about the preference vector is trusted from the client, so nothing needs encrypting.

**Consequences.**

- A visitor who clears cookies loses their lens, and that is the correct amount of loss: the same is
  true of the visitor id itself, and `visitor_profiles` already assumed it.
- Members and anonymous visitors share one code path — `prefs::load` differs only in which owner it
  reads, so "my weights" and "your weights" cannot drift apart.
- The hashed owner is what makes the audience spelling safe: `source_hits.viewer_hash` and
  `preference_weights.owner_id` join, and no query ever returns a cookie value.
- Personalisation is not applied until the fifth page view unless the visitor has explicit weights.
  A list that reshuffles under someone who has seen four pages reads as broken, not tailored.

## D15 — The tuner is a form, not a widget

**Context.** The obvious implementation is a slider panel that `fetch`es `/api/prefs` on mouse-up.

**Decision.** `<details>` + `<form method=post action=/prefs>`, sliders included, no JavaScript.

**Consequences.**

- It works before the SPA has loaded, with JavaScript disabled, and in a text browser — which
  matters because the tuner is the front door for people who have not signed up yet.
- Server-side render means the weights are the ones the ranking will use: there is no second
  representation to drift.
- The cost is a page reload on Apply. For a control a person touches once or twice, that is not a
  cost worth a build step.

## D16 — A token, not a session, is what a script gets

**Context.** The public API is read-only and needs no credential. Writing needed a member's browser
session, which made the MCP server read-only by construction and made "update my links from a
script" impossible.

**Decision.** `POST /api/me/tokens` mints `orb_…` once; only `sha256(salt || token)` is stored, and
`Authorization: Bearer` unlocks `GET/POST/DELETE /api/v1/me/links`.

**Consequences.**

- A database dump cannot be replayed, and a token can be revoked without touching the password.
- Ten live tokens and forty links per member, both refused with a sentence. An API with no ceiling
  is a table with no ceiling.
- The token is shown once. Anyone who loses it revokes it; there is no "show it again" path, because
  that path requires storing the thing that makes it secret.
- The MCP server still exposes only read tools: the API half is done, the Python half is backlog
  (`docs/ROADMAP.md`). Stating that is better than shipping a half-wired client.

## D17 — Three votes decide a vertical, and a merge moves people

**Context.** D4 deferred quorum moderation "until there are enough TL3s to constitute one". The
directory now has enough to test the mechanism, and the taxonomy is the one thing that stays frozen
without a rule.

**Decision.** Any member proposes a vertical or a merge; three TL3 votes accept it; the deciding vote
applies the change inside the same transaction. The owner can decide by hand. A merge moves members
to the target with their tags, re-points their links, and deletes the retired vertical.

**Consequences.**

- The vote that reaches quorum cannot be raced: a second voter either sees `accepted` or gets a
  conflict, never a second merge.
- Nobody leaves the directory when a vertical does, and no primary listing silently becomes a
  secondary one — both of those would be moderated removals dressed as taxonomy.
- Flag adjudication stays with the owner (D4). A quorum over flags would let three accounts remove a
  fourth; a quorum over taxonomy only adds rooms.
- The quorum number lives in code (`governance::QUORUM`) and in the test that votes twice and
  asserts `accepted: false`.

## D18 — An endorsement is a separate term, not a bigger relevance

**Context.** The obvious implementation is `relevance += 0.2 × endorsed_share`. The test written for
it failed: relevance saturates at 1.0 for a member who holds every tag in the viewer's lens, which is
precisely the member an endorsement is meant to distinguish.

**Decision.** Endorsements score as their own additive term, `0.4 × (0.2 × share)`, outside
`relevance`, capped at three endorsements per tag.

**Consequences.**

- The lift is +0.08 against clicks weighted 0.6, so an endorsement refines a lens and cannot replace
  attention. That ratio is the promise the ranking page makes.
- The boost is computed from the member's best-endorsed tag (`max`, not `sum`), so a member with ten
  lightly-endorsed tags is not outranked by one very popular one.
- Endorsements do not apply to the un-tuned order, which stays clicks and visitors. "Honest default"
  means one thing only.

## D19 — A static dictionary, guarded by a test that reads the templates

**Context.** Full i18n needs strings in two languages and templates that ask for them by key. A
runtime catalog (JSON, fluent, gettext) adds a file to deploy and a parser to trust.

**Decision.** A `static` table in `src/i18n.rs` (`(key, en, es)`), `layout.t("key")` in templates, and
a test that greps `templates/` for every `layout.t("…")` and fails if the key is missing. A second
test forbids empty or accidentally-English entries.

**Consequences.**

- Adding a string is one line in one file, and forgetting one is a red test rather than a Spanish
  page with an English sentence in the middle.
- The fallback is a visible `(missing translation)` rather than a blank or a crash: a bug you can
  see in review.
- The templates still carry literal English in their bodies; that is a mechanical backlog, and the
  key test makes the remaining work enumerable rather than a memory exercise.

## D20 — The status page is generated from nginx, not hand-kept

**Context.** "Is the estate up" had no answer that did not involve me being asked. A hard-coded list
of hostnames would drift the first time a site was added.

**Decision.** The deploy writes `static/estate.txt` from the `server_name` directives nginx actually
serves; `/status` probes that list with a 60-second cache and shows code and latency per host.

**Consequences.**

- The page cannot disagree with the network it describes. It also cannot list a host that nginx does
  not serve, which is the failure a hand-kept list hides.
- The first version was wrong in a way that looked like an outage: it kept only the first label of
  each hostname, so every probe asked DNS for `https://ascend` and the page read "0 of 12" while
  every site answered 200. The fix is in the deploy, and the lesson is that a generated list still
  needs its contents checked once.
- Probing is cached and non-blocking per host (a `JoinSet`), so a dead host costs one timeout on a
  minute-stale page, not the whole page.


## D21 — The catalogue is the product: sites are first-class *(scope superseded by D23, D24, D25)*

**Context.** Orbital modelled a member and their outbound links. That is a directory of *people*, and
after a week it held 2 members, 24 links and 19 distinct domains — an empty room. The useful object
for a reader is the *site*: a destination with a category, a health status, the people behind it, and
neighbours that are similar. The owner asked for a catalogue of sites and resources (the shape ThePornDude
has, but extensive and with a graph), including that site's inventory as a small proportion, and for a
mind map of sites.

**Decision.**

1. `sites` is a table of its own; `links.site_id` is a nullable FK filled by canonical domain, so "who
   links here" is a join and not a string comparison.
2. **Proportion is a surface property.** Adult rows are a vertical, carry `noindex`, and are excluded
   from the home page, the map and default search. Row count may be large while every browsable
   surface keeps them a minority.
3. **The adult catalogue stays on this origin** (D9 holds). A second hostname would reintroduce the
   five enforcement points D9 deleted, and the family has since confirmed NSFW as an audience rather
   than a hostname.
4. **The home page leads with sites**; `/members` keeps the people view.
5. **Metadata is fetched, copy is not copied.** Title, description, favicon, category and health for
   every row; a hand-written line only for the top ~200. No descriptions, ratings or category
   structure lifted from a review site.

**Rejected alternatives.**

- *Reuse `links` as the catalogue row.* It is per-member and cascades on member deletion; a site with
  no member owner cannot exist, and deleting an account would delete the catalogue entry.
- *A `creators` table parallel to `users`.* It forks tags, verticals, preferences, the ring, feeds and
  the sitemap. Shell `users` rows (D22) reuse all seven.
- *A separate adult hostname.* See (3).
- *Cap the adult rows to stay a minority by count.* The owner wants that inventory; capping it trades
  a real asset for a ratio that can be enforced on surfaces instead.

**Consequences.**

- Import becomes a product (resumable, provenance, per-row outcome), which is the estate's existing
  pattern — the cross-move the family review already lists for orbital members.
- The link checker stops being a courtesy and becomes the catalogue's quality gate: 5,200 rows at the
  current 500/day limit is an eleven-day pass.
- The domain's classification exposure changes: 5,200 adult listings on the SFW origin is a different
  risk from one adult vertical. Surface exclusion and `noindex` reduce it; nothing eliminates it.
- Extraction of a curated list is a known EU database-right risk, accepted knowingly and limited to
  facts (name, domain, category label) rather than editorial content.

## D22 — A claim is proved, not voted on

**Context.** The owner's proposal was that creators claim their rows and that high-trust members verify
them. The trust body is one person: `trust_level = 3` is the operator, and `vertical_proposals`,
`vertical_votes` and `tag_endorsements` hold 0 rows between them. D4 already recorded the lesson — a
quorum without a population is a form that never closes. A claim is also a weaker signal than a proof:
the source of truth (the person's own page, handle or domain) is fetchable.

**Decision.**

1. Unclaimed people are **shell rows**: `users.password_hash` becomes nullable, `claimed_at` is added,
   and a login guard refuses a null hash. Every existing join keeps working.
2. A claim is **verified mechanically** — a token on the person's own page (fetched, never mailed),
   the existing Bluesky `verify_token` flow, or a DNS TXT record.
3. **A human witness exists only on contest**: a second claimant escalates to one TL2 witness plus a
   24h dispute window. There is no three-TL3 vote for claims.
4. Claim tokens are single-use, expire, and are capped per curator; a claim whose proof disappears
   within 24h is reversed.
5. Claim, dispute and decision are ledger entries (family `polaris-ledger`), not a bespoke table.

**Rejected alternatives.**

- *Three trusted members confirm each claim.* Unimplementable at one TL3, and slower than a proof that
  can be fetched in one request.
- *Email an invitation to the owner.* The estate has no SMTP transport (D7); the proof is pulled from
  the destination, so nothing needs to be delivered.
- *Require an account before claiming.* It adds a password step to the moment of highest intent; the
  claim creates the account instead.

**Consequences.**

- The claim flow works at zero users, which is the only state available today.
- The witness path is exercised only when two people want the same row — rare, and cheap to defer.
- Trust levels keep their meaning for curation and endorsement without becoming an onboarding gate.

## D23 — Anything is an entity, and one identity joins the fediverse

**Context.** D21 made the *site* the first-class object. Within a day the requirement grew: users
should rate and review anything — a person, a website, a film, a book, "and stuff" — and the family's
federation goal needs one identity that another instance can name. A `sites` table plus a `works`
table plus a `people` table would be three review models, three pages and three ranking paths.

**Decision.** One `entities` table with a `kind` column and a **`canonical_key`**: a normalised URL
(`url:https://example.com`) or an external scheme (`imdb:…`, `tmdb:…`, `isbn:…`, `musicbrainz:…`,
`atproto:…`). `same_as` edges merge two keys that describe one thing, non-destructively
(`merged_into` redirect, reviews moved in the same transaction). `kind` is a hint for display and
filtering, never a behaviour switch.

**Rejected alternatives.**

- *Separate tables per kind.* Three review tables, three moderation paths, three ranking queries, and
  a merge problem at every boundary.
- *Internal UUIDs as the identity.* Then no other instance can address our objects and no import can
  be idempotent. The key has to be derivable by a stranger.
- *A pure URL identity.* Films, books and people have no canonical URL we control; `imdb:` and
  `isbn:` are the stable handles that exist.

**Consequences.** The catalogue can be seeded from several sources at once (ThePornDude for adult
sites, OpenLibrary/IMDb for works, member submissions for everything else) with the same importer. It
also means people are reviewable, which is a moderation surface that did not exist before and now has
one report/queue path shared with everything else.

## D24 — The operator writes nothing; users write everything

**Context.** D21 planned a hand-written one-liner for the top ~200 sites. The owner's answer: no
metadata written by the operator, ever — sovereignty is the ability to override, not the duty to
author. The instance is meant to run itself (family P4: operator attention is the scarcest resource).

**Decision.**

1. Every piece of copy is *fetched* (title, description, image, favicon from the page) or *written by
   a user* (reviews, metadata edits). The operator authors none of it.
2. Metadata edits are user content: a diff, an author, a report path, a revert. Any user may edit;
   trust gates how fast an edit applies (TL0–TL1 review queue, TL2+ applies immediately).
3. Reviews carry 1–5 stars for display; **the taste vector is fed by pairwise ballots**, because at
   this scale a comparison between two things is a statement about the chooser while a star is a
   claim about the object.
4. The operator's power is override: hide, revert, suspend a domain, pin a shelf. No obligation to
   produce content, and no surface that goes stale when they stop.

**Rejected alternatives.**

- *Operator-curated editorial copy.* It does not scale, it makes the operator the bottleneck, and at
  zero audience it is work for nobody. It is also the one thing that would make the catalogue a
  review site with a single reviewer.
- *Stars as the taste signal.* A five-point scale collapses to "everything is 4" as soon as people
  like a site; a pairwise choice cannot be inflated the same way.

**Consequences.** The empty state is now "no reviews yet" rather than "no copy", which is honest and
which the ballot loop can fill without the operator. Legal exposure for user reviews (defamation,
illegal content) becomes a real moderation surface, handled by the report queue and the quarantine
rule in D26.

## D25 — The gravity well includes adult; the filter is per viewer

**Context.** D21 excluded adult rows from the home page, the map and default search to keep them a
minority of what is shown. The owner's product rule is the opposite: the instance's taste gravity
should pull everything — including adult — toward the operator's taste, because that is what makes
the instance feel like a place rather than a catalogue. The owner's own priority list also says "safe
by default, three-layer content filter".

**Decision.** Adult entities are eligible on **every** gravity surface; there is no separate adult
surface and no separate hostname (D9 holds). Eligibility is gated per viewer:

- first-time anonymous: the **safe** layer, adult excluded;
- opted in (a cookie for anonymous visitors, a setting for accounts): adult eligible in ranking,
  search and shelves;
- everything: adult plus the unfiltered long tail, for anyone who asks.

The taste term stays capped at 25% and explainable, with a novelty slot, so "gravity" never means
"only what the operator already likes".

**Rejected alternatives.**

- *Keep the surface exclusion (D21 §2).* It contradicts the product thesis: a gravity well with a
  hole in it is not a gravity well.
- *Adult visible to anonymous first-time visitors.* It contradicts "safe by default", breaks the
  three-layer filter promise, and puts the domain's classification at the mercy of a shared browser.
- *A second hostname for the adult side.* D9 deleted five enforcement points; the family has since
  confirmed NSFW as an audience, not a hostname.

**Consequences.** The domain's classification exposure is now a function of the filter, not of a
surface rule — so the filter must be tested as a security boundary (an anonymous request must never
receive an adult entity, in HTML, JSON, feed or sitemap). `/status`-style measurement of "adult rows
in the top 20 for an anonymous visitor" is the probe that proves it.

## D26 — Federation is gravity's ActivityPub stack, joined on canonical keys

**Context.** The owner wants users to review anything from any instance. The estate already runs two
ActivityPub implementations: gravity (Rust/Axum, ~7,150 lines of discovery, WebFinger, HTTP
signatures and federation services) and PieFed (Python, vendored). Writing a third would be the exact
duplication the family review exists to prevent.

**Decision.**

1. Orbital federates as an AP server using gravity's layer as a dependency (or as `polaris-core` once
   a second crate needs it) — never a fresh implementation.
2. **Per-user actors**, created on first federation act; plus one instance actor.
3. A review is published as a custom `Review` object and, for peers that do not know the extension,
   as a `Note` carrying `schema:reviewRating`/`schema:itemReviewed` (BookWyrm's downgrade pattern).
4. **Inbound reviews join on `canonical_key`**, so another instance can review the same entity
   without knowing our UUIDs; an unknown key creates the entity from the review's own metadata.
5. Inbound content from an unseen domain is **quarantined** — invisible to search and ranking until a
   local `helpful` threshold or one TL2 approval. The operator allowlists domains; no per-item
   approval.

**Rejected alternatives.**

- *One instance actor for everything.* Cheapest, but reviews lose attribution and nobody can follow a
  reviewer, which is the entire point of federating reviews.
- *Read-only federation first, inbound later.* Attractive, but the inbound path is what proves the
  canonical-key join; deferring it defers the only hard part.
- *Federate only with other Orbital instances.* Then "review anything from any of their instances"
  fails, and Mastodon followers cannot see a review at all.

**Consequences.** Moderation debt is now permanent and is the honest cost of federation (family P4/P7):
domain quarantine, report queue, and a blocklist are the price of inbound content. The reward is that
the catalogue's identity layer is shared — a review written anywhere about `imdb:tt0133093` is the
same object here, and the entity page becomes the local view of a global conversation.

## D27 — The prior is silent: applied, never named

**Context.** D25 required the taste term to be "always separable in the `why` string", and the v3 plan
carried a `why` line on every card plus an idea list (2026-11-10, 496 ideas) that proposed making the
instance's taste *visible* — a taste vector on the page, a "curated by Orbital" badge, a manifesto, a
public `/@orbital` profile, publishing the vector over ActivityPub, an instance-to-instance taste
comparison, and a distinguishable style for the operator's own endorsements. The owner's instruction is
the opposite and it is categorical: **nothing should expose admin taste or let users know about it; only
docs.**

**Decision.** The instance's taste is folded from its declared sources (§D30) and **applied to
ordering**. It is disclosed nowhere else: no field in any JSON, no sentence in any page, no badge, no
class name, no URL parameter, no meta tag, no feed, no sitemap, no error message, no visible label on
the operator's own reviews or endorsements. `docs/` is the only place the policy is written down.
Orbital declares the estate's `announce = "silent"` and **does not implement the `summary` mode** at
all: a mode nobody can turn on cannot be turned on by mistake.

**Rejected alternatives.**

- *"Separable in `why`" (D25).* Superseded. Naming the term is the disclosure; a `why` string may cite
  clicks, recency, the viewer's own tags, endorsements and link health — never the instance's lean.
- *A summary mode ("a lean exists, 12% strong") behind an operator flag.* The estate allows it for
  kindred (`KINDRED_ANNOUNCE_PRIOR`); orbital refuses it because it announces the existence of the
  thing the owner asked to hide, and because a startup flag is one config edit away from a public page.
- *A per-entity "how Orbital sees this" number.* It is the profile reconstructed at one row.
- *Naming it in the HTML for debugging.* Differencing recovers the weights from two responses; a debug
  attribute behind a flag is still an attribute.

**Consequences.** The prior cannot be *measured* from the outside, so it must be measured from inside:
step 20 of the roadmap is a test that serialises a ranked answer and the rendered HTML and fails if the
prior's vocabulary, source names, weights or a `prior`/`taste` field appears. `/api/v1/taste` answers a
caller's own lens only. A reader-facing dial (D30) narrows the reader's own preference and must never be
wired into the prior — the same word, the opposite disclosure rule (estate §3C.5).

## D28 — Contribution is open first; accounts and trust levels are off

**Context.** Measured 2026-11-10: **0 logins since 2026-10-29**, 2 members (one is the operator), and 5
of 1,465 visitors ever reached the personalisation warm-up. The v3 plan made reviews, long-form text and
tag creation depend on trust levels, and required a login to write. Every one of those gates stands
between a stranger and the first contribution to an empty catalogue — which is the actual problem.

**Decision.** The site starts with `contribute = "open"`: an anonymous visitor adds an entity, writes a
micro-review and casts a ballot with no account, identified by a signed visitor cookie that resolves to
a `contributors` row with no password, email or handle. Trust levels stay in the substrate and are
**unused**. Accounts buy portability and identity (a handle, history that follows you, claims), never
the right to contribute. Each capability declares its gate (`open` / `login` / `trust(n)` / `grant`) in
the config file (D29), so turning one on is a declaration, not a code change.

Abuse is bounded without identity: per-cookie and per-IP rate limits, a first-N moderation queue that
self-resolves in 72 hours, and a public modlog.

**Rejected alternatives.**

- *Login-gated writing (idea 414).* It is the friction being removed; the site has no audience to gate.
- *TL-gated review length (idea 3) and tag creation (idea 308).* They gate exactly the first act.
- *Invite codes (idea 443).* They assume an account is the unit of contribution.
- *A moderation queue that needs a human per item.* With one operator and no users, a queue that does
  not age out is a second backlog. It self-resolves unless somebody acts.

**Consequences.** An open write path is an abuse surface, and that is now the site's main risk (§6.3 of
the roadmap). The vulnerability is deliberate and has a stated exit: if the queue needs a human more
than about once a week, step 23 (capability gates via `polaris-authz`) moves up.

## D29 — Every policy is a declaration: one config file, per-surface gravity

**Context.** The owner asked for a site as "modular and configurable as possible — each admin and each
user configures it to their taste". Today the gravity weights are constants in `ranking.rs`, the shelf
set is code, and the capability story is implicit. Constants are the reason a fork exists.

**Decision.** One config file (`orbital.toml`) plus an env overlay holds every policy: the taste
sources and their weights, each surface's gravity strength and ceiling, which shelves run, capability
gates, write limits and the importer's pacing. Code holds mechanism; the file holds opinion. A
per-surface declaration means home, `/v/{slug}`, `/e/{slug}` and the ring each carry their own number,
and changing one changes only that surface. A reader's own dial (the estate's `polaris-gravity`) may
narrow what the admin declared and never widen it, clamped **on read** so a lowered ceiling applies to
values stored earlier.

**Rejected alternatives.**

- *Env variables for everything.* They cannot express nested per-surface policy, and they are invisible
  in a diff.
- *A settings UI as the primary surface.* The file is the source of truth and the UI edits the file; a UI
  that writes a database the file does not know about recreates the two-truths problem.
- *One global gravity number.* Contradicts the request and the surfaces genuinely differ: a home shelf
  and a ring hop are not the same recommendation.

**Consequences.** `orbital config check` becomes a shipped command with its own exit code, every key
needs a validated default, and an invalid declaration must be refused at boot with the field named —
otherwise "configurable" means "silently wrong". Configuration sprawl is a named risk (§6.6).

## D30 — Gravity is folded per surface from declared sources

**Context.** The v3 plan credited the instance's taste to "the operator's own signals plus the member
aggregate", with the operator's contribution as one opaque vector. The owner asked for named sources and
per-source weights: specific accounts first (`criticalnexus` 0.3, `steeltitan` 0.7), then users at or
above a trust level, then high-affinity readers, then everyone weighted by affinity. The estate already
ships this as `polaris-taste-source` — selectors (`Role`, `TrustLevel`, `Badge`, `Affinity` with an
evidence floor, `Explicit`, `Everyone`), validated declarations, decay and a fold that reports one line
per source.

**Decision.** Orbital declares its sources in the config file and adopts the crate rather than
reimplementing it. Starting declaration: `accounts = { criticalnexus = 0.3, steeltitan = 0.7 }` (both
inactive until those accounts have signals), `trust = off` until D28's gates exist, `affinity` with an
evidence floor, `everyone` weighted by affinity. A source with an empty corpus reports **absent**, never
0. The prior stays silent (D27) whatever its sources.

**Rejected alternatives.**

- *Orbital's own `trust_mult` weighting.* It is one of the three divergent copies the estate measured.
- *A single "operator vector".* It cannot express "these two people, 0.3 and 0.7", which is the request.
- *Letting readers see which source moved a result.* That is D27's refusal with extra steps.

**Consequences.** The declared weights are an editorial act that leaves no public trace, so the only
evidence they work is an offline comparison (step 21) — and the eval must be able to say `NO VERDICT`.

## D31 — Share before writing: adopt the family's arithmetic, delete ours

**Context.** The family measured 13 of 17 products carrying zero shared dependencies, then shipped
`commons-identify`, `polaris-affinity`, `polaris-taste-source`, `polaris-gravity`, `polaris-search-client`
and the `polaris-export` format — all of which orbital would otherwise write again. Orbital is
explicitly listed as a **donor** to `polaris-affinity` (`ranking.rs::cosine`, `tag_relevance`).

**Decision.** A component the family already ships is adopted **by deletion**: the crate comes in, the
local implementation goes, and the gate is that behaviour is byte-identical before and after (or that the
gate refuses what the old path accepted). Orbital writes only what is genuinely its own: the catalogue's
identity resolution adapter, the entity page grammar, the contribution rules and its own config
declaration. Duplicated arithmetic in this repo is a defect, not a design choice.

**Rejected alternatives.**

- *Keep `ranking.rs` and cite its tests.* Tests are not portability; the family's three copies already
  disagree on what "no evidence" means (`0.0` vs `None`), which is a wrong answer, not wasted lines.
- *Write a local wrapper over a new crate "for now".* A wrapper that re-implements the arithmetic is the
  duplicate with a different import.
- *Adopt `polaris-candidates` now.* It is blocked on kindred's pool-recall measurement and orbital ranks a
  few hundred rows; the family's own verdict is "adopt `polaris-affinity`, not this".

**Consequences.** `git grep` for the deleted functions is part of the gate, and `cargo tree -i <crate>`
is how the adoption is proved. Where orbital and the family disagree, the family wins unless it
contradicts D9 (one surface) or D27 (the prior is silent).

## D32 — Capabilities are declared through the estate's mechanism, and `taste` is declared off

**Context.** The estate's W0 contract requires every public host to answer `GET /api/v1/capabilities`,
and orbital answered **404** — measured 2026-11-10 — while the manifest's document for orbital sat
correctly installed in `/var/www/estate/capabilities/orbital.json`. The vhost proxied all of `/api/v1/`
to the app and never included the snippet, so the contract was unmet by an nginx line, not by a product
feature. The same measurement found the manifest under-declaring: `search`, `recs` and `preservation`
were `off` while the site has all three (`/search`, Top/Trending ordering, nightly dumps plus a monthly
restore test).

**Decision.** Orbital adopts the estate's mechanism and does not implement the document in Rust:
`estate.toml` is the declaration, `tools/estate.py render` produces it, `install-capabilities.sh`
publishes it, the nginx snippet's exact-match `location` serves it, and `scripts/check-capabilities.sh`
is the deploy gate (200 with the right `Host`, `site = orbital`, every declared route answering).
Because a declared capability must have a route behind it, orbital gained a real
`GET /api/v1/search?q=` that serialises the one `store::search` query the HTML page already runs.

**And `capabilities.taste` stays `off`, publicly, while an ordering prior exists.** D27 forbids any
public surface from revealing that a prior exists; this document is a public surface, so declaring a
taste capability would announce the exact thing the owner forbade. The estate's capability-truth rule is
about not over-claiming to clients; under-declaring a private ranking costs a client nothing and is the
only option that satisfies D27.

**Rejected alternatives.**

- *A Rust `/api/v1/capabilities` handler.* It would be a second implementation of the manifest, and it
  would drift the moment `estate.toml` changed — the estate has already paid for that pattern six
  times (six notification implementations).
- *Declaring `taste = "local"` because it is true.* True and disclosing. The public document is not the
  place for a true value that leaks a private one.
- *Leaving the 404 and documenting the gap.* A contract that is machine-readable or nothing: a client
  cannot distinguish "no capabilities" from "nginx forgot".
- *Declaring `search = "off"` to avoid writing a route.* That is the under-declaration this decision
  fixes; the route is 40 lines over an existing query.

**Consequences.** The deploy now fails if the contract breaks, which is the point. `capabilities` is a
disclosure surface with a rule attached (roadmap §6.2): any future capability that hints at the prior
stays `off`. The gate itself had two bugs on first contact — it dialled the origin without a `Host`, so
the estate map produced an empty document name and a false 404, and it counted Cloudflare's 403 for
Python's default agent as "the route answers". Both are fixed and both are recorded here because a gate
is a program and it fails like one.

## D33 — The home shelves are a composition, and the ordered two are frozen at lambda 1.0

**Context.** The home page carried three lists, each computed inline and truncated with its own
`.take(6)`: no record of which source proposed a card, no budget, no diversity, and no shared arithmetic
with the rest of the estate. Roadmap step 1 replaced them with three shelves composed by
`polaris-candidates` (D31).

**Decision.** A shelf is a composition: named sources, a declared per-source budget, provenance, then a
selection. `for_you` unions the viewer's tag relevance with raw clicks and runs MMR at
`for_you_lambda = 0.85`; `rising` and `new` each have one source and run at **1.0 — pure relevance**,
which makes their order identical to `rank_trending` / `rank_new`. That equality is a *promise to the
reader*: a change to those two shelves changes what the site says "rising" means, so it needs its own
gate and its own declaration, not an edit inside a selection call.

An empty shelf renders no heading (it is not backfilled), and every card's `why` is built only from facts
the reader can observe — their own tags, clicks, visitors, age. Never the prior (D27).

**Rejected alternatives.**

- *Keep the inline loops and add diversity to one of them.* That is the fourth copy of the same
  arithmetic, and it is the copy that drifts (the estate's three divergent `trust_mult`s).
- *Run MMR at 0.85 on all three shelves.* "Rising" would then rename cards in a list whose definition is
  a visitor count; a shelf named after a fact must be sorted by that fact.
- *Backfill an empty shelf with the next-best list.* A zero-filled "rising" list is a recency list
  wearing a costume, and the reader cannot tell.

**Consequences.** The shelf declaration is a temporary constant in `src/shelf.rs`; roadmap step 2 moves
it into the config file with per-surface ceilings, and step 4 gives any weight change an eval with a
decision rule. Until then the two ordered shelves are frozen by a unit test
(`the_ordered_shelves_keep_the_rankers_own_order`), which is the cheapest possible guard against a
"harmless" weight edit.

## D34 — The already-visible are ranked lower by default, and the strength is a number

**Context.** The owner's 2026-11-10 observation: on attention-ranked sites every participant appears to be
in the "top 0.1%" and nobody can find anyone outside that elite, because the elite are too well known to be
compared with. The mechanism is structural, not moral — attention is the score, the score buys position,
position buys attention. Orbital's current `Top` ranks by all-time clicks and its `Trending` by seven-day
visitors, so the first 500 rows would inherit exactly that loop. Two members and 186 clicks is the cheapest
possible moment to fix a default.

**Decision.** Orbital ships a **fame headwind**: the already-visible are ranked lower by default, the
strength is configurable (`attention = damped | raw`, exponent, half-life, quotas, ceiling), and the whole
policy obeys one guardrail — **damped, never hidden**.

1. Attenuation acts on the *signal* (log clicks, exposure-corrected clicks, a per-session cap) and on the
   *structure* (per-member slot quota, long-tail cohort share, cross-shelf dedupe, an impression ceiling,
   daily tail rotation).
2. It may cost **position** and may never cost **reachability**: profile, search, vertical page, sitemap and
   the API always include every member, and no damped score may exceed its raw score.
3. It is **measurable before it is tunable**: Gini and top-10 impression share per surface are snapshotted
   weekly first (roadmap step 4), and a ranking change may not increase concentration without a recorded
   decision.
4. It is **stated in one sentence on the site** ("we rank the already-visible lower") and exposes **no
   per-entity number**. D27 forbids disclosing the *taste prior*; a concentration policy is a different fact
   and hiding a fairness rule would be the same mistake in the other direction.
5. An `exempt` list in config (default empty) marks a "monument"; it is visible in the config file and never
   on the page.

**Rejected alternatives.**

- *Hide the famous / hard-filter the top.* A filter is a policy decision taken silently on the reader's
  behalf and it removes the thing the reader came for. A soft, capped, reported demotion keeps the page
  useful and the policy visible.
- *Only show newcomers on a separate "new" tab.* That is what the site already had (`New`), and it is why
  nobody browses it: a ghetto is not a quota.
- *Leave the default raw and let the operator opt in.* The owner asked for the opposite, and defaults are
  what the first 500 rows inherit; an opt-in fairness rule ships as never-opt-in in practice.
- *Damp search results too (idea 14).* Search relevance and visibility are different promises; mixing them
  makes a zero-result query indistinguishable from a suppressed one. Filed as refused on the Concord page.
- *Apply damping inside the prior (as a term in the taste vector).* That would make a public fairness policy
  indistinguishable from the private prior, which is the one thing D27 protects.

**Estate-wide.** This is a platform-independent policy, not an orbital opinion: it is written up as the
programme's §Wave 3D ("the fame headwind") with the arithmetic as a family component, `polaris-headwind`
(queue row 18), and orbital is its reference adoption precisely because it measured first — 2 members,
186 clicks, and a home page that was already three composed shelves.

**Consequences.** The declaration is a config surface with a measurement attached, so "how hard should we
damp" is an experiment (step 4's metric), not an instinct. The worst case of a mis-set number is a duller
page, not a missing member — that is what the monotone guardrail buys. Ideas and their dispositions:
`~/secondbrain/10-Projects/orbital-fame-headwind-2026-11-10.md` (20 ideas: 15 scheduled, 4 later, 1
refused) and the Concord page carries all 20 with reasons.

## D35 — The prior is folded from declared sources, and two of orbital's tables are not evidence

**Context.** The ordering has an instance lean and, until this step, no mechanism behind it: no crate, no
declaration, no report. `polaris-taste-source` is the estate's arithmetic (D31) and D30 already names the
sources. What was undecided is where the evidence comes from — orbital has five tables that could each be
called "a signal", and two of them would have been wrong.

**Decision.** The declaration is loaded at **boot** from `TASTE_FILE` (JSON), or from the built-in
declaration D30 fixes when the file is absent; the crate's own `validate()` decides, so an invalid rule stops
the process naming the field and the source rather than being clamped into service. Evidence is
`tag_endorsements` → `Kind::Like`, and nothing else.

- `tags` is **not** evidence: the table has no `created_at`. A prior that cannot decay is a permanent claim
  about a person who may have changed, and half-life decay is half of what the crate exists to do.
- `source_hits` is **not** evidence: a click is not a statement. The crate's eight-word vocabulary omits it
  deliberately, and mapping it to `Like` would have made "somebody scrolled past" indistinguishable from
  "somebody endorsed".
- `attuned` reports **absent** rather than admitting everybody at 0.0: orbital has no affinity engine yet, so
  `Contributor::affinity` is `None` and the selector's evidence floor refuses on absence. When an affinity
  engine exists, this selector starts working without a code change — that is the point of the floor being
  data.
- The report lives in `orbital doctor` and nowhere else (D27). Absence is a status with a reason, never a
  folded zero.

**Rejected alternatives.**

- *Infer the prior from the operator's own tags and clicks.* Inference is how a policy becomes undiscoverable:
  a declared source can be audited, an inferred one cannot, and the first thing a reader would recover by
  differencing is the inference rule.
- *Weight by trust level now.* D30 has it off; the ladder is empty on this instance, and declaring a source
  that admits nobody teaches the operator to ignore the report.
- *Fold at request time.* Ranking is on the hot path; the evidence set is small and changes hourly at most.
  Folding on demand per page view would trade a boot-time cost for a per-click one.
- *Keep the declaration in an env var.* A multi-source rule with kinds and floors is not a string, and the
  refusal message has to name a field in a file the operator can open.

**Consequences.** The declaration is a boot-time contract with a falsifiable refusal, and the report is one
line per source so an empty profile always has an explanation. The profile is not wired into ordering yet:
that waits for the eval (roadmap step 2, `polaris-eval`) and the per-surface policy (step 4), so no ordering
changed in this step — the suite's 105 tests include the old ordering assertions unchanged.

## D36 — The dial is the reader's, the prior is not, and the two must not share a word

**Context.** SPEC §1e has always said the taste term is capped per surface and that a reader may narrow it,
and the estate extracted that rule as `polaris-gravity` (D31, `polaris-estate-programme` §3C.4). Orbital had
no implementation and no storage. The trap is the one the estate already recorded for kindred: a reader-facing
dial wired into an operator prior re-exposes, one legitimate feature at a time, exactly what D27 removed.

**Decision.** Orbital adopts `polaris-gravity` as the **reader's** control over **their own** lens, and the
instance's prior stays untouched by it.

- Four declared ceilings, each equal to the share the code already applied (`home` 0.40, `vertical` 0.40,
  `entity` 0.25, `ring` 0.60). A reader with no stored value gets `1.0` of that share, so this step changes
  **no ordering**. Changing a ceiling is a ranking change and needs an eval (roadmap step 2, `polaris-eval`).
- The stored number is a share of the ceiling; the ranker multiplies its own constant by `effective/ceiling`.
  Normalising at the boundary is what makes "no choice" byte-identical to yesterday.
- `visitor_profiles.gravity` is `double precision`. A first draft used `real`, and the test caught that 0.4
  round-trips through float4 as 0.4000000059604645 — a stored choice that does not compare equal to itself.
- The markup field is **`lens`**. The existing silence guard fails on any page containing the estate's word
  for the pull, and it failed on the first run of this step — correctly: a form field name is served.

**Rejected alternatives.**

- *Expose the dial as "taste gravity" on the page.* It is the clearest name for us and the most revealing one
  for a reader: it says the site has a gravity well before the reader has any reason to know.
- *Store the dial in a cookie.* A client value can be forged upward, and the only defence is the clamp — the
  same defence that already exists for free with a row. A row also survives a browser change.
- *Let the dial apply to the instance prior's sources.* That is the dial becoming an announcement: a reader
  who narrows the pull and sees the ordering change has learned the pull exists and roughly how much of it
  was the operator's.
- *Clamp an out-of-range request instead of refusing it.* A reader who asks for 100% meant 100%; serving the
  ceiling answers a different question, silently. `polaris-gravity` refuses, and the refusal names the number
  the surface allows.

**Consequences.** The dial is observable end to end: a slider in the tuner, a row per visitor, a refusal that
names the ceiling, and clamping proven live by lowering the ceiling between two requests and restoring it —
the same row reads 25, then 10, then 25 again. Roadmap step 4 replaces these ceilings per surface with real
numbers, and step 2 exists so those numbers are chosen against a measurement rather than a preference.

## D37 — Ranking changes are decided by a paired interval over real clicks, or they do not happen

**Context.** Phases B–C of the roadmap move weights, ceilings and shelf composition. Every one of those is
a change a reasonable person can argue for and nobody can check, and the estate already extracted the
metrics and the decision rule (`polaris-eval`, `paired::compare`) precisely because two products publishing
two different nDCG values for the same ranking is a failure of the instrument, not of the ranking.

**Decision.** Orbital adopts `polaris-eval` and commits a golden set, and a ranking change ships only when
the run beats the baseline with an interval that excludes zero over at least **30** paired cases.

- **Cases** are real sessions that clicked a member card; **judgements** are the clicks (grade 2) and
  nothing else. No grade-0 judgements: the site does not record what it showed, and inventing "saw it, did
  not click" would be inventing rows — the one thing this repo never does.
- **Arms** are `rank_new` (baseline) and `rank_top` with the session's lens (candidate).
- **The rule is fixed before the data** and stored in the golden set's `rule` block: metric, floor,
  interval, and the caveat that the clicks were collected under the candidate's own ordering.
- **A seed with no row is counted as missing**, and a golden set with no seeds is refused rather than run
  empty — the failure mode is a set that shrinks while the number rises.
- The command is `orbital eval` (a power-user surface, not a route: its output names rankings).

**Rejected alternatives.**

- *Wait for 200 seeds.* The roadmap asked for 200; the database holds **130** sessions with a click. The
  honest move is to record 130 and say so. Padding the set with sessions that never clicked would be
  inventing cases, and lowering the floor to fit the data is how a decision rule becomes a decoration.
- *Judge by tag overlap instead of clicks.* Tags are the candidate's own input: the eval would score the
  ranker against the arithmetic it is built from, and every change would look good.
- *Report the mean difference without the interval.* A +0.045 nDCG over 130 cases with a straddling
  interval is not a result; `paired::compare` refuses it, and so does this repo.
- *Let the eval print a number and leave the decision to the operator.* Then the number becomes a
  suggestion and the blocking never happens. Exit 1 on anything but `better`.
- *Serve the verdict at a URL.* It names rankings; the prior's silence rule (D27) starts with "no response
  describes how the ordering was produced".

**Consequences.** The first real number is `A 0.8619 / B 0.9073, delta +0.0454 [+0.0085, +0.0823]` over 130
cases — the candidate beats a recency list, and that is now a bound rather than an opinion. Any later
change to a ceiling, a source weight or a shelf declaration re-runs the same command, and a red or
`NO VERDICT` result means the change waits for more clicks.

## D38 — The headwind is judged by a per-surface weekly Gini, and that number is never public

**Context.** D34 makes visibility damping the default, and every lever in SPEC §2c changes who is seen. A
policy that cannot be measured is a preference, and a policy measured by one aggregate number over four
surfaces is four questions averaged into none. The trap on the other side is worse: publishing "90% of
impressions go to one member" is a public statement about whose work the site favours, and it names the
mechanism D27 keeps silent.

**Decision.** Orbital measures concentration per surface, weekly, and shows it only to the operator.

- **Cases**: members with at least one impression on that surface, all time. Surfaces are read from the
  data (`SELECT DISTINCT surface FROM source_hits`); a surface nobody used is not a surface with a
  concentration of zero, so it produces no row.
- **Metric**: `gini` over the impression counts and `top_share(…, 10)`. Both are pure functions with
  hand-computable values, and the tests assert the values, not the shape ("one member with 900 impressions
  and ninety-nine with one each is Gini 0.8909 and a 90.99% top-10 share").
- **Cadence**: one row per `(surface, week)` — ISO week, so re-running inside a week corrects the row. A
  series with two rows per week is a series nobody can read a trend from.
- **Exposure**: `orbital doctor` prints it, `orbital snapshot` records it, and **no route, field, feed or
  page** carries it. The gate asserts the shape of the public responses rather than the absence of a route:
  `/api/v1/stats` must be byte-identical and the home page must contain zero occurrences of the word.
- `--as-of` exists so a week can be backfilled without hand-editing rows, which is what made the two-week
  proof possible on the live host on the same day.

**Rejected alternatives.**

- *One global Gini.* Averaging four surfaces with different pools and lifetimes produces a number that moves
  for reasons nobody can name, and the headwind is applied per surface.
- *Compute on the fly per request.* The number would change under the operator's feet while reading it, and
  it belongs with the other weekly facts, not in a hot path.
- *Publish it as a fairness badge.* It is precisely the disclosure D27 forbids: a reader who learns that
  attention is 90% concentrated has learned that something is being done about it, and roughly how much.
- *Judge damping by the roadmap's own intuition ("it feels fairer").* That is the alternative D37 exists to
  refuse for ranking; it applies with more force to a policy that demotes real members.

**Consequences.** The baseline for every Phase B step now exists and is real:
`profile gini 0.39, top-10 100.0% of 187 impressions over 3 members` and `vertical 0.30 / 100.0% / 5
impressions over 2 members`, recorded for 2026-11-02 and 2026-11-09. With three and two members the top-10
share is 100% by arithmetic, not by fame, and the printed counts make that obvious. A later step that claims
"damping reduced concentration" must show the same surfaces moving against this series.

## D39 — Concentration is a guardrail with a band, never a target

**Context.** D38 gave the headwind an instrument; the obvious next temptation is to give it a bullseye and
tune toward it. Two failure modes follow immediately: flattening the ranking until `Top` means nothing
(below ~0.25 the ordering carries no signal, so members have no reason to invest in a profile), and calling
any number acceptable because it is the one we have (with three members the maximum possible Gini is 0.667,
so the recorded 0.39 is structure, not fame).

**Decision.** The concentration series is read as a **band**, and the guardrail is a direction of travel.

- Home and vertical: aim **~0.35**, accept **0.30–0.45**. Ring: **0.20–0.30**, because it exists to
  circulate. The monument view (`Top` with no decay) is exempt and expected to run higher.
- Companion: **top-10 members take 30–50 % of impressions** on discovery surfaces; above 60 % is a red
  flag, below 25 % suggests over-flattening.
- The rule that binds a change is not the level but the **sign**: a ranking change that raises the
  coefficient on a discovery surface needs a recorded decision (this file), and a rising trend is
  investigated whatever the absolute number.
- Numbers below a meaningful sample (tens of members) are recorded and **not tuned against**: N=3 makes
  0.667 the ceiling, and 187 impressions can be one person refreshing.

**Rejected alternatives.**

- *A single target of 0.0 ("everyone equal").* That is the failure the product exists to avoid: discovery
  requires that being good at something moves you. The route to "no concentration" is a random shuffle.
- *A target of 0.6–0.7 ("80/20 is natural").* That is the 1 % problem §2c was written for; the long-tail
  cohort would be permanently overrun.
- *Judging per release instead of per week.* A single week's coefficient moves with one refresh; the
  series is what distinguishes damping from noise.
- *Folding the monument view into the same number.* It would make every damping step look like a
  regression, and the exemption would become a permanently red line rather than a deliberate one.

**Consequences.** Phase B has an acceptance band rather than an aspiration, and step 8's guardrail asserts
the direction. The recorded baseline (home n/a, profile 0.39, vertical 0.30 over 3 and 2 members) is
explicitly not evidence of fame, and the report prints the counts beside the coefficient so it cannot be
quoted as if it were.

## D40 — Silence is a gate with a vocabulary, and `/api/v1/taste` is the reader's

**Context.** D27 forbids naming the prior, and the roadmap asks for a test that fails when a ranked answer
or a page names it. Two turns of this project have already produced the failure modes: a form field called
`gravity` was served to every reader, and an inline script comment on `/` shipped the word "folded". Care
did not catch either; a test did.

**Decision.** Silence is a program with a vocabulary, and the one route that may use the word answers the
caller about themselves.

- `src/silence.rs` holds seven words and a whole-word, case-insensitive matcher. Anything in `body` — HTML,
  JSON, a key — is a leak.
- The suite walks eighteen surfaces a stranger can reach with a declaration that names a source "the
  regulars", and requires every one silent. Planted leaks prove the matcher can fail before it is trusted to
  pass (`priority`, `gravityfed` and `Reprioritise` must stay clean, or the gate is noise).
- `scripts/check-silence.sh` runs the same vocabulary against the **deployed** host inside the deploy script,
  because `/api/v1/capabilities` is served by nginx from the estate-generated file and no test of the router
  can see it.
- **One exemption, in the script, with a whitespace-tolerant pattern**: `"taste": "off"` in the capabilities
  document — the family's capability name, declaring that this instance does not offer it (D32). Everything
  else about the word fails.
- **`/api/v1/taste`** answers `{"tags": …, "dial": …}`: the reader's own weights and their own dial, with
  `private, no-store` and a weak ETag, and the handler never reads `cfg.taste`.

**Rejected alternatives.**

- *A regex over the templates at build time.* Half the words arrive from Rust (`serde` keys, a `doctor` line
  would be caught, a `Json` field would not), and the feed and sitemap are generated, not templated.
- *Keeping the 404 on `/api/v1/taste`.* It was the previous turn's guard, and the roadmap now gives the path
  to the reader's lens. Keeping it would have made the roadmap's own gate unreachable; the old assertion was
  replaced deliberately, and the new test pins the *shape* (two fields, both the caller's) rather than the
  absence of a route.
- *Putting `folded` in the vocabulary.* It is UI language for a closed panel. A gate that fires on it is a
  gate somebody disables — which is worse than a narrow gate that survives.
- *Exempting capabilities by skipping it entirely.* Then the day the document grows a `prior` field, nothing
  notices. Stripping one field and re-scanning keeps the rest of the document under the gate.

**Consequences.** The suite and the deploy both fail on a leak, and the live run is a pasteable line:
`OK silence: every public surface is silent` — 14 surfaces silent, `capabilities silent but for taste:off`,
`/api/v1/taste caller's lens only`. The gate found two real leaks the moment it ran, which is the only
evidence that a gate is worth its lines.

## D41 — A click is worth what the declaration says, and `raw` means raw

**Context.** Every discovery surface starts from attention. The raw count makes three mistakes: a fan
looking ten times is counted as ten people, a card at slot 1 is clicked because it is at slot 1, and between
5,000 and 5,010 clicks the ordering describes noise. The fame headwind (D34) is built on this number, so the
number has to be a declaration with a stated consequence, not a constant someone tuned once.

**Decision.** `attention = damped | raw` plus `alpha`, default **damped / 0.50**.

- **Damped** reads a corrected column computed in SQL: one hit per `(member, session)`, each weighted
  `1 + ln position` (inverse-propensity with `exam(p) = 1/(1 + ln p)`; an unrecorded position is slot 1, the
  least credit), then log-normalised and compressed by `alpha`.
- The consequence is declared as a **ratio**: a lead of `k×` becomes `(ln(1+k)/ln 2)^alpha ×`, which is
  1.86× at the default 10× lead and is what `orbital doctor` prints.
- **Raw** reads the raw count and *never consults the corrected column*: `clicks / max`, ties by handle.
- `alpha` outside `(0, 1]` is refused by field name — 0 flattens every member to the same score and above 1
  sharpens the lead instead of damping it.
- The corrected column is computed once, in the stats fragment, so no page or ranker can forget the cap.

**Rejected alternatives.**

- *Applying the session cap in `clicks` itself.* Then the number the pages print stops being what happened,
  and every existing ordering moves silently. The tooltip "110 clicks" would become a lie.
- *Making `raw` also read the corrected column.* This was the first implementation, and the eval caught it:
  `raw`'s numbers moved (+0.0454 → +0.0483) on live data because a session that clicked twice now counted
  once. `raw` means raw, and the eval reproducing its previous run exactly is the proof.
- *A fixed `alpha` in the crate.* The ratio is a policy, and D38's band is the thing it serves; an operator
  who wants the log alone sets `alpha` 1.0, and the file says so.
- *Recording impressions to do real CTR correction.* That is a bigger instrument than this step and it
  changes what the site stores about a visitor. The declared model uses what the rows already carry, and its
  limitation is stated in SPEC §2c-bis.

**Consequences.** The ordering on a two-member pool does not visibly change — 76 vs 110 clicks compresses
from a 0.076 gap to 0.047, which the lens term still decides — and that is reported as the result rather than
dressed up. The compression is proved on a fixture with a known answer, the session cap on real rows, and
the identity over 200 seeds plus the live eval.

## D42 — Fame is read through two windows: a 90-day half-life, and a monument that keeps the record

**Context.** `Top` was a lifetime click count. On a catalogue that is meant to keep growing, that is a
permanent incumbency: whoever arrives first holds the first row forever, and the fame headwind (D34) is doing
arithmetic on a number that cannot fall. But simply expiring fame would delete the members who built the
place, which is both unfair and dishonest about what happened.

**Decision.** Two windows over the same clicks, both computed in the stats fragment.

- **`recent`** weights each hit by `0.5^(age_days / 90)` on top of D41's session cap and position weight.
  `Top`, For You and embeds rank by it. A stale 10,000 is worth 98 at 600 days.
- **`attention`** stays the lifetime total, undamped, latest-lens off. The monument tab (`?tab=monument`)
  ranks by clicks and shows the figure in full digits.
- Both numbers are labelled on their own page (`visitors` / `clicks, all time`), and `orbital doctor` prints
  both for the leader, because a declaration that says "90 days" beside a page showing a lifetime number is
  the exact confusion this step exists to prevent.
- `rank_monument` is lensless and undamped by design and is exempt from D39's band.

**Rejected alternatives.**

- *Decay the `clicks` column itself.* Then the honest count on every page becomes a fiction, and the
  monument has nothing left to show. Two columns, one truth.
- *Half-life of 30 days.* Twelve days of latency is still 0.76 at 30 days, so a member's quiet fortnight
  would look like abandonment; 90 days is the shortest window where a week off costs nothing.
- *A separate "all time" page outside the tabs.* A monument nobody can reach from the ranking it corrects is
  not reachability, it is a URL. It sits in the tab list of the vertical it belongs to.
- *Expiring members entirely (drop at zero recent).* That is a fairness policy pretending to be arithmetic:
  it hides people rather than ranking them lower, which D34 and D39 both refuse.
- *Keeping one number and calling it both.* The 90-day number is weighted and can exceed the click count, so
  one label would have to lie about one of them.

**Consequences.** Ordering on today's live pool is unchanged — every real click is at most twelve days old,
so the decay factor is 0.91 and no gap crosses — and that is reported as the result, not dressed up. The
gate's sentence is proved on a fixture with a hand-checkable answer (10,000 at 600 days < 200 at 3 days) and
by a mutation that removes the half-life, which kills both gate tests.

## D43 — Exposure is capped per member and shared out to the tail, as a declaration

**Context.** Attention weighting (D41) and the half-life (D42) make the *number* fair. They do not stop one
member from holding every slot on every shelf — and on 2026-11-10 the live home page did exactly that: two
members, eight cards, each member four times. A page that is eight copies of two people is not a catalogue,
it is a portrait of the loudest thing the site has.

**Decision.** Three declared numbers in `EXPOSURE_FILE`: `slots_per_member` (default 1), `cohort_share`
(default 0.40), `below_percentile` (default 0.50). Applied as a composition over the order a ranker produced:
count per member, skip members already on the page view, then fill the declared share of slots from members
below the exposure percentile — replacing from the end of the shelf. `0`/`0.0` is the escape hatch and
restores the previous page byte-for-byte.

- **The page, not the shelf, is the unit of the cross-shelf rule**: every rail on `/` shares one `used` set,
  including the picks rail. A rule three sections obey and a fourth ignores is not a rule.
- **`slots_per_member: 0` turns off the cross-shelf rule too.** Anything else would make the escape hatch
  partial, and a partial escape hatch cannot be used to prove what changed.
- Exposure is the existing `recent` column. No new instrument, no new table, no impression log.

**Rejected alternatives.**

- *A hard filter on the pool* (`WHERE clicks > x`). That hides people rather than sharing slots, and it makes
  a member disappear from the catalogue entirely — D34 and D39 both refuse hiding.
- *Quota by rank position* (`everyone after #6 gets a slot`). Position is a property of one shelf's order; a
  member at #7 on Rising may be #2 on New, so the rule would be a different rule on every shelf and nobody
  could state it in one sentence.
- *Randomising the tail*. Determinism is worth more than novelty here: the same page must be reproducible for
  a postmortem, and the cohort rule is about *who*, not *which of them*.
- *Per-shelf caps only, no page rule.* This was the first shape, and the live page showed why it fails: three
  shelves each correctly capped to one slot per member still showed each member three times.
- *A separate "quota" surface for the tail.* A ghetto tab is the thing D34's rejected list already names: the
  tail belongs inside the shelves, not beside them.

**Consequences.** On the live two-member site the home page is now one shelf with two cards — reported as the
result, not smoothed over: the caps did not create the shortage, they stopped the page from hiding it. With
the declaration off, `/` is `cmp`-identical to the pre-step capture. Live: each member appears exactly once
where it appeared four times before.

## D44 — The operator authors nothing, so curation is retired from every surface

**Context.** `curation` was a table one person wrote, and it powered two public surfaces: a home rail headed
"Curator's picks — hand-picked, manually ordered. The editorial layer, not the ranking", and a "Curated" tab
on every vertical. Both are the operator authoring a list on a catalogue whose whole promise is that ranking
comes from what readers actually click. The rail also announced the hand, which is the other half of the same
invariant: the instance's taste may be applied and is never named.

The exposure caps (D43) made the violation visible: the rail repeated the same two members the shelves had
just been told to show once, so the page obeyed the rule three times and broke it once.

**Decision.** Every reader of `curation` goes: the home rail, the vertical tab and its count, the "curated"
branch of the vertical handler, the `store::curated` / `curated_any` functions, the admin write route
`POST /api/admin/curation/{slug}` and its handler, and the seed that filled one row so a tab was not empty.
`?tab=curated` now falls back to Top, so an old bookmark cannot resurrect the surface. The templates lose
every mention, including the about-page paragraph that advertised an "editorial layer".

The **table is kept** and nothing reads it: dropping a table is a migration with a rollback story, and the
gate that matters — no public route reads it — is satisfied by removing the readers. The live database still
holds two rows (dev and nsfw); the pages are byte-identical with and without them, which is the test.

**Rejected alternatives.**

- *Keep the tab, rename it "Featured".* Renaming a hand is not removing it, and "featured" is the same
  promise with a softer word.
- *Keep the rail for `trust_level >= 3`.* The operator is the only TL3, so the rule would exist to exempt its
  author.
- *Drop the table in the same change.* It would take the history with it and give the deploy a migration to
  roll back for no user-visible gain. Readers first, storage later, and the roadmap keeps a row for it.
- *Keep `set_curation` for tooling.* A writer with no reader is dead code with a permission check on it, which
  is worse than absent: it implies the feature is still on.
- *Leave the about-page sentence.* A surface may not advertise a feature it does not have; the sentence was
  the last place the word "curated" survived after the code was gone.

**Consequences.** The gate is a byte comparison: a curation row that changes any page fails the suite, proved
by mutating the handler to give curated members a score bonus (the page order changes, the test fails). Live:
two curation rows exist in the database, five public surfaces carry no hand-word, and `grep -i curated
templates/` is empty.

## D45 — A ceiling on exposures, and a tail that rotates from the date alone

**Context.** D41–D44 fix what a click is worth, how fame decays, how many slots one member may hold, and who
may author a list. None of them looks at the other side of the ledger: how many *times* a member was put in
front of someone. A page that shows the same face every hour is a loop the score-side rules cannot see, and
the last slots of every shelf were as fixed as the first.

**Decision.** Record impressions and spend two rules on them.

- **Record**: `impressions(surface, user_id, bucket, count)`, one increment per member per hour per render,
  written *after* the page is chosen. No visitor identity, no per-request row: the table is bounded by
  members × hours × surfaces.
- **Ceiling**: a member holding more than `share` (0.50) of a surface's 24-hour impressions is left out of
  that surface, once the surface has `min_impressions` (8) to make a share meaningful. Applied to the pool
  before composition, skipped if it would empty the page.
- **Rotation**: the last `tail_slots` (2) slots are refilled daily by `hash64(day, member)` (FNV-1a,
  hand-written), keeping the ranker's top in place.
- Both declared in `CEILING_FILE`; `orbital impressions` prints the window and the tail for a date and the
  day after, so the rule is checkable from a shell.

**Rejected alternatives.**

- *Infer exposure from clicks.* Clicks are the rare event; a card can be shown a thousand times and clicked
  twice. Building a ceiling on clicks measures the outcome instead of the exposure, which is the thing being
  capped.
- *Row per impression.* Unbounded, and it would let the table answer "who saw this" — the point of counting
  per hour per member is that it cannot.
- *A rolling window to the second.* Two hosts minutes apart would then disagree about the tail, and the page
  would change under a reader mid-request. The day is the unit; `day_key` is days since the epoch.
- *`std::collections::hash_map::DefaultHasher`.* Its seed is not guaranteed stable across releases, so the
  rotation would change when the compiler changed — the opposite of reproducible from the date alone.
- *Randomising the tail per request.* Unreproducible, uncacheable, and impossible to test: the gate is a
  comparison of two days, which needs a pure function of (date, member).
- *Capping by removing slots instead of narrowing the pool.* That would shorten the page and make a big
  catalogue look small; narrowing the pool keeps the shelf full with the members who have not had their turn.

**Consequences.** The live site records real impressions (home 6 → 8 after two fetches, `v:dev` 2 from the
silence gate) and nobody is over the ceiling yet because two members at 50 % sit exactly at it — named as
"not exercised on live", not claimed as passing. The rotation is: `tail for 2026-11-10:
@criticalnexus @steeltitan` and `tail for 2026-11-11: @steeltitan @criticalnexus`, identical across two runs.
Two mutations prove the gates: disabling the pool filter shows the capped member again, and a hash that
ignores the day returns the same tail for both days.

## D46 — An "undiscovered" shelf, ranked by momentum rather than mass

**Context.** After D41–D45 the page is fair to the members it shows. It does not show the ones it never
shows: the home page is four shelves of the same best-known faces, and a member with six visitors a week has
no route onto it that does not involve becoming famous first.

**Decision.** A fourth shelf, `undiscovered`, built from the members **below the 60th percentile of exposure**
(D42's `recent`), ordered by momentum — this week's visitors against the member's own trailing three-week
baseline, smoothed `(w+1)/(prev/3+1)`. A new measurement (`visitors_prev`) is added to the stats fragment
rather than a new table: it is the same rows, read over an earlier window.

- Empty is an answer: no members below the cut → no shelf, not a padded one.
- The cross-shelf rule still applies, so on a catalogue smaller than its own page the shelf is absent. That is
  correct, and it is why the shelf's own test uses a pool bigger than the page.
- It sits **before** `New` in the shelf order: recency is the least informative of the four, and the dedupe
  means whichever shelf comes last gets the leftovers.
- The percentile is a constant, not a declaration: one surface wants this number. The day a second surface
  wants a different one is the day it becomes a file.

**Rejected alternatives.**

- *Sort the undiscovored shelf by clicks ascending.* That is "who is smallest", not "who is going somewhere":
  a member with 3 clicks from 3 visitors and one with 3 clicks from 90 are the same number and different
  stories.
- *Use a global baseline (the site's median momentum).* Then one viral member makes everyone look asleep, and
  the shelf is a ranking of the same survivors. The point of "their own trailing average" is that the
  comparison is per member.
- *Treat a member with no history as momentum 0.* New members are exactly the ones this shelf exists for;
  `+1` smoothing says a new member with two visitors is promising, which is the honest reading of two visitors
  and no history.
- *Render the shelf always, with an empty state.* An empty heading on a small site advertises a feature the
  catalogue cannot fill. The template already hides empty shelves; the shelf simply is not pushed.
- *Exempt the shelf from the cross-shelf rule so it always has members.* That would show a member twice on one
  page — the exact thing D43 was written to stop, and the second appearance would be the same face under a
  headline claiming it is undiscovered.

**Consequences.** Suite: a 20-member ladder shows the shelf with momentum ahead of mass (mutating the sort to
exposure produces `["small_silent", "small_flat", "small_growing"]` and fails); removing the percentile filter
puts the famous members on it and fails; an all-flat pool renders no shelf. Live: the cut is real —
`undiscovered  cut 110.0 of exposure (60th percentile), 1 of 2 member(s) below it` — and the shelf does not
render, because the one member below the cut is already on `For you`. Named as the honest state of a
two-member catalogue, not as a passing shelf.

## D47 — The guardrail: five properties, one sentence, and a gate clause that was arithmetically false

**Context.** The fame headwind (D34–D45) is a set of rules. A set of rules with no stated invariant is a set of
knobs, and the roadmap's own gate for this step claimed something that cannot hold.

**Decision.** Hold damping to five properties, state one sentence in public, and let a declaration exempt a
member from damping entirely.

- **Properties** (200 seeded pools): bounded, leader untouched, monotone, compressing (`share_i/share_j ≤
  clicks_i/clicks_j`), and `lead_after(k) ≤ k`.
- **One sentence on `/`**, describing the promise and not the machinery. It is the only public statement of the
  policy, and it names no prior, no weight and no member.
- **`exempt` list** in `ATTENTION_FILE`, empty in production, matched case-insensitively by whole handle, scored
  on the raw column against the raw maximum so an exemption cannot move anyone else.
- **Declarations refuse by name**: `deny_unknown_fields` plus the serde message carried into the error, so
  `exmpt` and `"exempt": "steeltitan"` both stop the boot and say which field.

**The clause that is false, named rather than met.** The roadmap's gate says "for every member the damped score
never exceeds the raw score". It is not satisfiable and it is not what damping does: a one-click member of a
thousand rises from `0.001` to `0.3167` at `alpha 0.5`, deliberately. I did not lower the gate to something
achievable and call it passed: I asserted the refutation as a test
(`the_clause_as_written_is_false_and_the_counterexample_is_arithmetic`), asserted the five properties that the
guardrail is actually for, and left the false wording visible in `docs/ROADMAP.md` §3 so the owner can amend it.
The step is marked done on the properties, the sentence, the exemption and the structural no-score check — not on
the clause that cannot hold.

**Rejected alternatives.**

- *Make the clause true by dividing the damped share by the raw share's maximum.* That normalises away the very
  lift the tail needs: every member back to raw, damping decorative.
- *Cap the damped score at the raw score pointwise (`min(raw, damped)`).* Then the tail keeps its raw share and
  only the leader is damped — the opposite of the intent, and it would make the leader's share fall below 1.0
  while the tail stays flat.
- *Skip the sentence to avoid explaining anything.* Then the fairness rules are a behaviour nobody can read,
  which is exactly the shape the operator-authors-nothing rule exists to prevent: an unexplained hand.
- *Put the sentence in `/about`.* The page whose order it explains is `/`. A promise filed two clicks away is
  not a promise made.
- *Exempt by id or by trust level.* Ids change when a member re-registers, and a trust-level exemption would tie
  a ranking rule to an account system this site does not require (D8). Handles are what a reader sees.

**Consequences.** **181 tests** (75 unit, 64 HTTP, 7 store, 5 taste, 5 ceiling, 4 eval, 4 concentration, 4 dial,
4 silence, 4 attention, 3 guardrail, 2 fame). Live: `PASS attention  damped: a lead of 10 times becomes 1.86
times (alpha 0.50)`; with a declaration, `…; 1 exempt: steeltitan`; with `{"exmpt":[…]}`,
`the attention declaration is not JSON in the declared shape: unknown field `exmpt`, expected one of `exempt`,
`attention`, `alpha``. The sentence appears once on `/`; no card carries a score attribute or a decimal.

**A bug the gate's own byte test found.** `the_same_vertical_twice_is_the_same_bytes` failed once in three runs,
on the tuner's `in dev weight` line: `value="1"` in one render and `value="0"` in the next. The passive signal is
`0.05` per page view, decayed on read, then multiplied by ten and rounded — which puts it within a hair of the
`0.5` rounding boundary, so microseconds of elapsed time decided the step. A weight below three quarters of a
step is now not a step (`the removes-flicker` tests: `row_weight(0.05) == 0`, and `0.3` still shows as `3`
despite `0.3 * 10` being `2.9999999999999996`). It was also a lie to the visitor: one page read is not a
preference they expressed.

## D48 — Tag overlap: the rarity weighting built and proven, wired nowhere until the eval can measure it

**Context.** `cosine` claimed to weight rare tags and did not. The roadmap's step is "adopt
`polaris-candidates::signal` + IDF tag overlap, replacing `cosine` and `tag_relevance`, with top-10 byte-identical
for 200 seeds" — two instructions that pull against each other the moment a real pool has an uneven tag
distribution, because IDF *changes* the ordering of a ranking that is otherwise fixed.

**Decision.** Split the two claims and satisfy both without lying about either.

- **One module** holds both entry points (`src/overlap.rs`); the definitions in `ranking.rs` are deleted, and
  `the_old_definitions_survive_only_in_the_adapter` reads `src/` and fails if a second definition appears.
- **The page keeps the uniform arithmetic** (`Overlap::uniform()`), so the ordering is unchanged bit for bit —
  proven against the deleted formula over 10,000+ pairs in 200 seeded pools, not asserted.
- **The IDF arithmetic exists and is tested** (`Overlap::from_sets`, `TagSignal`), normalised so the rarest tag
  weighs `1.0` and a uniform pool is exactly the old formula.
- **The pool-level path is not wired into any surface.** A test asserts `ranking.rs` never mentions
  `Overlap::from_sets` or `TagSignal`; enabling it is an order change, and order changes wait for `orbital eval`
  (ROADMAP §3). The neighbourhood step is where it becomes live, with the eval as its gate.
- **The crate's contract is adopted at the seam**: `TagSignal` implements `polaris_candidates::Signal`, and
  absence is `None`. The rankers still read `None` as zero, because that is what they meant; the seam can now say
  which it is.

**Rejected alternatives.**

- *Wire IDF into the page now.* It changes orders on uneven pools, and the roadmap's own rule is that an order
  change gets measured first. "Adopt" is not permission to smuggle a ranking change in behind a refactor.
- *Keep the unweighted arithmetic and just fix the comment.* Cheaper, but it leaves the estate without the one
  thing every other recommender already has, and the neighbourhood surface needs it.
- *Clamp `pair` to `[0,1]` like the old prose implied.* A self-overlap of three tags is `1.0000000000000002`; the
  clamp hid a one-ulp difference and broke the "same arithmetic" claim. The bound belongs at the signal seam.
- *Rename `cosine`/`tag_relevance` while moving them.* Thirty-one call sites, no behaviour gained; the names are
  what four rankers and a dozen tests already say.
- *Use `polaris_candidates::Profile` for the weighted share.* Its names are `&'static str`; orbital's weights are
  user tags. Adopting a crate does not mean forcing a type that does not fit.

**Consequences.** **187 tests**. Gate, run on the deployed tree: `git grep -n "fn cosine\|fn tag_relevance" src/`
→ `src/overlap.rs:155` and `src/overlap.rs:164`, nothing else — after renaming a test called
`cosine_is_set_overlap`, which was the third match and would have satisfied the grep while defeating it. Live home
order before and after the deploy: `(['criticalnexus', 'steeltitan'], ['for_you'])` both times, byte-identical.
Three mutations prove the gate can fail: a one-ulp drift in the pair arithmetic, `Some(0.0)` for an empty side,
and a second definition in `ranking.rs` (reported as `["src/ranking.rs defines `fn cosine(`"]`).

One measurement artefact worth recording: `orbital doctor` reported `FAIL uptime probe 000` right after the deploy,
because the probe fires every ten minutes and caught the service mid-restart. Re-running the probe by hand gave
`200 at 2026-11-10T18:22:22+01:00` and `0 failure(s)`. A deploy therefore reads as one failed probe, and that is
the probe working, not a regression.

## D49 — The neighbourhood is tag overlap, and having nobody is three different answers

**Context.** D48 built pool-level IDF and left it unwired, naming "the neighbourhood surface" as the place it
becomes live because a *new* list has no previous order to regress. The profile sidebar was the candidate: it
already said "Shared tags, not paid placement" while computing `ranking::similarity` — tag overlap blended with hub
tags, the reader's weights and recency. The promise was not the implementation.

**Decision.** The sidebar and `/api/v1/members/{handle}/similar` are both `neighbours::similar`:

- **IDF overlap** over the member pool, on from the first row.
- **Four reasons**, not one empty list: `shared`, `no_tags`, `nothing_shared`, `alone`, each with a sentence the
  page renders in place of the box.
- **Determinism on purpose**: overlap descending, ties by handle; shared tags by rarity then alphabetically.
- **`ranking::similarity` deleted** — one caller, and that caller now wants a different list. Adopting a module by
  leaving its predecessor behind is how two arithmetics end up disagreeing about the same word.
  **Correction (same day):** the step removed the *caller* and left the function, so this line was true of intent and
  false of the tree until a follow-up commit deleted `ranking::similarity`, `render::similarity_reason` and the two
  reads they needed. The suite was green either way — dead code with a test is still green — which is exactly why the
  claim needed checking against the tree rather than against the plan.
- **The overlap coefficient is not in the JSON.** The shared tags are the explanation; a coefficient is a knob.

**Rejected alternatives.**

- *Keep the blend and change the copy to match it.* Then the sidebar would say "people we think are similar",
  which is a claim about the operator's judgement — the thing the operator-authors-nothing rule forbids. The tags
  are shown, so the reason is checkable.
- *Pad the list with recent members when there is no overlap.* That is inventing a relationship and calling it a
  recommendation; the gate's whole first clause exists to stop it.
- *Return `[]` with no reason.* A reader cannot tell "you have not tagged yourself" from "the site is broken", and
  the most likely reader is the one who just signed up.
- *Break ties by display name.* Display names are editable and colliding; a handle is stable and unique, so the
  order survives a rename.
- *Publish `overlap` so clients can re-rank.* It would immediately become the number to game, and it is not what
  the page shows (the API's own rule: never more than the page).

**Consequences.** **195 tests** (75 unit, 67 HTTP, 7 store, 5 taste, 5 ceiling, 5 neighbours, 4 eval, 4
concentration, 4 dial, 4 silence, 4 attention, 6 overlap, 3 guardrail, 2 fame). Two gates had to be strengthened
before they were worth having: a determinism test that compares two runs of the same code passes with *any*
tiebreak, so `ties_are_broken_by_handle` now asserts the exact order; and a rare-tag test passed with the weighting
switched off, so the fixture now gives the rare sharer a third tag — unweighted the common sharer wins (`0.5` vs
`0.408`), weighted the rare sharer does, and both orders are asserted. Live:
`/api/v1/members/criticalnexus/similar` → `{"reason":"shared","similar":[{"handle":"steeltitan","shared_tags":
["bluesky","self-hosting"]}]}` with `etag: W/"6e69584104ab96e5"` and `304` on `If-None-Match`; the profile sidebar
prints `shares bluesky, self-hosting`. **Not exercised on live**: the three empty reasons — every visible member
here has tags, and inventing an untagged member to demonstrate one would be fabricating the very row the gate
forbids. They are proven in the suite, page and wire.

## D50 — Hidden gems: conversion among the overlooked, and a long-tail share that refuses to be reported

**Context.** Every shelf so far answers "who is being read" (Top, Rising, For you) or "who is moving" (`Undiscovered`).
None answers the question a directory exists to answer for its quiet members: *who is good and never shown*. The
roadmap asked for a shelf "ranked against clicks, capped, filled by the novelty slot", with a gate that prints the
long-tail share and claims nothing under the sample floor.

**Decision.**

- **Gem = conversion among the overlooked.** Eligible at `visitors >= 5`; candidates are those *strictly* below the
  median clicks of the eligible set; ordered by `clicks / visitors`. The minimum audience exists because below five
  the rate is 0, ½ or ⅓ and the ranking becomes a coin toss dressed as a ratio. Strictly-below because a flat pool
  has no overlooked member, and `<=` quietly made every member eligible in exactly that case (the test caught it).
- **The shelf sits third**, ahead of `Undiscovered`: a statement about conversion is more specific than a statement
  about momentum, and the cross-shelf rule (D43) means the more specific claim gets first pick of the shared tail.
- **Capped like every other shelf** (one slot per member per page, cohort share), and **the novelty slot fills what
  the caps leave empty** so an eligible member is not permanently invisible because six others got there first.
- **The long-tail share is printed, with two floors**: 200 impressions and 8 members in the pool. Under either, the
  verdict is `NO VERDICT` with the number that failed — not a small claim, a refusal.

**Rejected alternatives.**

- *Rank gems by endorsement count.* It rewards being known, which is the failure mode the shelf exists to correct.
- *Use `visitors_7d` for the rate.* It is the momentum signal already used by `Undiscovered`; two shelves on one
  signal is one shelf with two headings.
- *Include everyone below the median, however small.* A member with four visitors and four clicks tops the list
  every time, and the list becomes "profiles with one reader". The floor is the whole difference between a rate and
  a coincidence.
- *Report the share under the floor with a caveat.* A caveat under a number is read as the number. This site already
  has the discipline in `orbital eval` (`NO VERDICT` under 30 paired readers); a second instrument gets the same rule.
- *Cut the members floor and rely on the impression floor.* Live proved why not: 224 impressions over seven days, two
  members, and a "50.0% long tail" that is one member out of two. The number was arithmetically correct and told you
  nothing, which is the most dangerous kind.

**Consequences.** **199 tests**. Gates: removing the `clicks < median` filter puts the loud members on the shelf
(`the loud members are not overlooked: ["quiet_gem", "loud00", …]`); removing the audience floor makes a 4-visitor
member a gem; removing the verdict floor turns `NO VERDICT` into `long tail: 9.1% of 110 impression(s)`. Live:
`orbital impressions --days 7` → `home: 224 impression(s) in the last 168h, 2 member(s)` and
`NO VERDICT — 2 member(s) in the pool; a tail needs at least 8 to mean anything`. **The shelf itself cannot render
on live**: two members, both already on `For you`, and the cross-shelf rule gives each member one slot — so this step
ships with its gate met by refusal and its shelf proven on fixtures, and the ledger says exactly that.

One knock-on: `the_undiscovered_shelf_...` asserted a *named* member led that shelf, and moving `gems` ahead of it
took that member. The test now asserts the property (only tail members, each with a why line) instead of a name —
the second time the same lesson has been paid for, which is why it is written into D46 and repeated here.

## D51 — Floors: the reader's preference is the last word, and it never becomes a filter

**Context.** The roadmap asked for a tag or category that a reader *or* the instance can rank away: multiplicative,
capped, and reported when it matches nothing. The estate crate already had the arithmetic (`polaris_candidates::floor`,
0.50 per rule, 0.60 together, `Applied` reporting the match) and had been imported since the shelf work; nothing in
Orbital called it.

**Decision.**

- **Adopt the crate's arithmetic and own only what it refuses to know**: what a name means (a tag, or `v:<slug>` for a
  category), and what an unapplied floor reads like in a response.
- **`?not=` on the address, nothing stored.** A floor is a view of a list, so a shared link shows the same ordering to
  whoever opens it, and the site keeps no record of what anyone dislikes. The instance may also declare floors in
  `FLOORS_FILE`, loaded at boot and refused by name if out of range.
- **Every discovery list takes the floor**, not only Top: `rank_top_floored`, `rank_trending_floored`,
  `rank_new_floored`. A preference about a list that only holds on one list is not a preference.
- **The floor is applied last on every shelf**, after the budget, the MMR pass, the exposure caps and the cohort
  promote. This is the decision that took a live measurement to find: the first version applied the floor inside the
  ranker only, and on live a 0.5 floor changed nothing — the cohort rule promoted the floored member back to the top,
  because the member being floored is usually the one with less exposure. A stated preference outranks an automatic
  quota.
- **Refusals are notes, not 400s**: a weight above the cap, or a name carrying a colon, renders the page with a line
  naming the word that was not understood. A typo must not look like a preference that worked, and must not cost the
  reader the page either.
- **The vocabulary stays the reader's**: "ranked away", "matches nothing here". The words *floor*, *prior*, *gravity*
  never reach a page (the silence gate walks the same surfaces).

**Rejected alternatives.**

- *A subtractive penalty.* It can send a score negative and inverts the order among the floored members, which is the
  one ordering the reader is most likely to check.
- *A hard filter / a "hidden" flag.* It makes a member unreachable by a click the reader did not know they made, and
  it turns a preference into an editorial act — the operator authors nothing (D44).
- *Storing the reader's floors in the database.* It needs an account to mean anything, and it records tastes. The
  address is enough for the frictionless case this site is built for.
- *Clamping an out-of-range weight.* A typo silently becomes 0.5, which is a ranking change nobody asked for. Refused
  by name instead.
- *Letting the cohort promote win.* Measured, not argued: with 2 members and real numbers, a 0.5 floor on the leader
  moved nothing, because the promote lifted it back. The floor runs last.

**Consequences.** **206 tests**; the gate has three mutations that bite: removing the floor from the ranker leaves the
floored member first, making an unapplied floor silent removes the sentence, and dropping `FloorRule::checked` lets
0.9 through. Live: `/` → `criticalnexus, steeltitan`; `/?not=rust:0.5` → `steeltitan, criticalnexus` with
`ranked away: 1 profile lower (@criticalnexus)`; `/?not=typo_here` → `matches nothing here — check the spelling`;
`/?not=rust:0.9` → `has weight 0.9; the cap is 0.5`; `orbital doctor` prints `PASS floors none declared
(FLOORS_FILE absent)`; `/@criticalnexus`, `/v/dev` and the similar-members API all still 200.

## D52 — The entity substrate: the key is normalised by the database, and erasure takes words not catalogue

**Context.** Phase D is the substrate for everything after it: things that are not members (a site, a work, a place),
their categories, tags, edges, reviews, votes, ballots and the imports that will fill them. SPEC §5b had described the
tables since v6 and nothing existed. The step's gate: `cargo test` green, a duplicate `canonical_key` refused with the
constraint error visible, and normalisation table-driven over `www.`, a trailing slash, a fragment and an uppercase
host.

**Decision.**

- **The key is normalised by the database, at write time, in one function.** `canonical_key(text)` lowercases the
  scheme word of an identifier (`isbn:978-…`, `imdb:tt…`), and for a URL emits `url:` plus the address with the
  fragment, the trailing slash and the `www.` stripped and the host lowercased. A `BEFORE INSERT OR UPDATE` trigger
  applies it and refuses an empty key, so no Rust path can write an unnormalised key and two importers cannot disagree
  about what "the same page" means.
- **The scheme stays in the key** (`url:https://…`), because SPEC §5b always showed it that way and because the prefix
  is what makes an identifier and an address distinguishable at a glance in a database.
- **An identifier key is not a URL.** Its value is only lowercased at the scheme; the identifier's own canonical form
  belongs to its standard (`commons-identify`), not to this function.
- **Normalisation rules are code, and the *test* is the table.** Five `(raw, expected)` rows drive one test. The rules
  are not a table because a rule row can be deleted after the fact, and deleting "strip the fragment" retroactively
  makes two rows that were one key collide in a way the unique index cannot repair; a rule list is a schema decision,
  not a setting.
- **Merge is non-destructive.** `merged_into` is a column, `CHECK (merged_into <> id)` refuses a cycle of one, and a
  merged row stays resolvable while pointing at its survivor.
- **Erasure is scoped to the person's words.** `reviews.user_id` and `review_votes.user_id` cascade, so an erased
  account takes its reviews with it; `entity_edits.user_id` and `entity_people.user_id` are `SET NULL`, so a page's
  history survives without its author. Nothing cascades from `users` to `entities`, which the test asserts by deleting
  a contributor and reading the catalogue back.
- **Contribution stays open at the schema level (D28).** `reviews`, `review_votes`, `entity_edits` and `ballots` all
  carry a nullable `visitor_hash` beside a nullable `user_id`; the constraint is "an author, of some kind", not "an
  account". `users.password_hash` becomes nullable so a shell row (a claim, a federation-only actor) can exist without
  a way to log in, and `users.claimed_at` records the claim.

**Rejected alternatives.**

- *Normalising in Rust before the insert.* Every importer, every seed and every future federation delivery would have
  to remember; the second one to forget creates a duplicate. The database is the one writer that cannot be bypassed.
- *A `canonical_key_rules` table.* It reads as configurability and behaves as a schema migration with none of the
  record-keeping: remove a rule and existing keys become wrong with no way to detect it, which is exactly the failure
  the unique index is there to prevent.
- *`ON DELETE SET NULL` on `reviews.user_id`.* Measured, not argued: it makes the CHECK constraint fail *inside the
  user's deletion*, so erasing an account is refused by the database until every review is deleted first. The
  constraint and the cascade have to agree, and they agree on "the words go".
- *A per-instance UUID as the join key.* SPEC §5b already refuses it: federation needs a key two instances can compute
  without asking each other.
- *Keeping the ledger's "0006".* The file is 0009; pretending otherwise breaks the append-only rule for a number.

**A finding that corrects the next step.** The roadmap's step 2 assumes `commons-identify` covers "URL → key; imdb:,
isbn:, tmdb:, musicbrainz:, atproto:". Measured against the shipped crate
(`~/code-local/rust/commons/crates/commons-identify`): it knows **isbn, tmdb, musicbrainz, isrc, wikidata** and
nothing else — no URL scheme, no `imdb:`, no `atproto:`. So adopting it cannot replace the URL normalisation this step
wrote, and doing both would be the two-implementation failure D31 forbids. The ledger step is rewritten accordingly:
the crate supplies the *identifier* half, and the URL half stays where it is, with the overlap (nothing, today) named.

**Consequences.** **209 tests**. Gate: `cargo test` green; a duplicate key refused by name
(`entities_canonical_key_key`), including four variants of the same page; normalisation driven from a five-row table.
Four mutations bite (unique index dropped, fragment kept, host not lowercased, self-merge allowed). Live: schema
version **9**, all **11** tables present and **empty** (`entities 0, categories 0, reviews 0, import_runs 0`),
`canonical_key('HTTPS://WWW.Example.com/x/#frag')` = `url:https://example.com/x` = `canonical_key('https://example.com/x')`,
`isbn:978-0-306-40615-7`, the three indexes and the self-merge constraint present, `links.entity_id` added,
`users.password_hash` nullable and `users.claimed_at` present. Every public surface still 200, the word *entity* appears
nowhere on the home page, and `/entities` is 404 — a substrate step changes no surface, and the gate says so.

## D53 — Phase D is parked: keep the substrate, stop building the product

**Context.** The entity substrate shipped (D52, schema v9) and is empty. The roadmap's next ten steps build a product on
it — an entity page, micro-reviews, ballots, entity shelves, a TUI. The owner, on 2026-11-10, said he was already happy
with the site as it was, asked whether entities were worth it at all, and then chose: *freeze Phase D — junk links,
empty verticals, then seed and claim.*

**What the numbers said, measured before the decision.**

| Measure | Value |
|---|---|
| Visible members | **2** (one is the operator) |
| Links / distinct URLs | 24 / 20, of which **5 were a smoke test's `example.com` rows** |
| Verticals | 10 configured, **4** with a member, **6** empty and advertised in the nav |
| Outbound clicks, all time | **195** |
| Answers to "who else is on this thing" | **1**, and the URL was the test fixture |

**Decision.**

- **The substrate stays.** It is schema, it is empty, it is reversible, and it is the join that dedupe, an honest
  import and a claim all need. Deleting it would be spending a migration to undo a migration.
- **The product is parked**, with the roadmap's own text preserved verbatim under `### Parked` and the number that
  brings it back: **≥ 20 entities contributed by strangers, or ≥ 25 visible members**. The loop's rule becomes "the
  first step that is neither Done nor Parked", so a parked step cannot be picked up by momentum.
- **The order that replaces it** is the owner's: housekeeping, then the contributor and the seed, then the claim, then
  the work that needs no entity at all (estate search, one config file, capability gates, the CLI, the export, the
  federation spike).
- **The two housekeeping items shipped with this decision**, because they were the visible defects: the fixture rows
  are deleted and a repeat becomes a `doctor` FAIL, and a vertical with nobody in it is no longer offered on the front
  page or in the nav (its page still answers 200 — hiding a live page from its own index lies in the other direction).

**Rejected alternatives.**

- *Build the entity page anyway, because it is already designed.* The roadmap's order was written before the numbers
  were this clear; a page per thing when there are two things is a page per nobody.
- *Delete the entity tables to "freeze" honestly.* A parked, empty schema costs nothing and deleting it costs a
  migration plus the guarantee that the next attempt re-finds the same shape. Freezing is a decision about the *next
  step*, not about the schema.
- *Hide empty verticals by deleting them.* They are real rows the owner configured, several will have members later,
  and `/v/<slug>` is a URL that may already have been shared. Hidden from the index, live as a page.
- *Keep the fixture rows and only hide them.* They were already hidden and still counted in `user_verticals` and in the
  link-health totals, which is exactly the kind of invisible falsehood a ledger is supposed to prevent.

**Consequences.** Open steps **14** (was 24); parked **10**; shipped **27**. `doctor` gains a `fixtures` line that FAILs
if a hidden test-shaped member ever exists again. The front page and the nav offer only populated verticals; the API
keeps the full taxonomy, because publishing a count of zero is honest and offering a door with nobody behind it is not.

## D54 — The roster arrives in bulk, and two ceilings were hiding behind a small one

**Context.** The directory was imported from the owner's X following list: 2,130 profiles, 4,050
links, 5,103 tags (`scripts/x-following/`, DECISIONS D9's one surface, adult accounts in `nsfw`).
Every number in the site's arithmetic had been measured on a roster of two. Two of them were not
ceilings at all, they were the absence of one:

- `shelf::build` handed the whole member list to `polaris_candidates::select`, whose MMR is O(n²).
  At 130 members the page took 130 ms; at 2,132 it took 31 s and the proxy answered 504. Both
  ordered shelves now pass their source list through `capped()` (`CANDIDATE_CAP`).
- `orbital og` rewrote and re-rasterised every card on every deploy, every `ExecStartPost` and every
  daily metadata run: 4,266 `rsvg-convert` processes, ~19 minutes per restart. A card is now written
  only when its SVG text changed (`ops::stale`), and its PNG only when the SVG changed or the PNG is
  missing. Second run: `(0 rasterised)`, one `openat` per card.

**Decision.** The pool cap and the card skip are the declared answer, not a workaround: a shelf may
consider `CANDIDATE_CAP` candidates (already true for `For you` through `compose`) and an artefact is
regenerated when its input changed. Neither changes a ranking: at `lambda = 1.0` the head of `Rising`
and `New` is still the ranker's own head, and the frozen equality test plus a new pool-three-times-
the-cap test hold it.

The import also crosses D53's own return condition — "≥ 25 visible members" — without being the kind
of membership that condition was written about: these are curated, unclaimed profile rows, not members
who joined, contributed or can be asked anything. **The park stands until the owner reads that number
against the condition**; nothing in this decision unparkes Phase D.

**Rejected alternatives.**

- *Raise the proxy timeout.* 31 s is not a page, and the cost grows quadratically — the next import
  would need a bigger number, not a smaller one.
- *Cache the home page.* It is per-visitor (tags, weights, gravity dial, exposure caps), so a shared
  cache would serve one reader's lens to another. The cap costs nothing and keeps the composition.
- *Skip `og` entirely.* The PNG is what social networks embed; the fix is to not redo work, not to
  stop doing it.
- *Place the roster's SFW-looking accounts in SFW verticals.* 2 of 2,130 qualified; the expensive
  mistake is an adult account in a SFW vertical (D9), so the classifier defaults to `nsfw` and only
  moves an account out when nothing adult matched.

**Consequences.** Home renders in ~1.4 s at 2,132 members under a load average near 18 (was 31 s and
a 504); a deploy no longer spends nineteen minutes drawing cards. `doctor` reports 0 failures — the
uptime probe had been failing because it timed the home page. Link health is 4,050 unchecked and the
daily checker covers 500/day, so the catalogue's quality gate takes eight days to see the new links.

## D55 — The roster is a registry import, and the rule that keeps it a directory

**Problem.** 2,132 members is a community; a directory of adult creators is not. StashDB (115,266
performers) and FansDB (18,086) are the closest thing the adult web has to an authoritative registry,
and both expose every performer with the socials their record carries. The question was not whether to
import from them but which rows make a profile rather than a row in a database.

**Decision.** A performer is imported when their record carries **at least one surface of their own** —
X, Instagram, OnlyFans, Fansly, ManyVids, TikTok, Reddit, a link-in-bio page, a personal site. IAFD,
Boobpedia, IMDb, Data18, ThePornDB and studio pages are evidence that a person exists, never a place to
send a reader, and a performer with nothing but those is not imported. 86,534 of 133,352 records are
excluded by that rule; 44,817 are imported, plus 13 that appeared between the sweep and the crawl.
Dedupe is by link identity (an X handle or a creator URL Orbital already has), never by name.

Two bugs in that rule, both found by measuring rather than by review: treating the first path segment
of any link as a handle made `manyvids.com/profile` collide with `reddit.com/user` and reported 15,132
performers as "already on Orbital" (the real overlap is 2,001); and a one-character name produced the
handle `j`, which `users_handle_shape` rejects.

**Rejected.** *Import everything the registries know.* It triples the catalogue with profiles whose
only link goes to another catalogue, which is a link farm with a logo. *Import a hand-picked top
slice.* Popularity in the registries is scene count, which measures who was cast, not who publishes —
and the whole point of Orbital is that the ranking is our own measurement. *Import only performers
with an OnlyFans/Fansly.* It would drop the X-and-Instagram creators, who are the majority of what the
X following import found.

**Consequences.** 46,949 members, 250,823 links, 160,603 tags. The tag vocabulary is derived from the
links present (`onlyfans` 29,981, `instagram` 22,127, `amateur` 22,043, `pornstar` 3,249, `trans`
2,342), not from anyone's editorial reading of a bio, so it is reproducible from the source record.

`member_stats` had to be rewritten first: eight correlated probes per member is free at 2,132 and is
~20 s per list page at 46,949, so list pages now aggregate each table once (`member_stats_from`). Home
at 46,949 members measures 2.3–3.9 s locally *under a load average of 26 from unrelated work on the
host* — the SQL half is 410 ms (EXPLAIN ANALYZE on the real query), the rest is decoding 47k rows and
ranking them per request, twice on the home page. That is the next ceiling, and the fix is a
short-TTL roster cache (tag-overlap narrowing would change what "neighbours" means), not a wider
index. Link health, at 250,823 links and 500 checks a day, is a 500-day pass — the daily budget, not
the checker, is what has to change.

## D56 — A link-in-bio page is one hop, and the hop is worth taking

**Problem.** The registry import carried whatever URLs a record had, and 13,784 of them point at an
aggregator — linktr.ee 8,798, allmylinks 3,243, beacons 1,031, link.me 413. Those pages are a list of
somebody's elsewhere: opening them is the difference between a profile that says "they exist" and one
that says where they actually are. The X-following import already did this for 303 pages; the registry
rows are the same problem two orders of magnitude larger.

**Decision.** Every aggregator URL the roster points at is fetched **once** (a cache keyed on the URL,
so a later run costs nothing), and the creator surfaces it links to are kept: X, Instagram, OnlyFans,
Fansly, ManyVids, TikTok, Reddit, Telegram, Spotify, a personal site. A page that yields none adds
nothing — enrichment can add a link to a member, never create one.

Two rejections are the rule, and both came from looking at real output rather than at the code:

- **An asset is not a surface.** `static2.onlyfans.com/.../of-logo-b.jpg` was being read as the
  identity `onlyfans.com:static`, which would make every profile that hotlinks the catalogue's logo the
  same person. CDN subdomains and media extensions are rejected in `classify()`, where the identity is
  defined, so the registry importer is protected too.
- **An unknown host is a guess.** A page's body is full of wishlists, consent scripts and bare route
  words (`tiktok.com/`); only hosts with a known grammar produce a link.

`merge.py` exists because `build.py` cannot do this: it skips a performer whose identity is already on
Orbital, so a second build emits nothing for the 44,817 members the first one created and their new
socials would never reach the staging table. Merging keys on the handle and inserts only missing links,
appended after `max(position)` — the existing order is the record's, a discovered social is an
addition.

**Measured.** 11,686 distinct aggregator URLs; 4,870 answered with a creator link (41 %); 20,300 creator
links found; **11,639 new links on 4,513 members**, and **8,066 tags** their kinds imply. A second run
of `merge.sql` reports `INSERT 0 0` on both statements. The 5,444 pages that answered nothing are
linktr.ee 429s (a soft block that decays; `retry.sh` retries 250 every four hours) and 23 dead
linkr.bio / campsite.bio pages.

**Rejected.** *Re-run `build.py` and `import.sql`.* Reported above: the identity check is what keeps
the import small, and it is exactly what makes a second build useless for existing members.
*Keep every URL a page mentions.* A profile would become a copy of the page's chrome — its CDN, its
analytics, the creators it recommends. *Treat the aggregator page as the profile.* It is a
third-party redirect between the reader and the person; it stays as one link among many, not as the
destination.

**Consequences.** 262,493 links and 173,814 tags. The link checker's budget (500 a day) is now a
year-long pass over the roster's links, which is D55's open point and this decision's main debt: the
number that has to change is the budget, not the checker.

## D57 — Two more registries, one negative result, and 1,191 members

**What was added.** ThePornDB and Pawchive, plus a re-read of the two stash-box instances against the
roster as it stands after D56.

- **ThePornDB** (`theporndb.net/graphql`, Bearer auth). It is a *different dialect* of the same idea:
  `sort`/`direction` are strings, not enum literals, and `count` is the page's row count, not a total.
  Its `page` input stops answering new rows past ~150, so the accessible catalogue is **15,000** of an
  unknown larger number — a ceiling the server imposes, not one we chose. Its performer pages are behind
  a login, so a row carries no source link (a dead link is worse than no link). Yield: **164 new
  creators** after identity dedupe.
- **Pawchive** (`pawchive.py`) walks `/patreon/user/<id>/recommended` breadth-first, two requests per
  node. From the seed the graph is **347 creators at depth 2** — it exhausts before any ceiling. 346
  imported, as `artist` + `patreon`, bio "Illustrator publishing on Patreon." Calling a Patreon
  illustrator a performer would be a sentence the source cannot support.
- **X lists — negative result.** `1.1/lists/list` still answers (58 lists, 16,407 memberships on the
  operator's account) but `1.1/lists/members` answers `404 "that page does not exist"` from both
  `api.x.com` and `x.com/i/api`. The replacement is a GraphQL operation whose query id lives in the
  logged-in app bundle. **Nothing was imported from lists**; `scripts/x-following/lists.py` is kept as
  the record of the finding.

**The re-read.** StashDB (160,266), FansDB (18,086) and ThePornDB (15,000) = 143,352 distinct records;
84,499 already on Orbital by link identity, 96,008 with no surface of their own, **845 new** (fansdb
359, stashdb 322, theporndb 164).

**Measured.** 46,962 → **48,153 members**, 250,854 → **264,909 links**, 165,748 → **176,442 tags**.
The 845 rows brought 1,827 links, of which 80 aggregator pages were expanded to 243 more; re-running
`merge.sql` and `import.sql` reports `INSERT 0 0` on every statement.

**A bug the Pawchive rows exposed.** A Patreon identity is `patreon.com/user?u=<id>` — the path segment
is the word "user", which `ROUTE_WORDS` erases, so every Patreon creator looked like the same person;
and a handle derived from the id was the digits themselves. `classify()` now returns `patreon:<id>`,
and a numeric handle falls back to the name.

**Consequences.** The roster is now three audiences, not one: performers (46,961), illustrators (346),
and the import's own operator accounts. The vertical for silver is still `nsfw` for all three; if the
operator wants them separated, that is a vertical decision, not an import one.

## D58 — Rebuild the catalogue on the substrate we already shipped

**Problem.** Four bulk imports put 48,151 unclaimed shells in `users` and left `entities`,
`categories` and `import_runs` empty. Every discovery surface still asks "which members?" and decodes
the whole roster twice per request: `/` 3.1–3.8 s, `/v/nsfw` 4.8 s. The site calls 48,151 people who
never asked to be in it ranking members. The entity substrate from D52 was built for exactly this and
has never been filled.

**Decision.** Refactor to an entity-first catalogue in six gated steps (`docs/SPEC.md` §7,
`docs/PLAN-V4.md`): fill the substrate from the roster, move the read path one surface at a time,
add claim proof and erasure, receipt ingestion, put a scale contract on the read path, and require an
eval before further ranking changes. The first backfill creates a `person` entity per shell with a
database-normalised canonical key; a later step promotes own surfaces to `site` entities with
`entity_edges(relation='runs')`. An unclaimed shell is a catalogue entry with a claim CTA: `noindex`,
never on a shelf, never in search or feeds. D27 (silent prior), D28 (open contribution) and the
estate's adopt-by-deletion rule are unchanged.

**Rejected alternatives, with the reason each lost.**

- *Keep the member-centric model and add a cache.* That makes the 3-second page fast while leaving
  the product claiming that 48,151 unclaimed rows are members. The slow page is a symptom; the model
  is the cause, and the cache is still M5's work once the read path reads the right table.
- *Hide all shells and start with a two-member site.* It is the only way to make the Nov 10 "stubs,
  not members" advice literal, and it deletes the entire directory the last two sessions built. A
  page nobody can find cannot be claimed. Visibility for a shell is a claim CTA and `noindex`, not 404.
- *Write a new `stubs` table, or a new `pending_entities` table.* Both already exist as `entities`
  with `origin`/`source`/`imported_at` and `users.claimed_at` from migration 0009. Adding a third
  store is the two-implementation failure D31 forbids.
- *Promote each link to a `site` entity in the first backfill.* It would multiply 48k people into
  roughly 267k entities, including aggregators and CDN assets the importer already rejects as
  surfaces. The promotion needs the identity rules and its own gate, so it is a later step.
- *Turn claim and erasure on before the entity read path exists.* A claim on a page the site does not
  serve is a button with nothing behind it. Claim moves up from Phase H to M3, after the surface.

**Consequences.** `orbital catalogue` is idempotent and writes an `import_runs` receipt; `doctor`
FAILs while shells outnumber subjects. The Nov 10 open list in `docs/ROADMAP.md` is marked historical
and the refactor ledger is the only source of "next". Until M2 lands, the public pages are unchanged
and the entity rows are substrate: filled, receipted, and invisible to readers. The 30-day claim
conversion rule will be fixed in M3 before any further bulk import.

**M1 landed (2026-11-16).** The live backfill inserted 44,581 person entities and 163,948 tags,
linked all 48,151 shells as subjects (3,570 sharing a canonical surface are one entity), and wrote
four receipts; the fourth apply affected zero rows. `doctor` now fails the moment the subject count
falls below the shell count. The entity rows remain substrate: no public page reads them until M2.

**M2a decision (2026-11-16).** The first entity read on the home page is a bounded `LIMIT 6` query
over `entities`, rendered as a "Recently catalogued" section. "A shell is `noindex`" applies to the
entity page M3/M2c will create; until that page exists there is nothing to index, so the current
surface links to the subject's existing profile with `rel=nofollow` and a claim CTA and does not
enter any shelf or ranking. The three member shelves are untouched by M2a.

**M2a landed (2026-11-16).** Live `/` 4.61 s against a 7.98 s baseline measured in the same session;
`data-shelf="catalogue"` present once, seven claim CTAs, `/v/nsfw` and `/@thekayluxx` still 200.
`doctor` still reports `PASS catalogue`. The host release build was blocked by another project's
build lock, so the release binary was built from the host's freshly built bundle on the workstation
and installed with `install -m 755`; the service was restarted and healthz answered 200.

**M2b decision (2026-11-16).** Vertical cards now read at most 24 decoded rows per vertical plus one
indexed `count(*)`, instead of decoding all 48k rows once per populated vertical. The candidate ORDER
BY is a selector for the existing `rank_top`, not a new ranker; vertical-context stats (D1) are kept.

**M2b result — NO VERDICT on latency.** `vertical_bounds` 1 passed, `entity_read` 1 passed, `http home`
4 passed; live home still 200 with the nsfw pill reading 48150 and `PASS catalogue`. Same-session
timings went 3.77/2.96 s before to 6.54/4.81/4.87 s after, but host load changed, so the comparison
does not prove a regression or an improvement. The SQL still sorts all 48k aggregated rows before
`LIMIT`; only the decode and the pill count are bounded. **Unblock for the latency gate:** push the
candidate selection into a CTE that restricts each aggregate subquery to the chosen 24 user ids, so
the sort is over `source_hits` groups rather than the decorated roster. That work is deferred to M5,
which already owns the scale contract. M2b is "bounded decode shipped, latency gate deferred", not
"Done".

**M2c vertical page (2026-11-16).** `/v/{slug}` rendered 100 cards after decoding all 48,150 members
of the vertical. It now decodes a 300-row candidate pool (3× the rendered page) and reads member
count, visitors total, trending count and tag counts from small SQL aggregates. `rank_top` still owns
the order inside the pool; rows beyond 300 were never rendered. Live `/v/nsfw` went from 7.41 s to
1.64 / 2.39 / 1.74 s in the same session, header 48150 people, 100 rows, `PASS catalogue`, and
`/v/dev` 200. Gate: `vertical_page_bounds` 1 passed, `http vertical` 7 passed. Feeds, search and
sitemap remain inside M2c; M5 still owns the deferred M2b pushdown.

**M2c feeds and sitemap (2026-11-16).** `feed_json`, `feed_xml` and `vertical_feed` decoded the whole
roster to emit 100 items; `sitemap` decoded a whole vertical to ask whether it was empty. They now
use `all_members_limited(100)`, `vertical_members_limited(100)` and `vertical_member_count`, with the
same order and content. Gate: `feed_bounds` 1 passed, full `http` suite 69 passed. Live `/feed.json`,
`/feed.xml`, `/v/nsfw/feed.json`, `/sitemap.xml` all 200 with exactly 100 feed items and the nsfw URL
in the sitemap; timings 1.21 / 0.82 / 0.87 / 0.48 s. Search remains inside M2c; M5 still owns the M2b
pushdown.

**M2c search and M2 close (2026-11-16).** Search queried only users while 399 live entities matched
`patreon`. It now adds a 12-row bounded `search_entities` shelf over title, description and tags, with
claim CTAs and `nofollow` for unclaimed shells; the 60-row member result is unchanged. Gate:
`search_entities` 1 passed, full `http` suite 69 passed. Live `/search?q=patreon` 200 in 2.14 s with
`data-shelf="catalogue-search"` and the real title `11_22 AI (Patreon)`; an unmatched query has no
catalogue shelf; `doctor` PASS catalogue. M2 is Done; M5 still owns M2b's deferred pushdown.

**M3a claim proof and erasure (2026-11-16).** `users.claimed_at` existed but no code wrote it, so
48,151 shells had no claim or removal path. A public `/api/claim-token` exposes the one-time token
(useless without control of the external profile); `/api/claim` resolves the Bluesky handle through
the PDS and requires the token in the profile description before `store::commit_claim` will write.
The commit sets password, `claimed_at`, bsky fields, `entity_people.claimed_at` and a claim receipt in
one transaction; a second claim is a 409. `orbital erase --handle <h> [--apply]` deletes the shell,
its exclusive entities and everything naming them in one transaction, keeps entities shared by other
subjects, and reports counts with an all-zero second run. Gate: `claim_erasure` 1 passed (mock PDS,
400 unproved / 200 proved / 409 repeat, dry run = apply, zeros on repeat), `http` 69 passed.
Live: claim-token 200, unproved claim 400 with `Bluesky does not know that handle`, no claim receipt
and 0 claimed shells, home 200, `erase --handle does-not-exist-xyz --apply` all zeros. Remaining in
M3: the 30-day conversion count and the rollback rule before more imports.

**M3b conversion count and rollback rule (2026-11-16).** `orbital claims [--days 30]` prints receipt,
claim, shell and erasure counts plus conversion over `shells_now + claims_in_window`; an empty
population prints `NO VERDICT`, not 0%. Gate: `claim_conversion` 1 passed, `http` 69 passed. Live
`orbital claims --days 30` prints `receipts 0, claims 0, shells 48151, erasures 0, conversion 0.00%`;
psql cross-check is `0|0|48151|0`; `/`, `/v/nsfw`, `/search?q=patreon`, `/feed.json` all 200.

**M4 import gate, fixed before any new import (M3b).** No new import stage may run while 30-day
conversion is below 1% **and** fewer than 5 people have claimed in that window. If an import runs,
every row it creates must carry that run's `import_runs` id in its note; rollback is to stop the
runner, delete exactly the rows with that run id, and use `orbital erase --handle` for a person who
asks to leave. M4's gate must show a second run inserting 0 rows before the stage is called idempotent.
Live today: 0 claims / 0% — **M4 is parked**. Unblock: either the floor is met, or a D58 override is
recorded explaining that this import is seed data rather than a live directory.

**Operator decision (2026-11-16, via clarify): keep M4 parked.** The explicit choice was to wait for
≥1% 30-day conversion or ≥5 claims rather than record a seed-data override. No override exists; do not
treat silence or a future "just import it" as one. Reopen M4 only when `orbital claims --days 30` meets
the floor or a new recorded decision reverses this one.

**M5a two-phase vertical candidates (2026-11-16).** `vertical_members_limited` decorated the whole
roster before `LIMIT`: `member_stats_from` aggregated tags, verticals and endorsements for 48k users,
then sorted. It now selects bounded candidate ids from `user_verticals` plus a small `source_hits`
aggregate, then decorates only those ids with `array_position` order. Fields and ordering unchanged.
Gate: `vertical_bounds` 1 passed (candidate ids equal the decorated ids, leader first, tail absent),
`http home` 4 passed, `vertical_page_bounds` 1 passed. Same-session live, n=3, no interval: home
2.19/2.30/2.06 s → 1.97/2.04/1.97 s; `/v/nsfw` 0.86/0.84/0.89 s → 0.73/0.71/0.69 s; header 48150 and
100 rows unchanged; `doctor` PASS catalogue. This closes the unblock D58 recorded for M2b. **M5b link
health coverage remains open.**

**M5b link coverage and check order (2026-11-16).** `doctor` printed checker freshness but not the
denominator behind "1 failing", and `links_to_check` ordered never-checked links first, so a known
break could sit behind 266k unchecked rows. `doctor` now prints total / unchecked (with percentage) /
failing / clicked; `links_to_check` budgets failing (any `fail_count > 0`) → never-checked → clicked →
rest. First deploy exposed a definition mismatch: coverage counted `fail_count > 0` (2) while
`/api/v1/stats` counts the 3-failure badge (1); `link_health_coverage` now uses
`health::FAIL_THRESHOLD`, with a `fail_count = 1` fixture pinning the distinction. Gate:
`link_health_coverage` 1 passed, `http` 69 passed. Live `doctor` prints
`PASS link coverage 267461 total, 266942 unchecked (99.81%), 1 failing, 21 clicked`, matching stats
`total 267461, unchecked 266942, failing 1`; `/`, `/v/nsfw`, `/feed.json` 200. No checker run against
the live host: ordering is proven by the fixture, not by walking 267k links. M5b is Done; M6 is next.

**M6a entity evaluation and committed baseline (2026-11-16).** `orbital eval` judged member cards
while the site serves entities. Added `orbital eval --entities`: cases are entities reached through
`entity_people(role='subject')`, arm A is `created_at` recency, arm B is visits/clicks scaled by the
viewer's entity-tag lens, with the same `polaris-eval` nDCG@10, paired bootstrap and 30-case floor.
The member evaluator is untouched. Gate: `eval_entities` 1 passed (the metric sees an older
lens-favoured entity beat recency; 2 cases → NO VERDICT/exit 1; a stale seed counted as missing),
existing `eval` 4 passed. Live emitted only 2 seeds — only two sessions have clicked a path reaching
an entity — and `eval/golden-entities.json` records them. Live `orbital eval --entities` prints
`NO VERDICT — 2 cases, 0 seeds missing, A 0.0000 / B 0.8155 ... only 2 paired readers; the floor is 30`,
exit 1. Member eval still prints its historical `VERDICT: better — 125 cases`. An entity ranking
change stays locked until the floor is met; lowering the floor or inventing cases would defeat the gate.

**D59 — the public surface is part of the contract, and the estate already owns the error envelope
(2026-11-16).** A browser and vision pass on `/`, `/v/nsfw` and `/search?q=patreon` at 1280×900 and
390×844 measured: the phone header hid all eight nav links with no menu control; brand and nav links
were 25–37 px high; the hero `h1` began at x=217 while sections began at x=96 (two grids on one
page); `/v/nsfw` heading order was `[1,4,4,4]` and `/search` `[1,3,2,4,4,4]`; the home and search
catalogue wrapped `<a href="/app/#/join">` inside `<a class="vcard">` (invalid HTML); generated avatar
ink `#0a0b12` on `#b10acb` measured 3.53:1; the search placeholder clipped at 390 px; there was no
manifest, theme colour or `color-scheme`; and `/api/v1/nope` emitted `invalid`/`unauthorized`, which
are not in `estate/contracts/error.schema.json`.

Chosen: adopt the existing `polaris-core` envelope instead of writing another serializer, and fix the
shell in place. Rejected: a new orbital error crate (duplicates a 14-code set with six existing
adopters), and extracting link-health into a shared crate this turn (orbital has the only full
implementation and darkhold's checker is a different shape; the estate rule is no extraction on one
caller). `AppError` keeps orbital's meanings and maps once onto `ErrorCode`; `ApiError` delegates the
wire shape, caps the message through the crate and returns `internal error` for a 500 while logging
the cause. The shell gains a `<details>` phone menu, 44 px targets, one page grid, valid card markup,
`<h2>` empty states, white avatar ink over a dark scrim, a short placeholder, a manifest and
`color-scheme: dark`. Gate: `api_error_contract` 7 passed, `ui_contract` 4 passed, `http` 69 passed.
The audit script and route list are committed under `scripts/site-audit/` so the next pass is a
re-run, not a rewrite. Live: `/api/v1/nope` is a contract 404, malformed bodies are `invalid_request`
or `unprocessable`; axe 4.10.2 reports 0 violations (home 25 passes, search 23, vertical 20), with
`color-contrast` incomplete only on gradient/pseudo-element surfaces; the probe measured 180 text
nodes and found no contrast failure. Remaining: no service worker/offline mode, and the 84–89
`color-contrast` incomplete nodes need a manual or pixel-composited checker if a formal AA statement
is required.


**D60 — contribution starts open, the log is a user surface, and the estate owns the mechanisms
(2026-11-19).** A profile add from a link failed because the only intake was account registration or
a claim of an imported shell; there was no record of the attempt, no per-client budget, and friction
was all-or-nothing. The owner asked for a detailed modlog with filters, friction that grows with the
community, and a rate limit for logged-out contributions, then clarified that users with TL≥N must
be able to review and act on the log: the admin has the first and last say but need not be involved.

Chosen: adopt `polaris-authz` for the capability verdict, `polaris-ratelimit` for the per-client
bucket and honest `Retry-After`, and `polaris-ledger` for the audit rules, private/public projection
and strictly-ordered cursor. Orbital declares one word per action (`open`/`login`/`trust(n)`/`grant`),
builds the subject from its own `users` row, owns the `contribution_log` table, and routes the
verdicts. Contribution actions ship `open`; `modlog.review` and `moderation.act` ship `trust(2)`;
`vertical.vote` and `moderation.override` ship `trust(3)`; the owner role is granted every capability
(first and last say). A moderator may only reverse contributions by someone below their own trust,
never their own, and a moderation act carries a reason (`polaris-ledger::Rules::PERMANENT`).

Rejected: a fourth local gate/bucket/log implementation (the estate owns all three and the matrix
already lists orbital as an adopter of authz and ledger); a global "contributions need login" switch
(contradicts D27 and punishes the first users); a second trust ladder (the nightly TL job owns the
number); a time-based automatic tightening (a quiet month is not an abuse signal); raw IPs in the
log (the salted hash is enough and the log has a wider audience than the bucket).

Gate: `cargo test` green — 85 lib, 69 http, 8 named `contribution` tests. Mutation proofs, each
turning its own test red with the call kept so the mutation compiles: gate removed (201 where 401 was
due), burst limiter ignored (201 where 429 was due), daily limiter ignored (201 where 429 was due),
anonymous rename allowed (200 where 403 was due), redaction reverted (null where the handle was due),
no-op logging restored (2 rows where 1 was due). Live on thinkcentre: 8 anonymous writes accepted and
the 9th `429` with `Retry-After: 10783`; `steeltitan` (TL2) logs in and reads
`/api/modlog?actor=steeltitan`, which returns the rename `Mommy Daph -> Mommy Daphomet` attributed to
`steeltitan`; `/@daphomet2` answers 200 and contains `Mommy Daphomet`; migration version 10. New
routes: `POST /api/contribute/profile`, `GET /api/modlog`, `GET /api/modlog/summary`,
`POST /api/moderation/{id}` and `orbital modlog`. No gravity or ranking explanation is written to the
log (D27 remains a boundary).

**D61 — a link is a search key, and adult results are one explicit chip away (2026-11-19).** A
search for `https://allmylinks.com/daphomet` returned no members while `/api/v1/members?q=`
returned `daphomet2`; the member existed. `store::search` already matched `links.url`, but both
search handlers removed every `nsfw_enabled` member after the query (`members.retain`, the HTML one
under `if true`), and all 3,383 allmylinks profiles are adult. A typed `www.`/trailing-slash variant
also missed because the raw `ILIKE` never called `canonical_key()`.

Chosen: pass an addressable `adult` boolean into the one search query, default false, honoured on
`/search`, `/api/v1/search` and `/api/v1/members?q=`; no cookie and no viewer-specific state.
Results opt in with a chip (`?adult=1`) and adult cards carry an `adult` pill. Link matching uses
`ILIKE` for substrings plus the database's own `canonical_key()` for exact variants; search-only
`http`→`https` equivalence is applied on both sides so stored identity is not rewritten. The
owner explicitly chose "adult results in all search behind a chip, default off" over an exact-link
exception, a cookie preference, and leaving search SFW-only.

Rejected: exact-link bypass of the adult filter (two visibility rules leak the layer through the
handle query anyway); a cookie or localStorage preference (cookies on read-only API responses break
caching and cannot serve `/api/v1/search`); a new link-search table or FTS index (one indexed
`EXISTS` already suffices); normalising URLs in Rust (`canonical_key()` is the identity function
owned by the trigger — a second copy is a second identity).

Gate: `cargo test` green — 31 suites, 85 lib, 72 http (three new named tests). Mutations: removing
the canonical arm → `left: 0, right: 1` on the `www.` variant; ignoring `adult` in the API →
`left: 1, right: 0` on the default-off assertion; removing the pill → the HTML label assertion
fails. Each mutation kept the call so it compiled. Live gate and commit recorded in the handoff.

**D62 — zero-result URL searches become a user-visible queue, gated by real activity (2026-11-19).**
The owner could not find `https://allmylinks.com/daphomet`, tried to add it, and found the profile
already existed (D61). Nothing recorded that a link was wanted, and users — not the operator — will
create most creator profiles. One small table, `wanted_links`, now aggregates URL-shaped searches
that found nobody by the site's own canonical key, with a count and first/last seen. Query strings
and fragments are stripped before `canonical_key()` sees the term; no visitor id, IP or raw term is
stored. Links already owned by a profile are excluded by the upsert and by the read query, so
claiming a wanted URL removes it from the queue without a delete job.

The owner's trust ruling: **TL0 (any signed-in user) at the start, auto-tightening to TL2 when 50
distinct contributors have an `applied` action in the last 30 days** — activity, not a calendar and
not a manual switch. `ORBITAL_GATE_TELEMETRY_VIEW` remains the owner's override. The new
`telemetry.view` capability is decided through a fresh `polaris-authz` policy on the same verdict
path as every other action; handlers contain no trust-level branch. The queue lives at
`GET /api/search-gaps`, a "Wanted" tab in `/app`, and a `doctor` line. Prefilling the contribute
form from a wanted URL closes the loop from "not found" to "profile added".

Rejected: doctor-only telemetry (users create the profiles); a fixed TL2 from day one (no active
contributors at launch); a manual env switch as the mechanism (owner asked for automatic); raw
search terms (tokens and spelling variants); a per-visitor search history (a clue turned into a
dossier); a new shared estate component (the crates already own authz/audit and this needs one
orbital-owned table).

Gate: `cargo test` green — 31 suites, 85 lib, 77 http (five new tests), 8 contribution. Mutations:
gate pinned to login → 200 vs 403 on the ramp; upsert guard removed → 1 vs 0 on an adult-owned URL;
query-strip removed → `secret` appears in the canonical key. Each mutation compiled and failed by
assertion. Live numbers and commit in the handoff.

**D63 — The guest contributes in one form, the claim CTA opens a claim form (2026-12-26).** Walking
the live site as a signed-out visitor showed the open-contribution posture stopping at four
points. A guest who added a profile got a user row with `password_hash NULL, claimed_at NULL` and
a generated handle: `register` with that handle answered 409, `login` had no password, and the
only route in was `POST /api/claim` — a Bluesky proof with no UI. The success screen said "Sign in
to manage it", which could not work. A repeat of the same link spent a permit from
`ORBITAL_ANON_DAILY_BUDGET` before the canonical-URL lookup, so eight no-op pastes took the
guest's whole day (`contribution_log` records the refusal: `rate limited` on the owner's own
URL, 2026-11-19). The contribute form's `<select>` defaulted to the first SFW vertical and
always sent it, so an `onlyfans.com` link was filed under Video Games; `register`'s vertical
list hid the adult vertical entirely. And every "Claim this" CTA linked to `/app/#/join`, the
*add* form: there was no claim UI at all, so 48,615 imported profiles had no in-app path to
ownership.

Chosen: an optional `password` on `POST /api/contribute/profile` claims **the profile that
request creates** and sets a session cookie; it is refused to claim anything that already
existed (an existing URL is a lookup; a password on one is ignored and never sets a cookie).
The repeat lookup runs before `spend()`. An empty `vertical` is read from the link's host
(`text::detect_vertical`; unknown → `nsfw`, the existing default). `EntityCardView` carries the
handle and the CTA becomes `/app/#/claim?handle=…`; the SPA gained a Claim mode (token from
`GET /api/claim-token`, `POST /api/claim`, then a login with the same password) and offers all
verticals on both Add and Create account, `minlength=8` matching `auth::hash_password`.

Rejected: a post-hoc "set a password" endpoint for any unclaimed shell (it would let anyone
claim an imported shell — the proof for those stays Bluesky); requiring a password on every
anonymous add (the posture is no account needed); a new `claims` or `contributions` table
(`contributors`/`contribution_log` already answer who did what); server-side vertical guess by
bio/link text (a host map is the whole signal a bare URL carries).

Gate: `cargo test --test contribution` 13 passed (five new: password claims and signs in;
short password writes nothing; a password cannot take over an existing profile; a repeat does
not spend the budget; an omitted vertical is detected); `cargo test` all suites green except
`api_error_contract::an_axum_body_rejection_speaks_the_envelope`, which fails identically at
HEAD (env-less 422→400 mapping in `polaris-core`, unrelated — reproduced with the work stashed).
Mutations: restoring the `spend()` before the lookup → the repeat test fails with 429
`retry_after_secs 86399`; never storing `password_hash` → the claim test fails; ignoring
`detect_vertical` → the omitted-vertical test fails. Live walk in the handoff.

**D64 — A yearly award is voted, not measured; ballots rank, and only the publish instant reveals
(2027-01-01).** A yearly "best creator per category" built on the ranking the site already computes
would be a second copy of the most-popular leaderboard — the one thing this directory is about the
people in it *not* being. So the award is a ballot, not a measurement.

Decision (owner, 2027-01-01): one award year per cycle; per category any visitor ranks 2–10 eligible
candidates; truncated Borda (position p of L scores L+1−p) yields the full ranking; equal points share
a rank. One ballot per voter per category per year — keyed to the account when signed in, to the
hashed visitor cookie otherwise (D28 open contribution). Candidates are a category's visible `person`
entities; the owner's later rule ("claimed subjects only") is one constant,
`awards::ELIGIBILITY`. The cycle is calendar data, `awards::window(year)`: vote 1–31 December of the
year, publish 1 January of the next. **2026 ran late**: the feature shipped after its December, so the
2026 award votes in January 2027 and publishes 1 February 2027. Standings are rendered only after the
publish instant; before that the page shows turnout only. `award.vote` is an `open` capability through
`polaris-authz` and spends a separate `award-vote` bucket (30/hour per client), so a reader voting in
ten categories is not stopped by the 8-a-day anonymous write budget.

Rejected: traffic-weighted scores (the leaderboard again, and D27 forbids disclosing an instance prior
at all — the award needs no prior). Plurality ("most votes wins"): it ranks nothing and rewards a
single organised fanbase. A full ranking of every entity: a category holds thousands, so truncation is
what a person can actually fill in. Live partial standings: they make a bandwagon out of a ballot box.
Signed-in-only voting: the site is open-contribution by decision (D28); an award that needs an account
asks for a registration to express a preference. A per-year admin open/close switch: the calendar
already says when a year is over. A JSON API and an `/app` tab: not asked for (YAGNI); the pages are
the surface.

Costs: clearing cookies buys another ballot (the bucket is the guard, not an account wall); a merge
leaves an entity id that no longer joins and the tally drops it; a published year's titles are the
catalogue's current titles, not a snapshot — the ranking is frozen because ballots are, the labels are
not. Gate: `cargo test --test awards` 16 passed, `--test contribution` 14; three mutations each
reddening their named test (Borda arithmetic, the `can_vote` guard, the publish-only-standings branch);
live probes in the M12 ledger row.

---

## D65 — A pasted profile link finds the person (2027-01-01)

**Problem.** A directory of creators is asked "is X on here?" in the one form a visitor already
holds: a link to the person's profile on whichever platform they were just on. The search box
understood a name, a site handle and a tag; a pasted profile URL searched for the literal text and
found nothing.

**Decision.** `src/social.rs` parses a URL on a known platform to `(platform, handle)`: a registry of
38 host suffixes and a per-platform path rule (X `/<handle>`, TikTok `/@handle`, YouTube
`/@handle` | `/channel/UC…` | `/c/x` | `/user/x`, Reddit `/u/<handle>`, Bluesky `/profile/<handle>`,
ManyVids `/Profile/<id>`, …), with one shared route-word list so `/home`, `/p/<id>`, `/status/<n>`,
`/r/<sub>`, `/watch` and a video link yield no identity at all. `entity_handles` (migration 0013,
PK `(platform, handle)`) maps an identity to an entity; `orbital handles` rebuilds it from every
member's links and every entity's `url:` canonical key (derived data, idempotent, 500-row inserts).
`GET /search?q=<profile link>` resolves through the same parser and 303s to `/@{member}` when the
handle is indexed; a link that is not a profile stays an ordinary search and is not recorded as a
search gap.

**Rejected.** Matching `links.url LIKE '%…%'`: no usable index over 276k rows, and every spelling of
a host (`www.`, `m.`, `x.com` vs `twitter.com`, case) would need its own pattern. A separate `/find`
page: a second surface doing what the search box can do. Storing the URL list per entity: that is
what `links` already is — the table is the *normalised* key, not a copy. Auto-creating an entity
from an unindexed link: a plausible wrong person is worse than "not found".

**Costs.** One canonical platform per host pair (`x.com` and `twitter.com` are one platform); story/
reel/playlist URLs are ordinary searches; a re-run never reassigns a handle that already has an owner.

## D66 — The award ballot is a dealt hand, not a search (2027-01-01)

**Problem.** D64's ballot put a search box in front of a category that holds 44,579 entities. A
reader had to already know whom to rank, and the list behind the box (titles in order) is a
shortlist decided by the catalogue, not by the voter. With so many entries the vote was not a vote.

**Decision.** Each voter is dealt a hand: `HAND_SIZE` (= `MAX_RANKED` = 10) eligible candidates from
the category, ordered by `md5(seed || ':' || e.id)` where `seed = hand_seed(year, category, voter,
deal)` and the voter is `u:<user id>` (signed in) or `v:<visitor hash>` (D28) — the same identity the
one-ballot rule uses. The page shows the ten and nothing else; the voter ranks 2–10 of them (Borda
tally unchanged); `?d=n` deals another ten up to `MAX_DEAL` (10). The POST carries the deal number
and the server recomputes that hand, refusing any slug outside it — the category is the pool of
possible hands, never the pool of votable candidates. `store::ballot_candidates` and its `q`
parameter are gone; the template has no search form.

**Rejected.** The search ballot (does not scale, and the list decides who can be voted for).
Nominations then a shortlist then a vote: two phases, a curation surface and an editor for a cycle
that closes in a month. Pairwise/ELO: needs orders of magnitude more ballots than a category will see
and produces a number nobody can read. An editor shortlist: the honest version of "popularity", and
it puts the operator's taste in the award.

**Costs.** With few ballots the tally is a sample — a candidate is ranked only if the hash put them
on someone's hand; the more ballots, the truer the ranking (the published page shows the ballot
count beside it). A voter who knows nobody on the hand skips rather than searches, which is the
intended behaviour.

## D67 — Wikidata fills the empty categories (2027-01-01)

**Problem.** Measured live: 44,579 of 44,581 entities in one category (`nsfw`), `gaming` 2, the
other eight 0. Every per-category surface — the awards first of all — was a single bucket.

**Decision.** `scripts/wikidata-creators.py` asks Wikidata (CC0) for humans with a creator occupation
(YouTuber, TikToker, online/Twitch streamer, Internet celebrity, vlogger, influencer, Instagrammer,
pornographic film actor) and at least one handle on X/Instagram/TikTok/YouTube/Twitch — 14,378 people
— and writes the SAME staging CSV the stash-box pipeline does, so `import.sql` loads it unchanged.
Vertical by occupation: pornographic → `nsfw`, streamer → `gaming`, YouTuber/vlogger → `youtube`,
everything else → the new `social` vertical (migration 0014, `Social Creators`, sort 95, `camera`),
which `populated_verticals` keeps out of the nav until it has members. `orbital catalogue` then
`orbital handles` after the import, so each new member has an entity (category from their vertical)
and their handles are searchable by URL the same day. The QID is kept in the bio: an edit on
Wikidata is traceable.

**Rejected.** Crawling creator listicles and directory sites: robots/ToS, unverifiable facts, and a
rate-limit scramble for data Wikidata already encodes. Names without handles: the handle is the
identity — a person with no profile link is a name the site cannot check. Filing feed-native
creators under YouTubers: a label that is wrong on every profile it touches.

## D68 — Follower counts, measured only where a platform publishes one (2027-01-01)

**Problem.** A reader wants "creators in this category above 2k followers" and the site has no
audience number anywhere: 62,317 members, 155,842 handles, zero measurements.

**Decision.** Three pieces. (1) `entities.followers/followers_platform/followers_at/
followers_tried_at` (migration 0015) for the filter, plus `follower_snapshots` for the history — a
trend needs no read-path change later. (2) `src/followers.rs` reads only sources that answer with
no account: **Bluesky** (public AppView `getProfile` → `followersCount`) and **YouTube** (the channel
About tab through InnerTube `browse` with browseId = channel id, params = about; response
`subscriberCountText.simpleText` → `parse_count`). A platform with no anonymous count (X, Instagram,
TikTok, OnlyFans, Twitch without a client id) is never guessed and never written as zero: no row =
not measurable. `orbital followers --platform bluesky|youtube --limit N` walks the queue (concurrency
6), records a snapshot + the latest count, and marks an unmeasurable attempt so it is not retried
for seven days; the entity's last real count is left alone. YouTube ids are read from `links.url`,
not `entity_handles`, because the index lowercases for matching and channel ids are case-sensitive.
(3) `store::search_filtered(pool, q, nsfw, min_followers, category)` — the one search query gains
two EXISTS clauses on the member's subject entity, so a floor and a category compose with the text
query; `search()` delegates with no filters. `/search` shows two selects (`cat`, `min`) and the
member card prints the count; `/api/v1/search` takes `min_followers` and `cat`.

**Rejected.** One number fetched from any link (would invent a value for X/Instagram). Scraping the
YouTube HTML (consent wall, then Google's "Visit source" block from both hosts; the InnerTube call
is what the site itself makes). A `0` for "unknown" (it would pass a `>= 0` filter as if measured).
A separate `followers` table joined into search (an index on `entities.followers` plus two EXISTS
clauses is one query the planner already handles). Following on the site itself (a different
feature — this is the creator's audience elsewhere, the only thing that is measurable).

**Costs.** Coverage is what the two sources reach: 1,069 Bluesky handles now measurable in minutes;
8,107 YouTube channels when the queue reaches them; the rest is honestly blank. A follower count is
not a quality signal (that stays banned from the awards, D64); it is a filter on the directory.

## D69 — The rank badge, the order, and the bare handle (2027-01-01)

**Problem.** With follower counts stored (D68) a reader still cannot see where a creator stands in
their category, cannot sort by audience, and still has to paste a full profile URL to find someone.

**Decision.** Four small pieces on top of D68. (1) `store::attach_follower_ranks` fills
`MemberStat.followers_pct` — the member's position in its category's measured list as a top-percent
(1..=100, ties share the better position), computed from ONE query per page over the category's
measured rows, and left empty when the cohort is under `RANK_COHORT` = 20 so "top 5%" is never said
about ten people. `MemberCard.rank_badge` renders "top 5% in youtube"; the profile page's stats get
the same badge. (2) `store::search_filtered` takes `SearchOpts { min_followers, category, order }`:
`order=followers` puts the biggest count first (ORDER BY chosen from a fixed pair of strings, never
from the request); the default stays A–Z, and `/search` has a `order` select. (3) A bare `@handle`
in the search box resolves through `store::handle_owner` — only when exactly one member owns that
handle on the index — to `/@member`; an ambiguous or unknown handle stays an ordinary search.
(4) `/search` prints the honesty line: "Follower counts are measured on Bluesky and YouTube only —
N creators have one." (followers_known).

**Rejected.** A stored percentile column (it silently goes stale as others' counts change; a read-time
query over a few thousand measured rows is cheap). A badge for any cohort size (a "top 10%" of ten is
a sentence about nothing). Sorting by followers as the default (a directory's default order is the
one that does not flatter anyone; the reader opts in). Treating an unknown handle as a miss with a
"nobody matches that" answer (it is a normal search — it may be a name).

**Costs.** The badge is recomputed per page (one category query); it says "top N%", never "rank N" —
with ties the exact position is not a single number. `@handle` resolution reaches entities only via
`entity_handles`, so a member with no indexed handle is found by text as before.

## D70 — The og pass is bounded (2027-01-01)

**Problem.** After the Wikidata import `orbital og` walks all 62,317 members and draws each missing
card with an `rsvg-convert` process. The deploy's step 6b ran it unbounded and spent more than
twenty minutes in it (51,000 cards in the first eleven) — and so does the metadata unit's
`ExecStartPost` on every service restart.

**Decision.** `og` takes `--limit N`: with a positive limit it draws at most N cards that do not
exist on disk yet and skips the rest untouched; `--limit 0` (default) keeps the old meaning (every
card, stale ones redrawn). The deploy passes `--limit 400` and the metadata unit's
`ExecStartPost` passes `--limit 500`; the daily timer thus fills the backlog over a few weeks, and
`/og/{file}` (routes/estate.rs) already renders any card that is still missing on demand.

**Rejected.** Dropping the pre-generation entirely (PNG is what social networks take, and an
on-demand call cannot rasterise synchronously). Generating only for the top-N by clicks (a card is
worth having for every profile that gets shared). Raising a thread pool over `rsvg-convert` (more
CPU on the host for files nobody requested yet).

## D71 — A creator's country, at country granularity (2027-01-01)

**Problem.** Nobody could ask "creators from Spain" or "from Europe". The schema had no location at
all — yet 38,177 of 62,317 members (61%) already say `Based in US.` in their bio: the stash-box
crawl's `country` field (ISO-2), written into the bio sentence by `scripts/creator-sources/build.py`.

**Decision.** Store the country, not the phrase:
- migration 0016: `users.country` / `entities.country` `text CHECK (~ '^[A-Z]{2}$')`, partial indexes;
- `src/geo.rs`: `parse_country` (the `Based in XX.` pattern, `BASED_IN_SQL` is the one definition
  the SQL backfill and the Rust parser share), static region lists (`eu`, `na`, `latam`, `asia`,
  `africa`, `oceania`), `country_label` for the select;
- `orbital countries` → `store::backfill_countries` fills `users.country` from the bio and
  `entities.country` from the subject member; idempotent (`WHERE country IS NULL` for users,
  `IS DISTINCT FROM` for entities) so a later Wikidata P27 fill is not overwritten;
- `SearchOpts.countries: Option<&[String]>` → `AND ($6::text[] IS NULL OR u.country = ANY($6))`;
  `/search?country=ES`, `/search?region=eu` (+ the same on `/api/v1/search`, member JSON gains
  `country`); the search page gains a Region select, a Country select (the 60 biggest, with
  counts), the visitor-country chip, and drops the unfiltered "In the catalogue" section when a
  filter is on (search_entities knows none of those filters);
- the option counts obey the page's own adult gate (`country_options(pool, include_nsfw)` applies
  `SFW_PRIMARY_ONLY` like the search does) and the chip is only offered for a country the page
  would list: a country whose creators are all adult-flagged is not offered "Spain (851)" to a
  reader who would then see 0 — it appears once they ask for adult profiles (measured on live: all
  851 ES creators are nsfw-primary, so the default search answers 0 and `adult=1` answers 60).

**"Near me" is "my country".** Cloudflare sits in front of the origin and sets `CF-IPCountry`, so
the page can offer `<a href="/search?country=ES">In my country (Spain)</a>` — a link the reader
presses, not a defaulted result, nothing stored, nothing finer than a country. `XX` (unknown) is
ignored.

**Rejected.** Coordinates or a city: no source publishes one, and publishing fine-grained location
for adult creators is a safety liability rather than a feature (what is public is the country).
IP-city-level lookups (same liability, and a staler signal than the bio). Guessing a country from
the language of the bio (a guess, not a fact). A Wikidata P27 fill in this pass (left as the next
coverage step; it needs its own query pass over the 13,589 imported QIDs).

**Never.** Country is a directory filter, never an ordering signal for awards (D64: best, not most
popular), and a bio that names no country stays NULL — the same rule as a follower count.

## D72 — The member stats are read per row, and the bio has a trigram index (2027-01-01)

**Problem.** On live every member-stats page had become slow: `/api/v1/search?q=zzzznotfound` (zero
matches) 3.9 s, `/feed.xml` 5–10 s, `/@markiplier` 10 s, `/` answered 000 at 20 s. Two causes,
measured with `EXPLAIN ANALYZE` on the host:
- `member_stats_from` joined five sub-selects that each aggregated the whole table (`source_hits`
  253,690 rows, `tags`, `user_verticals`, `tag_endorsements`) into hash tables before the LIMIT; a
  zero-match query paid for all of it;
- the bio was matched with `ILIKE '%term%'` and had no trigram index (display_name and handle had
  one), so every search scanned 62k bios: 361 ms of the query on its own.

**Decision.** `member_stats_from` is now five `LEFT JOIN LATERAL`s over the outer `u.id`, so the
aggregates read only the rows of the users the query returned (same column list, same semantics:
per-session distinct counts, the oldest hit per session for attention — `DISTINCT ON
(sh.session_hash)` with the user fixed by the lateral). Migration 0017 adds
`users_bio_trgm` (gin, `gin_trgm_ops`), the same shape as `users_display_trgm`.

**Measured.** Markiplier-shaped search with the lateral SQL + live indexes: 455 ms including the
statistics (was ~3.5 s); the ILIKE part alone was 361 ms before the bio index.

**Measured live after D72 + D73 (same host, load average ~19):** `/api/v1/search?q=zzzznotfound`
3.7 s → 0.19 s; `/api/v1/search?q=markiplier` 4.6 s → 0.26 s; `/feed.xml` 5–10 s → 0.07 s;
`/search?q=markiplier` 5.0 s → 1.0 s; `/v/gaming` 0.26 s. Still slow, and named rather than
hidden: `/` 8 s, `/@markiplier` 7 s (27 small queries in sequence — pages that fan out over several
surfaces), and `/search?...&order=followers` 6 s (the ORDER BY reads the follower subselect for
every candidate row before sorting — an entity join would fix it).

**Rejected.** Caching the stats in a materialised view (another thing to invalidate; the per-row
form is cheap enough). Dropping the stats from lists (the cards are built on them).

## D73 — The link match runs only for a URL-like query (2027-01-01)

**Problem.** After D72 the search was still 3.4 s for one returned row, and the same 3.4 s for a
query matching nothing. `EXPLAIN ANALYZE` on the live statement showed why: the `OR EXISTS (SELECT 1
FROM links l WHERE l.user_id = u.id AND (l.url ILIKE $1 OR regexp_replace(canonical_key(l.url), …)
= $x))` branch became a **hashed subplan** — a sequential scan of all 306,155 links with a
`regexp_replace` per row. 3,135 ms of the 3,400 ms.

**Decision.** `looks_like_url(q)` (a path `/` or a dotted host, no spaces) gates the clause: a
plain word search covers handle, display name, bio and tags only; a URL-like query still matches
links the old way. A word inside a URL is no longer a search match ("onlyfans" no longer lists every
member whose links point at onlyfans.com — that was never a useful filter).

**Rejected.** A trigram index on `links.url` (it would not be used while the OR carries the
`regexp_replace(...)` expression; and the expression is what matches `http` vs `https` spellings).
Rewriting the canonical comparison into an indexed column (a migration plus a backfill of 306k rows
for a branch reached only by pasted URLs, which D65 already resolves to `/@member` before the
query). Dropping the link branch entirely (a pasted non-profile URL still finds the member).

## D74 — Similar members: boilerplate is not evidence, and the list is one query (2027-01-01)

**Problem.** The sidebar on every profile ("People like <first name>", D48/D49) was degenerate and
slow. On `/@itstokyotime` (X @SINFORSILK, onlyfans/sinforsilk) all five rows said
"shares onlyfans, instagram, performer" — the tags 31,000–46,000 members carry. And it computed
that by loading **all 62,315 members with full statistics** (`store::all_members`) and, for the
vertical ring, `vertical_members` (50,988 members in nsfw) on every profile view — most of the 7 s
the page took.

**Decision.**
- boilerplate = a tag carried by **at least 1,000 members AND at least one in ten** of the visible
  directory (`neighbours::BOILERPLATE_DF`, `BOILERPLATE_SHARE`), dropped from both sides before any
  overlap is scored. On live: 7 tags (performer 46,250, instagram 33,892, onlyfans 31,104, amateur
  22,430, x 11,876, tiktok 10,807, youtube); loyalfans (2,053), throne (1,613), sextpanther (851)
  stay evidence. The absolute floor keeps a small pool from calling every tag boilerplate, the share
  keeps the floor from calling "loyalfans" everybody's tag — a floor-only rule left her with just one
  evidence tag (sextpanther) and five identical "shares sextpanther" rows; the two-condition rule
  restored "loyalfans, throne, sextpanther" on her record.
- `store::similar_members(pool, user_id, limit)` — one SQL query: df per tag over visible members,
  seed = the member's rare tags, weight `ln(population / df)`, tie by handle, `shared_tags` ordered
  by rarity. The three reasons (no tags / nothing shared / alone) are decided in the same call from
  the same numbers, and are the same sentences.
- `/api/v1/members/{handle}/similar` and the profile sidebar both read it; `neighbours::similar`
  (pure, tested) applies the same floor.
- Rings: `store::ring_candidates(pool, Option<vertical>)` returns id, handle, name, tags, verticals
  only; `ranking::ring` / `ranking::neighbours` became generic over `RingItem`, implemented for
  `MemberStat` and `RingCandidate` — one formula, no statistics loaded for the ring.

**Measured.** Profile page and similar list on live after deploy reported in the next reply;
test `--test similar` 3 passed (boilerplate ignored when 1,000 members carry it, the two reasons,
the page says "shares loyalfans, sextpanther" and never "shares onlyfans").

**Rejected.** Ranking by raw overlap counts (that is what produced the five identical reasons).
A share-of-pool threshold (any small directory turns all its tags into boilerplate). Deleting the
list (a brand new surface is not a regression; it needs evidence, which is what the floor gives).

## D75 — A handle known on another platform finds the same person (2027-01-01)

**Problem.** `https://x.com/SINFORSILK` returned 200 (a plain text search that found nothing):
`entity_handles` has `onlyfans|sinforsilk`, `loyalfans|sinforsilk`, `instagram|sinforsilk.now`,
but no `x|sinforsilk`. The member's own X links are three other names (itstokyotime,
seriouslysilk, succumtosilk).

**Decision.** After the exact (platform, handle) lookup misses, the search box retries the handle
across every platform and redirects when it resolves to exactly one member (the same rule as the
bare `@handle`, D69). Two people who use one name on two platforms stay a search: no guess.
`/api/v1/search` is unaffected — it never redirected.

**Rejected.** Crawling X to learn handle→person links (the data already says who the name belongs
to on two other platforms). Fuzzy handle matching (edit distance would redirect the wrong fan).

## D76 — A duplicate member is merged, not deleted (2027-01-01)

**Problem.** The crawl created the same person twice and both records exist: `itstokyotime`
(10 links, 3 tags) and `itstokyotime-2` (17 links, 9 tags), both "Silk Shadows", CA, sharing
`onlyfans.com/sinforsilk` and `onlyfans.com/realsilkshadows`. Consequences measured: D75's
cross-platform handle rule answers nothing for `sinforsilk` (two owners → a search, not a
redirect) and the canonical `/@itstokyotime` shows "Nothing in common with anyone yet" while the
rich tag set sits on the `-2` record. Scale on live: 11,850 numbered-handle users, 11,375 with the
base handle existing, 8,701 with the identical display name.

**Decision.**
- `orbital duplicates [--limit N] [--min-shared K]` — a read-only report: `handle ~ '-[0-9]+$'`,
  base handle taken by a visible member with the same display name (case-insensitive), and the
  number of identical link URLs the two records share. Nothing merges on a guess; the list is read.
- `orbital merge <from> <into> [--apply]` → `ops::merge_member`, one transaction, dry run by
  default. Non-destructive: the duplicate's links are added to the keeper when the URL is new
  (case-insensitive), tags are unioned, secondary verticals only (up to the schema's two — a
  trigger refuses the third), the duplicate's entity handles / entity tags / edges / follower
  snapshots / reviews / link.entity_id move to the keeper's entity, the keeper's own follower
  measurement wins (`COALESCE`), the duplicate entity is set `merged_into = keeper, hidden = true`,
  the duplicate user is `hidden = true`. Nothing is deleted.
- Refused, with the table named, when the duplicate has a row in any table that holds a person's
  own activity (sessions, api_tokens, ballots, award_ballots, reviews, review_votes, flags,
  source_hits, impressions, rank_snapshots, tag_endorsements, curation, contribution_*, profile_views,
  vertical_votes, entity_edits, vertical_proposals): moving a ballot or an endorsement is not a
  merge, it is a decision about a person. Same handle or an unknown handle is refused.
- Direction is explicit (`from` → `into`): the keeper is the handle people already use, so the
  rich record is merged INTO the canonical handle, never the reverse.

**Rejected.** Deleting the duplicate rows (audit trail and links must survive; D76 is the third
"non-destructive" decision after D48/D60). Merging on any shared URL automatically — 29,828 URLs
are shared by two or more members and most are agency/placeholder pages; a merge needs the name
and the numbered-handle evidence on top. Aliasing the duplicate handle with a new table (a redirect
would lose the "this record is a duplicate" fact that `merged_into` already stores).

## D77 — "Worked with": StashDB scene credits as a co-star graph (2027-01-01)

**Problem.** After D74 the sidebar on her page was honest but empty of information: 120 members
carry the same three rare tags (sextpanther, throne, loyalfans) at the same weight 11.4, so the
five rows were the alphabetically first five — "people on the same three platforms", not "people
like her". Tags cannot say who has worked with whom.

**Where the ids came from.** The crawl already wrote `https://stashdb.org/performers/<uuid>` as a
link on every imported member: 28,773 visible members carry one (and 17,823 a fansdb.cc performer
link). No fuzzy name matching needed — the join key is already in `links`.

**Decision.**
- `scripts/creator-sources/costars.py`: `scenes` fetches `queryScenes(performers:{value:[...40
  ids...],modifier:INCLUDES}, per_page:100, page:N)` and writes one scene per line (`id`, `studio
  {id,name}`, performer ids) to `~/.local/state/orbital-costars/scenes/<first id>.jsonl` — one file
  per batch of 40, so the crawl is resumable and an existing file is a finished batch. `edges`
  maps performer ids back to member handles and counts pairs; a pair's weight is the number of
  scenes both are credited in (`studios` column = distinct studios shared, carried in the CSV for
  later use, not stored yet). The crawl only reads; nothing in it writes to the database.
- `orbital costars --file costars.csv` → `ops::import_costars`: `entity_edges` with
  `relation = 'related'`, `score = scenes`, ordered by `LEAST/GREATEST(a,b)` so a pair is one row;
  idempotent upsert (`score` replaced on re-import, so a later fuller crawl overwrites a sample);
  handles that do not resolve to a visible member's subject entity are counted as skipped, never
  guessed; self pairs dropped.
- `store::costar_members(pool, user_id, limit)` reads the edges of the member's subject entity;
  the profile gets a "Worked with <first name>" card ("Same scene on StashDB, not paid placement",
  "12 scenes together" / "1 scene together"), heaviest first, and renders nothing when no credits
  are imported yet — the card never says "no" to a member it cannot know about.

**Probed before building.** `queryPerformers` takes one `names: String` per call (no multi-name
criterion), so a name index would be 58k requests — the link column makes that unnecessary.
`queryScenes` with `performers:{value:[...],modifier:INCLUDES}` answered 44 scenes for a batch of
40 ids in 0.29 s; 120 performers → 7,134 scenes in 19 s. A 717-batch crawl at 8 workers ran at
~1 batch/s (measured progress line in the log), i.e. ~13 minutes for the whole directory.

**Rejected.** Name-based matching against StashDB (two performers share a name; the link is exact).
Storing the pair count as a `mentions`/`same_as` edge (those relations mean identity/association,
not work). Adding co-star weight to the "People like" formula now — the list is a different claim
("they worked together") and deserves its own card and its own wording; folding it into a tag
score would make the number unexplainable.

**Measured (D77, live).** Crawl: 720 batches of 40 performer ids → 1,294,029 scenes in 730 s at 8
workers (resumable per batch). `costars.py edges`: 437,919 pairs; `orbital costars --file`:
437,682 edges written, 437,600 in `entity_edges` over 16,578 entities, 0 unknown handles, 35
self pairs (two handles resolving to one entity). `/@itstokyotime` now shows "Worked with Silk":
7, 4, 4, 4, 4 scenes together. Caveat recorded: compilation/re-release scenes inflate the top
counts (23neeo ↔ thomas-lee-xxx: 5,268 shared scenes) — the count is a scene-credit count, not
distinct shoots.

**Tie-break (same day).** 120 members tie at 11.4 on her three rare tags, so the sidebar used to
break the tie alphabetically (addictedtoavery, aintchukash …). `store::similar_members` now adds
`costars` — the `entity_edges` score between the two subject entities — and orders
`overlap DESC, costars DESC NULLS LAST, handle`; the sidebar sentence appends "· 12 scenes together"
when there is an edge. Test `a_co_star_breaks_a_tag_tie_and_the_sidebar_says_so` proves the
co-star sorts above an alphabetically earlier twin with the same tags.

**Perf (the tie-break's own lesson).** The first version read the co-star score through a correlated
subquery in the SELECT list; on her profile the candidate set is 3,634 members (any of sextpanther
851, throne 1,613, loyalfans 2,053), so it ran 3,634 times and took 14.2 s (`EXPLAIN ANALYZE`:
974k buffer hits on `entity_people`, 1.97M on `entity_edges`). Rewritten as one `costar` CTE read
from `a_entity` and `b_entity` of the seed, a `subj` CTE (`DISTINCT ON (user_id)`) and a
`LEFT JOIN`: 422 ms measured, profile page 1.4–1.8 s, `/api/v1/members/{handle}/similar` 0.31 s.
