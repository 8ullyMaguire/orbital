# Orbital — one rendering surface: server pages

Decision 2026-11-23 under delegated best judgement. Review C7 found two rendering surfaces describing the same
objects: Askama server pages (`D3`) and a Svelte app. This file chooses one and records what is still in the tree.

## Measured now

```
templates=12 web_sources=14 web_dist=3
grep web/dist src/routes/assets.rs  -> /assets/{*path}
curl https://orbital.polarisocial.xyz/assets/index.html -> 404
```

`README.md:22` says public pages are server-rendered with Askama and no client rendering. The three built Svelte files
are served only as static assets under `/assets/`; `web/dist/index.html` is not a mounted page and returned 404 on the
live host. The Svelte tree is a second **build artifact**, not a second public surface today.

## Decision

1. **Askama server pages are the one rendering surface.** New public pages, profile pages and admin pages are
   templates; no new `.svelte` view is added to the product surface.
2. **The Svelte app is frozen.** `web/src/*.svelte` stays in the tree as source material but is not extended, routed
   or used as a navigation target. It is not a second product to maintain in parallel.
3. **Static assets under `/assets/` remain** — CSS, favicon, manifest and OG image are referenced by the server
   templates. Removing `src/routes/assets.rs` would break the chosen surface.
4. **Deleting the Svelte tree and its build step is a separate change** (gated B17): `scripts/deploy-thinkcentre.sh`
   still runs `npm ci` and `vite build` at lines 37-38. Exact unblock: an owner confirms no consumer needs the built
   JS bundle, then removes the build commands and the unused `web/` tree together in one commit. Do not delete half.

## Why

Two surfaces for the same objects double the template/component work and double the places where a privacy or
consent rule can be implemented in one place but not the other. The live site already serves server pages; keeping the
one that works is cheaper than proving the unused one can replace it.

## Not claimed

No route, deploy script or built file was changed by this document. No live browser walk was completed: a probe of
`/` timed out during this measurement, so the decision rests on the repository's stated rendering model and the
 / absence of a mounted Svelte entry page, not on a visual audit.
