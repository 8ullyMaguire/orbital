# Guest and new-user contribution — make it the shortest path

Status: shipped 2026-12-26 (`f9ffde3`, deployed as `93ab453`). Spec: `docs/SPEC.md` §9; decision: `docs/DECISIONS.md` D63.

## Problem

The site says contribution is open and needs no account, but a walk through the live flow shows
four places where the shortest path stops working:

1. **The guest's profile is a dead end.** `POST /api/contribute/profile` creates a user row with
   `password_hash NULL, claimed_at NULL` and a generated handle. `POST /api/auth/register` with
   that handle is a 409 ("the handle is taken"); login has no password; the only way in is
   `POST /api/claim`, which needs a Bluesky account and is not in the SPA. The success screen says
   "Sign in to manage it", which cannot work.
2. **A repeat of the same link burns the guest's daily budget.** `spend()` runs before the
   canonical-URL lookup, so pasting the same link 8 times (each a no-op lookup that writes nothing
   and logs nothing) exhausts `ORBITAL_ANON_DAILY_BUDGET` and the guest gets `429` for a day. The
   live log shows exactly one anon refusal: `rate limited` on `allmylinks.com/daphomet`.
3. **The vertical defaults to Video Games.** The contribute form's `<select>` starts on the first
   SFW vertical and always sends it; the server's own default is `nsfw`. A creator whose link is
   `onlyfans.com/...` lands in `gaming` unless they notice the dropdown. Register's vertical list
   hides the adult vertical entirely.
4. **"Claim this" does not open a claim form.** Every catalogue card's claim CTA links to
   `/app/#/join`, the Add-a-profile form. There is no claim UI in the SPA at all, so the 48,615
   imported profiles have no in-app path to ownership.

## Goals

- One form, one required field (the link). Optional name. Optional password that claims the
  profile it just created and signs the guest in, so the success screen is the dashboard.
- Vertical chosen from the link when the visitor does not pick one; all verticals (adult
  included) selectable on both Add and Create account.
- Repeating an unchanged link is a lookup and spends no budget.
- `Claim this` opens a claim form prefilled with the handle, showing the Bluesky code, and
  signing the claimant in after `POST /api/claim` succeeds.

## Non-goals

- No new tables, no migration. No new shared component (`polaris-authz`, `polaris-ratelimit`,
  `polaris-ledger` stay the owners).
- No proof-free claim of an existing shell: the generated handle of an *already existing*
  profile is still not claimable without Bluesky proof. Only the profile created in the same
  request, with a password, becomes the contributor's.
- No bulk import.

## Steps

### 1. `src/text.rs` — `detect_vertical(url) -> Option<&'static str>`

Granularity is the host: known adult creator/cam/video hosts → `"nsfw"`; `github.com`,
`gitlab.com`, `codeberg.org` → `"dev"`; `youtube.com`, `youtu.be` → `"youtube"`; `twitch.tv` →
`"gaming"`; `soundcloud.com`, `bandcamp.com`, `spotify.com` → `"music"`; `substack.com`,
`medium.com` → `"writers"`. Unknown → `None` (caller falls back to `"nsfw"`, the existing
`default_vertical()`).

Verify: `cargo test --lib detect_vertical` → the four named tests pass.

### 2. `src/routes/contribution.rs` — one form, optional password, lookup before budget

- `ProfileIntake` gains `#[serde(default)] pub password: Option<String>`.
- Order becomes: gate (+ refusal log) → `validate_link_url` → `shell_for_url`:
  - unchanged existing name → return `200 {already_existing: true}` **before `spend()`**;
  - rename attempt → `spend()`, then the existing 403/log path.
- New profile: empty `vertical` → `detect_vertical(&url).unwrap_or("nsfw")`; validate the slug
  exists; non-empty password → `auth::hash_password` (min 8, existing rule) before `spend()`;
  `spend()`; insert with `password_hash` and `claimed_at = now()` when a password was given; the
  contribution row is attributed to the new user in that case; after commit, create a session,
  adopt visitor prefs, set the session cookie, and return `"signed_in": true` in the body.
- Extractor additions: `VisitorId`; imports `crate::auth::{self, ...}` and `header`.

Verify: `cargo test --test contribution` → 12 tests, all pass, including the four new ones below.

### 3. `src/render.rs` + `src/routes/public.rs` + `templates/{home,search}.html`

- `EntityCardView` carries `handle: String`; both builders fill it.
- Claim CTA → `/app/#/claim?handle={{ e.handle }}`.
- `tests/ui_contract.rs` assertion updated to the new href.

### 4. `web/src/views/Auth.svelte` — the form

- Modes: `login | register | contribute | claim`, hash-routed (`#/join`, `#/claim?handle=…`).
- `claim` mode fetches `GET /api/claim-token?handle=…`, shows `orbital-verify:<token>`, posts
  `POST /api/claim {handle, bsky_handle, password}`, then logs in with the same password and
  calls `onauthed()`.
- `contribute`: link (required), name, vertical `<select>` whose first option is
  `value=""` "Auto — detect from the link", optional password (`8+ characters, lets you manage
  it yourself`), bio. A response with `signed_in` calls `onauthed()`; otherwise the success
  screen links the profile and explains the claim tab (Bluesky).
- `register`: all verticals offered (adult labelled), `minlength="8"` matching the server.
- Hint text no longer claims adult listings live on a separate host (D9 retired that host).

### 5. Templates copy

`templates/home.html` CTA band, `templates/about.html` CTA, `src/i18n.rs` `foot.create`
("Add a profile" / "Añade un perfil") match the header's existing "Add profile".

### 6. Verify and deploy

```
sudo docker start lh-pg-test
export DATABASE_URL='postgres://darkhold:darkhold@127.0.0.1:55433/postgres'
cargo test --test contribution          # expect 12 passed
cargo test --lib                        # detect_vertical tests
cargo test --test ui_contract           # catalogue_cards_do_not_nest_anchors
cd web && node node_modules/vite/bin/vite.js build
./scripts/deploy-thinkcentre.sh          # from this checkout, tracked background job
```

Live walk (browser): add `https://onlyfans.com/<probe>` with no vertical → lands in Adult
Creators; repeat it 4× → still 200, no refusal logged; add with password → lands on the
dashboard; `/app/#/claim?handle=<imported shell>` shows the code; every card's "Claim this"
opens that form with the handle filled.
