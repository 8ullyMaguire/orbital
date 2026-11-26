# Orbital — architecture

Measured 2026-11-26 from this repository and from `estate.toml` (`[[site]] name = "orbital"`). Where the two disagree, the declaration is quoted with its source rather than silently reconciled. Repo-specific docs stay authoritative; this is the uniform map.

## Runtime processes and ports

| fact | declared value | source |
|---|---|---|
| hostname | `orbital.polarisocial.xyz` | `estate.toml` |
| app port | `8041` | `estate.toml` |
| nginx port | `8034` | `estate.toml` |
| unit | `orbital.service` (scope `user`) | `estate.toml` |
| health | `/healthz` | `estate.toml` |
| vhost | `own`; probe `true`, assert_version `true` | `estate.toml` |

Site status in the manifest: `live`. Additional declarations: `identity = "local"`, `inbox = "off"`, `search = "local"`, `taste = "off"`, `recs = "local"`, `loops = "off"`, `media = "off"`, `comments = "off"`, `preservation = "local"`, `federation = []`, `feeds = true`, `export = "off"`.

## Data stores

Postgres: schema in `migrations/0001_init.sql` onward and sqlx in `Cargo.toml`; dev cluster on `127.0.0.1:5498`, deployed DB `orbital` on thinkcentre (`docs/PLAN.md` opening).

Counted from the tree: 11 SQL migration files; sources are listed in `docs/FEATURES.csv`.

## Module boundaries

Workspace/declared modules from `Cargo.toml`: `package:orbital`.

Top-level directories in this checkout: `.forgejo`, `.github`, `docs`, `eval`, `mcp`, `migrations`, `scripts`, `src`, `static`, `templates`, `tests`, `web`.

Routes declared in the estate manifest: `capabilities = "/api/v1/capabilities"`, `search = "/api/v1/search"`, `feeds = "/feed.xml"`, `auth = "/api/auth/login"`.

## Deploy chain

- No `[site.deploy]` block in the manifest for this site. See the repo's own deploy scripts/PROCESS docs for the chain.

## Verification and docs map

- `README.md: cargo test`
- `AGENTS.md: Verification: run cargo test --quiet (or the repo's own suite) and paste the real output; then the estate gates`
- `AGENTS.md: (bash ~/estate-gates/run-gates.sh, must end VERDICT: all gates clear).`
- `docs/SPEC.md: | S5 | the invariants are tested | cargo test --test catalogue | all tests pass, including the second-run idempotency test |`
- `docs/SPEC.md: | S6 | a new test actually runs | cargo test --test catalogue -- --list \| grep backfill | the test names appear in the list |`

- Feature ledger: `docs/FEATURE-LEDGER.md` (29 rows, statuses measured 2026-11-26).
- Plan cards: `docs/plans/README.md`.
- Refusals: `docs/DECISIONS.md`.
- Current state: `docs/STATUS.md`.
- Document inventory: 13 docs files at depth ≤ 3 from this pass's count; 4 plan documents and 0 ADR records.
