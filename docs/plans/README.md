# orbital — execution-ready plan cards

Generated 2026-11-26 from plan documents that exist in this checkout. These cards translate existing files; they create no new work. The source document remains authoritative for detail. Cards carry exact file paths, verbatim commands from the source, and RED/GREEN evidence only where the source actually records it.

## Index

-
 
`
d
o
c
s
/
P
L
A
N
-
U
I
.
m
d
`


-
 
`
d
o
c
s
/
P
L
A
N
-
V
3
.
m
d
`


-
 
`
d
o
c
s
/
P
L
A
N
-
V
4
.
m
d
`


-
 
`
d
o
c
s
/
P
L
A
N
.
m
d
`



## Cards


### Card 1 — PLAN-UI — public surface quality and the estate error contract (2026-11-16)

Source: `docs/PLAN-UI.md` (unmodified).

Files named in the source: `docs/SPEC.md`, `src/error.rs`, `tests/api_error_contract.rs`, `templates/base.html`, `static/site.css`, `static/manifest.webmanifest`, `src/html.rs`, `templates/home.html`.

No command block in the source. Verification: `cargo test --workspace` (the repository's own gate; the plan records no command).

Evidence recorded in the source:

- AppError::Validation(_) => ErrorCode::InvalidRequest,
- AppError::NotFound | AppError::Db(sqlx::Error::RowNotFound) => ErrorCode::NotFound,
- AppError::Unauthorized => ErrorCode::Unauthenticated,
- AppError::Forbidden => ErrorCode::Forbidden,


### Card 2 — PLAN v3 — implementing tag-weighted discovery

Source: `docs/PLAN-V3.md` (unmodified).

Files named in the source: `src/store.rs`, `src/ranking.rs`, `rank_top/rank_trending/rank_new`, `src/lib.rs`, `src/auth.rs`, `/api/`, `/app/`, `/static/`.

No command block in the source. Verification: `cargo test --workspace` (the repository's own gate; the plan records no command).

Evidence recorded in the source:

- Every step names the file, the change, the verification command and the expected result. Steps are
- Expected: 48+ tests green, smoke `0 failure(s)`.


### Card 3 — PLAN v4 — the entity-first refactor

Source: `docs/PLAN-V4.md` (unmodified).

Files named in the source: `docs/SPEC.md`, `/v/nsfw`, `docs/ROADMAP.md`, `docs/DECISIONS.md`, `src/models.rs`, `src/store.rs`, `src/ops.rs`, `src/main.rs`.

Command block, verbatim from the source (first command block, at most 30 lines):

```text
# Build/test host, test DB is docker lh-pg-test on 55433
ssh thinkcentre 'cd /personal/documents/code/rust/orbital \
  && export CARGO_TARGET_DIR=$HOME/.cargo-target/orbital \
  && export DATABASE_URL=postgres://darkhold:darkhold@127.0.0.1:55433/postgres \
  && cargo test --test catalogue'
# expects: running 2 tests ... test result: ok. 2 passed; 0 failed

ssh thinkcentre 'cd /personal/documents/code/rust/orbital \
  && export CARGO_TARGET_DIR=$HOME/.cargo-target/orbital \
  && cargo test --test catalogue -- --list | grep backfill'
# expects the two test names to be printed

cd ~/code-local/rust/orbital && ./scripts/deploy-thinkcentre.sh
# tracked background job; expects 7/7, doctor with a PASS catalogue line

ssh thinkcentre 'set -a; . ~/.config/systemd/user/orbital-db.env; set +a; \
  orbital catalogue --dry-run; orbital catalogue; orbital catalogue'
# expects: dry run N shell(s); then seen N inserted N; then seen 0 inserted 0

ssh thinkcentre 'set -a; . ~/.config/systemd/user/orbital-db.env; set +a; \
  psql "$DATABASE_URL" -tAc "select source,rows_seen,rows_inserted from import_runs order by id desc limit 2"'
# expects two catalogue-backfill rows, the newest 0|0

for u in https://orbital.polarisocial.xyz/ https://orbital.polarisocial.xyz/v/nsfw https://orbital.polarisocial.xyz/@thekayluxx; do
  curl -s -o /dev/null -w "%{http_code} $u\n" "$u"
done
# expects 200 three times
```

Evidence recorded in the source:

- Ok(c) => say(
- Err(e) => say(false, "catalogue", format!("{e}")),
- Cmd::Catalogue { dry_run, limit } => {
- **RED state before the code exists** (quoted from the missing symbols, not imagined output):


### Card 4 — Orbital — PLAN

Source: `docs/PLAN.md` (unmodified).

Files named in the source: `src/main.rs`, `src/config.rs`, `src/db.rs`, `src/error.rs`, `migrations/0001_init.sql`, `/l/{id}`, `/u/{handle}`, `/app/`.

Command block, verbatim from the source (first command block, at most 30 lines):

```text
cargo build 2>&1 | tail -3          # Finished `dev` profile
DATABASE_URL=postgres://alvaro@127.0.0.1:5498/orbital cargo run -- migrate
psql -h 127.0.0.1 -p 5498 -U alvaro orbital -tAc 'select count(*) from verticals'  # >= 10
```

RED/GREEN evidence: none recorded in this source; none is claimed.

