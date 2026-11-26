# docs/PLAN-V3.md — plan card

Source: `docs/PLAN-V3.md`. Translated 2026-11-26 into the uniform card shape; no new work is invented. The source document remains authoritative.

## Exact file paths

## Step 1 — schema (migration `0003_preferences.sql`)
## Step 2 — preference store (`src/store.rs`)
  (`Cargo.toml`), otherwise `blake3`.
## Step 3 — ranking (`src/ranking.rs`)
## Step 4 — viewer context (`src/lib.rs`, `src/auth.rs`)
## Step 5 — tuner + POST /prefs (`src/routes/prefs.rs`, `templates/tuner.html`, `src/render.rs`)
## Step 6 — webring (`src/routes/public.rs`)
## Step 7 — analytics (`src/routes/api.rs`, `src/routes/track.rs`, Svelte)
- New Svelte card in `web/src/views/Overview.svelte`: "How people found you" (bars) and
- `docs/DECISIONS.md` D14 (server-side anonymous vector, why not the cookie).
- `README.md` — a "Personalisation" section; `docs/SPEC.md` links to v3.

## Copy-pasteable code / commands

CREATE TABLE preference_weights (
  owner_kind text NOT NULL CHECK (owner_kind IN ('user','visitor')),
  owner_id   text NOT NULL,
  tag_slug   text NOT NULL,
  weight     real NOT NULL CHECK (weight >= 0 AND weight <= 1),
  source     text NOT NULL CHECK (source IN ('explicit','passive')),
  updated_at timestamptz NOT NULL DEFAULT now(),
  PRIMARY KEY (owner_kind, owner_id, tag_slug)
);
CREATE INDEX preference_weights_tag ON preference_weights (tag_slug);

CREATE TABLE visitor_profiles (
  visitor_hash  text PRIMARY KEY,
  pages_visited int NOT NULL DEFAULT 0,
  first_seen_at timestamptz NOT NULL DEFAULT now(),
  last_seen_at  timestamptz NOT NULL DEFAULT now()
);

ALTER TABLE source_hits ADD COLUMN surface text;
ALTER TABLE source_hits ADD COLUMN viewer_hash text;
CREATE INDEX source_hits_viewer ON source_hits (viewer_hash);

## Verification command and expected output

Every step names the file, the change, the verification command and the expected result. Steps are
Verify: `cargo run -- migrate` against the local DB → `schema version Some(3)`;
Verify: unit test on `visitor_hash` stability; integration test that a passive entry decays.
Verify: `cargo test ranking` → old ordering tests still pass unchanged (that is the regression
Verify: `cargo test --test http the_first_four_pages_are_not_personalised`.
Verify: `curl -s -X POST -d 'tag=chiptune&w=10' -b cookie ... /prefs` → 303; then the directory
Verify: `cargo test --test http the_ring_follows_what_the_visitor_asked_for` (two members, viewer
Verify: click a link with `?s=ring` and see `surface='ring'` in `select surface, count(*) ...`;
  `orbital-restore-test` still passes (schema 3).
Expected: 48+ tests green, smoke `0 failure(s)`.

## RED/GREEN evidence

ordered so the repo is green after each one.
Expected: 48+ tests green, smoke `0 failure(s)`.
