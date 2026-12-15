# docs/PLAN-V4.md — plan card

Source: `docs/PLAN-V4.md`. Translated 2026-11-26 into the uniform card shape; no new work is invented. The source document remains authoritative.

## Exact file paths

Implements `docs/SPEC.md` §7 (D58). The repo's plan of record until a step is closed. Every step
Files: `docs/ROADMAP.md` (header + §4 open list), `docs/DECISIONS.md` (D58),
    head -8 docs/ROADMAP.md
    grep -n '^## D58' docs/DECISIONS.md
exist from `0009_entities.sql` and are empty. Filling them is adoption, not construction.
### 1. `src/models.rs` — two new public shapes
### 2. `src/store.rs` — instrument and backfill
### 3. `src/ops.rs` — dry run, apply, receipt
### 4. `src/main.rs` — the command
### 5. `tests/catalogue.rs` — the gate (new file)
`error[E0432]: unresolved import` for `tests/catalogue.rs`. After M1 the same command prints
cd ~/code-local/rust/orbital && ./scripts/deploy-thinkcentre.sh

## Copy-pasteable code / commands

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

/// One read for the doctor and the operator. Every count is cast: `count(*)` is int4.
pub async fn catalogue_composition(pool: &PgPool) -> Result<CatalogueComposition> {
    let row = sqlx::query_as::<_, CatalogueComposition>(
        "SELECT
           (SELECT count(*)::bigint FROM users
             WHERE claimed_at IS NULL AND password_hash IS NULL AND hidden = false) AS shells,
           (SELECT count(*)::bigint FROM users
             WHERE claimed_at IS NOT NULL OR password_hash IS NOT NULL) AS claimed,
           (SELECT count(*)::bigint FROM entities WHERE hidden = false) AS entities,
           (SELECT count(*)::bigint FROM entity_people WHERE role = 'subject') AS subjects,
           (SELECT count(*)::bigint FROM import_runs) AS receipts",
    )
    .fetch_one(pool)
    .await?;
    Ok(row)
}

/// Slugs are human-readable but uniqueness is not left to chance: an eight-hex suffix makes two
/// handles that normalise to the same slug different rows. A claim can give the entity a clean slug.
fn entity_slug(handle: &str) -> String {
    let raw: String = handle
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    let trimmed = raw.trim_matches('-');
    let base = if trimmed.len() < 2 {
        format!("m-{trimmed}")
    } else {
        trimmed.to_string()
    };
    let base: String = base.chars().take(51).collect();
    format!("{}-{}", base.trim_matches('-'), &Uuid::new_v4().simple().to_string()[..8])
}

