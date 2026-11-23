# Orbital — the visitor-population gate for personalisation

**Declared 2026-11-23 under delegated best judgement.** The 2026-11-07 review found per-visitor vectors, a tuner and a
cosine/novelty ring built before the directory had visitors for ranking to matter. This file sets the measurement
that would let that machinery be enabled, and records the current number honestly.

## Measured now (live, 2026-11-23)

- `GET /api/v1/stats` → `{"clicks":1133,"links":{"failing":22,"total":274957,"unchecked":271057},"members":48238,"verticals":10,"visitors":1017}`
- First page of `GET /api/v1/members` (`limit=50`): `visitors_sum 3`, `visitors7d_sum 3`, `nonzero_members 3`.

Those numbers are not the same claim. `visitors: 1017` is a site-level counter; the member rows show only three
member-visitor interactions in the first 50. Neither is a count of **distinct visitors with enough preference events
for a personalised ranking to mean anything**. Reporting 1,017 as the population that justifies per-visitor vectors
would be a category error.

## The gate

Per-visitor preference storage, the tuner form and the personalised ring stay **off by default** until a published
counter shows at least **100 distinct visitors with ≥3 preference-bearing interactions in the trailing 30 days**.

- A view without an interaction is not preference-bearing; passive `+0.15 per view` accumulation does not count
  toward the 100.
- An interaction is a click, a saved preference or an explicit tuner choice attached to a visitor id — never an
  inferred preference from an IP or a user agent.
- The counter must be computed over a rolling 30-day window and published beside `/api/v1/stats`, with the definition
  in the same response or in this document.
- Until the counter exists, the gate is **UNMEASURED, therefore closed**. A site-level `visitors` number does not open
  it.

## Why this order

The honest default order (D4) already works and needs no per-visitor state. A personalisation system that ships before
the population gate is a privacy cost (anonymous vectors in Postgres, see `PRIVACY-ANONYMOUS-PREFERENCES.md`) paid
for a benefit nobody has measured. Keeping it off is not a refusal of the feature; it is refusing to guess which
visitors it would serve.

## Acceptance for the follow-up work

A counter named `engaged_visitors_30d` appears in `/api/v1/stats`, a test proves that a visitor with two interactions
is excluded and one with three is included, and the value is ≥100 before any personalisation flag is enabled. This
document records the decision; it is not a claim that the counter exists or that the threshold is met.
