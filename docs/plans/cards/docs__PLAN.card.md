# docs/PLAN.md — plan card

Source: `docs/PLAN.md`. Translated 2026-11-26 into the uniform card shape; no new work is invented. The source document remains authoritative.

## Exact file paths

Cargo.toml
migrations/0001_init.sql
src/main.rs            clap: serve | migrate | seed | bot | rehash
src/config.rs          env: DATABASE_URL, BIND_ADDR, PUBLIC_BASE, NSFW_BASE, ...
src/error.rs           AppError -> IntoResponse
src/db.rs              pool + migrations
src/auth.rs            argon2, sessions, CurrentUser extractor, cookie
src/models.rs          row structs + DTOs
src/render.rs          askama templates (public pages), escaped html helpers
src/templates/*.html   base, home, vertical, profile, search, embed, gate, 404
src/ranking.rs         top/trending/similar/ring (pure fns + SQL)
src/routes/mod.rs      router

## Copy-pasteable code / commands

Cargo.toml
migrations/0001_init.sql
src/main.rs            clap: serve | migrate | seed | bot | rehash
src/config.rs          env: DATABASE_URL, BIND_ADDR, PUBLIC_BASE, NSFW_BASE, ...
src/error.rs           AppError -> IntoResponse
src/db.rs              pool + migrations
src/auth.rs            argon2, sessions, CurrentUser extractor, cookie
src/models.rs          row structs + DTOs
src/render.rs          askama templates (public pages), escaped html helpers
src/templates/*.html   base, home, vertical, profile, search, embed, gate, 404
src/ranking.rs         top/trending/similar/ring (pure fns + SQL)
src/routes/mod.rs      router
src/routes/public.rs   /, /v/*, /@*, /search, feeds, sitemap, robots, gate
src/routes/api.rs      /api/* (auth, me, links, analytics, flags, admin)
src/routes/track.rs    /l/:id
src/routes/assets.rs   embedded SPA + static
src/bot.rs             bluesky spotlight + roundup
src/seed.rs            starter verticals + accounts
web/                   Svelte 5 dashboard (vite), built to web/dist
deploy.sh              sync, build, install unit, nginx, verify

cargo build 2>&1 | tail -3          # Finished `dev` profile
DATABASE_URL=postgres://alvaro@127.0.0.1:5498/orbital cargo run -- migrate
psql -h 127.0.0.1 -p 5498 -U alvaro orbital -tAc 'select count(*) from verticals'  # >= 10

curl -si -X POST localhost:8090/api/auth/register -H 'content-type: application/json' \
  -d '{"handle":"tester","password":"x","display_name":"T","vertical":"dev"}'   # 201 + Set-Cookie
curl -s localhost:8090/api/me -b "$JAR"                                        # the profile JSON

## Verification command and expected output

src/templates/*.html   base, home, vertical, profile, search, embed, gate, 404
src/routes/public.rs   /, /v/*, /@*, /search, feeds, sitemap, robots, gate
deploy.sh              sync, build, install unit, nginx, verify
Verify:
Verify:
Verify:
Verify:
Verify:
## Phase 5 — NSFW host + age gate
Host header selects the surface. `nsfw.*` → gate (POST sets cookie, 30 days) →
Verify:
curl -s -H 'Host: orbitalnsfw.polarisocial.xyz' localhost:8090/@steeltitan | grep -c '18'  # gate
Verify:
Verify:
1. `cargo test` green on this host (unit + integration against 5498).
   behind the gate and carries `noindex`.

## RED/GREEN evidence

1. `cargo test` green on this host (unit + integration against 5498).