/// Fill the substrate from shells that do not have a catalogue row yet. A shell is a user with no
/// password and no claim; an account is never backfilled as someone else's subject. Tags that do not
/// satisfy `entity_tags`' own CHECK are counted out here instead of aborting the whole run.
pub async fn backfill_catalogue(pool: &PgPool, limit: Option<i64>) -> Result<BackfillCounts> {
    sqlx::query(
        "INSERT INTO categories (slug, label, description, sort, nsfw)
         SELECT slug, label, description, sort, nsfw FROM verticals
         ON CONFLICT (slug) DO NOTHING",
    )
    .execute(pool)
    .await?;

    let rows: Vec<(Uuid, String, String, Option<String>, bool, String)> = sqlx::query_as(
        "SELECT u.id, u.handle, u.display_name, u.bio,
                (SELECT l.url FROM links l WHERE l.user_id = u.id AND l.hidden = false
                  ORDER BY l.position, l.created_at LIMIT 1) AS own_url,
                COALESCE((SELECT uv.vertical_slug FROM user_verticals uv
                  WHERE uv.user_id = u.id AND uv.role = 'primary' LIMIT 1), '') AS primary_vertical
         FROM users u
         WHERE u.hidden = false AND u.claimed_at IS NULL AND u.password_hash IS NULL
           AND NOT EXISTS (SELECT 1 FROM entity_people ep
                           WHERE ep.user_id = u.id AND ep.role = 'subject')
         ORDER BY u.created_at
         LIMIT $1",
    )
    .bind(limit.unwrap_or(i64::MAX))

/// Fill the catalogue and leave the receipt the four earlier imports never wrote.
pub async fn backfill_catalogue(pool: &PgPool, limit: Option<i64>, dry_run: bool) -> Result<()> {
    if dry_run {
        let c = crate::store::catalogue_composition(pool).await?;
        println!(
            "dry run: {} shell(s) without a catalogue row, {} entities, {} categories today",
            c.shells.saturating_sub(c.subjects),
            c.entities,
            sqlx::query_scalar::<_, i64>("SELECT count(*) FROM categories")
                .fetch_one(pool)
                .await?
        );
        return Ok(());
    }
    let c = crate::store::backfill_catalogue(pool, limit).await?;
    println!(
        "catalogue: seen {} inserted {} conflicts {} tags {}",
        c.seen, c.inserted, c.conflicts, c.tags
    );
    sqlx::query(
        "INSERT INTO import_runs (source, rows_seen, rows_inserted, rows_failed, note, finished_at)
         VALUES ('catalogue-backfill', $1, $2, $3, $4, now())",
    )
    .bind(c.seen)
    .bind(c.inserted)
    .bind(c.conflicts)
    .bind(format!("entity-first refactor M1; limit={limit:?}"))
    .execute(pool)
    .await?;
    Ok(())
}

## Verification command and expected output

search and feeds) so each surface has its own gate and the roster never silently disappears. M3 adds
13-step Nov 10 list with M1–M6 above, each carrying its own gate; keep `Parked` and `Done` intact as
Verify:
/// `subjects` counts shells that already have a catalogue row. The doctor gate is `shells <= subjects`.
### 5. `tests/catalogue.rs` — the gate (new file)
//! M1's gate: the substrate fills once, a second run inserts nothing, accounts are never claimed
#[sqlx::test]
#[sqlx::test]
`test result: ok. 2 passed; 0 failed`.
### Verify M1 (run on thinkcentre, never the workstation)
# Build/test host, test DB is docker lh-pg-test on 55433
  && cargo test --test catalogue'
# expects: running 2 tests ... test result: ok. 2 passed; 0 failed
  && cargo test --test catalogue -- --list | grep backfill'
# expects the two test names to be printed
# tracked background job; expects 7/7, doctor with a PASS catalogue line
### M1 gate result so far (2026-11-16, real output)
- `cargo test --test catalogue` → `test result: ok. 2 passed; 0 failed; 0 ignored; ...`. Run on the
  workstation against the host's test DB (port 55433 via `ssh -L`) because the host's debug build sat
- The first real run exposed four defects that a passing test written against unfixed code would have

## RED/GREEN evidence

**RED state before the code exists** (quoted from the missing symbols, not imagined output):
`test result: ok. 2 passed; 0 failed`.
# expects: running 2 tests ... test result: ok. 2 passed; 0 failed
- `cargo test --test catalogue` → `test result: ok. 2 passed; 0 failed; 0 ignored; ...`. Run on the
  verticals produce 10 categories. All four were fixed and the rerun was green.
- **M1 gate passed on the live host.** `orbital catalogue` was applied four times: `seen 48151
  Final targeted run: `test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`.
Verify: `cargo test --test entity_read` → green; `cargo test --test http home` → green; live
M2a gate passed on the live host: `cargo test --test entity_read` → `2 passed; 0 failed`; `cargo test --test http home` → `4 passed; 0 failed`. Live `/` returned 200 in 4.61 s against a 7.98 s baseline measured earlier in the same session (host load varied 20–30); the body contains `data-shelf="catalogue"` once and seven claim CTAs; `/v/nsfw` and `/@thekayluxx` returned 200. `doctor` still prints `PASS catalogue`. The first compile failed because `store.rs` returns `AppError` (`map_err(AppError::from)` added) and `urlencoding` is not a dependency (the fallback link uses the already-safe slug). The host release build was blocked by a concurrent project's lock, so the release binary was built locally from the host's freshly built `web/dist` and installed with `install -m 755`; healthz answered 200 after restart.
Verify: `cargo test --test vertical_bounds` → green; `cargo test --test http home` → green; live
M2b gate: **bounded decode shipped, latency gate deferred**. `vertical_bounds` 1 passed, `entity_read`
1 passed, `http home` 4 passed; live `/` 200 with the nsfw pill reading 48150 and `PASS catalogue`.
