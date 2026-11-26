# docs/ROADMAP.md — plan card

Source: `docs/ROADMAP.md`. Translated 2026-11-26 into the uniform card shape; no new work is invented. The source document remains authoritative.

## Exact file paths

   it holds. Only `docs/` describes it (D27). This is why `capabilities.taste` is declared `off` publicly
(`estate.toml` → `tools/estate.py render` → `/var/www/estate/capabilities/<site>.json` → nginx snippet),
not by a second implementation in Rust, and `scripts/check-capabilities.sh` is the deploy gate: 200
ranking arithmetic in `src/ranking.rs` duplicates `polaris-candidates`. The capabilities document
### The refactor ledger — 2026-11-16, plan of record (D58, `docs/PLAN-V4.md`)
The full spec is `docs/SPEC.md` §7; the plan with complete code and commands is `docs/PLAN-V4.md`.
| M0 | **[DOC] Make the ledger honest**: live counts in §1 and the header, D58 recorded, handoff rewritten | `head -8 docs/ROADMAP.md` prints 48,153 / 0 / 0 and the 2026-11-16 date |
6. **[CFG] One config file** (`orbital.toml`) plus env overlay: sources and weights, per-surface gravity,
    and `git grep -n "fn canonical_key" src/` finding nothing, because the one implementation is the migration.
- **2026-11-10** `93096d5`…`264e11d` — **step 1, the neighbourhood**: `src/neighbours.rs` answers "people like
- **2026-11-10** `ad08c8b`…`b1635bc` — **step 1, the overlap adapter**: `src/overlap.rs` now holds the only
  **Gate**: `git grep -n "fn cosine\|fn tag_relevance" src/` → `src/overlap.rs:155`, `src/overlap.rs:164`, and

## Copy-pasteable code / commands

No fenced command block was recorded in the source document.

## Verification command and expected output

`orbital doctor` green including `PASS catalogue` (48,151 shells / 48,151 subjects), nine timers, home 3.1–3.8 s and `/v/nsfw`
This file is the honest list **and the ledger**: every open step carries its gate on the same line, and
a step moves to §4 "Done" only once that gate has run against the live host. The count of open steps is
starts at zero friction and adds a gate only when abuse proves it needs one.
first, engagement loops. Every step below has to pass those, and that file wins when a product decision
| Links | **19**, across **18 distinct domains**, 0 failing — the five `example.com` rows a smoke test wrote are deleted (D53) |
| Tests | **222** (78 unit, 69 HTTP, 7 API contract, 4 UI contract, 8 store, 5 taste, 4 eval, 4 concentration, 4 dial, 4 silence, 4 attention, 2 fame), schema **v9**, deploy gate green |
on, contribution with no account, and health as a quality gate.
not by a second implementation in Rust, and `scripts/check-capabilities.sh` is the deploy gate: 200
**The operations.** `orbital doctor` (exit code = failures), `import`, `snapshot`, `retag`,
`fetch-titles`, `og`, `prune`, `check-links`. Seven user timers (checklinks, backup, restore-test, prune,
snapshot, metadata, uptime). Nightly dumps to `.part` then rename, 14 kept, monthly restore test into a
no `Set-Cookie` on API responses. CI on both forges. A smoke test that hides its own fixture, and a
status-page test that no longer assumes a clean tree.
declares `taste = off` while a prior exists — deliberate (D27/D32), and the reason the silence gate is a
test rather than a convention.
Each step ships alone, is verified against the live host, and carries its gate on the same line. Tags:
**The loop takes the first row that is neither Done nor In flight.** A row closes only when its gate
| # | step | gate on the same line |
| M1 | **[BE] Fill the substrate**: categories from verticals, one `person` entity per shell keyed on its own first surface, tags through the entity CHECK, subject links, receipt, doctor line, `orbital catalogue [--dry-run]` | `cargo test --test catalogue` green; live `orbital catalogue` twice → second `seen 0 inserted 0`; two `catalogue-backfill` receipts; `doctor \| grep catalogue` PASS |

## RED/GREEN evidence

`orbital doctor` green including `PASS catalogue` (48,151 shells / 48,151 subjects), nine timers, home 3.1–3.8 s and `/v/nsfw`
| Tests | **222** (78 unit, 69 HTTP, 7 API contract, 4 UI contract, 8 store, 5 taste, 4 eval, 4 concentration, 4 dial, 4 silence, 4 attention, 2 fame), schema **v9**, deploy gate green |
| M1 | **[BE] Fill the substrate**: categories from verticals, one `person` entity per shell keyed on its own first surface, tags through the entity CHECK, subject links, receipt, doctor line, `orbital catalogue [--dry-run]` | `cargo test --test catalogue` green; live `orbital catalogue` twice → second `seen 0 inserted 0`; two `catalogue-backfill` receipts; `doctor \| grep catalogue` PASS |
| M7 | **[FE] Public-surface quality and the estate error envelope — Done**: phone menu, 44 px header controls, one page grid, valid catalogue cards, heading order, avatar contrast, manifest/PWA metadata; `polaris-core` owns the `/api/*` error envelope including Axum's own rejections and unmatched API paths | `api_error_contract` 7 passed, `ui_contract` 4 passed, `http` 69 passed; live 390 px header opens the menu and header/crumb targets are ≥44 px; axe WCAG 2.1 AA reports 0 violations (home 25 passes, search 23, vertical 20; `color-contrast` incomplete on gradient surfaces only); `/api/v1/nope` returns `not_found` and a malformed body `invalid_request`/`unprocessable` from the shared set |
| M8 | **[BE] Contribution governance — Done (`cargo test`: 85 lib / 69 http / 8 contribution; live 8x200 then 429 with Retry-After, TL2 modlog attributed)**: open-by-default per-action gates through `polaris-authz`, anonymous budgets through `polaris-ratelimit`, filterable append-only `contribution_log` through `polaris-ledger`, TL2+ review/moderation and owner override, link-based profile intake + signed-out Add-a-profile form | `cargo test --test contribution` 8 passed; gate, burst and daily limiter mutations each red with the call kept; live 201/201/429 + retry-after and a TL2 `/api/modlog` reply |
| M9 | **[BE] Link-key search with an adult opt-in — Done** (`cargo test`: 85 lib / 72 http): one search query matches links by substring and canonical key; adult results behind `?adult=1` on HTML and both JSON search paths, with an `adult` pill | `cargo test --test http link_search` 1 passed, HTML chip/label and SFW-link tests pass; three mutations red; live probe finds `daphomet2` only with `adult=1` |
| M10 | **[BE] Wanted-links queue — Done** (`cargo test`: 85 lib / 77 http): zero-result URL searches aggregate by canonical key, no visitor identity; `telemetry.view` opens to TL0 and ramps to TL2 at 50 applied contributors in 30 days; API, `/app` tab and doctor line | `cargo test --test http` 77 passed; five new tests; three mutations red; live doctor line and prefilled intake verified |
  **Gate**: `cargo test` green (**209**); a duplicate key refused as `entities_canonical_key_key`, including four
  [("c0", 0.707…), …]`). **Two gates were strengthened after they passed when they should not have**: determinism
  and the `weights`/`hub_tags` reads it alone needed; the suite was green both ways, which is why a deletion claim
  same_bytes` failed once in three runs on `in dev weight` (`value="1"` then `value="0"`). The passive signal is
  differing line); no template carries the word (`templates still carry a hand: ...` was the RED output, and
