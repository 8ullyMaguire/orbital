# Orbital source mix — what the directory is actually made of

**Declared 2026-11-23 under delegated best judgement.** The 2026-11-07 review called a directory of the operator's
own network circular: its ranking, governance and webring would measure one person's taste against itself. This file
measures the current mix and sets the gate before those features are expanded.

## Measured now (live, 2026-11-23)

Command:

```
curl -sS --max-time 8 https://orbital.polarisocial.xyz/api/v1/members | python3 -c "..."
```

Output: `returned 50 limit 50`, `domains {'orbital.polarisocial.xyz': 50}`, `local_profiles 50 external 0`.

That is the **first 50 members**, not the whole corpus — the endpoint's limit is 50. It shows member *profile URLs*,
not the sites those people come from, so it does not yet tell us how many are independent third parties. Reporting
"50 independent members" from this output would be a lie in the other direction.

## Decision

1. **The directory is a member list, not a discovery engine, while the mix is unmeasured.** No new claim about
   ranking quality, webring reach or governance representativeness until a source-mix count exists.
2. **Three source classes, not one.** `local-profile` (a URL on orbital itself), `estate-owned` (a URL on a sibling
   polarisocial hostname) and `independent` (an external domain with its own inbound link). A profile that merely
   mentions an OnlyFans tag is not an independent source.
3. **Freeze ranking expansion until at least 10 independent sources are present** with their own domains, and publish
   the three counts beside any ranked page. Ten is a reversible starting floor, chosen so a ranking cannot be a
   single person's taste loop; it is not a claim that the floor is met.
4. **Per-visitor personalisation stays gated separately** on a measured visitor population (review C4). A member
   count is not a visitor count.

## Acceptance for the follow-up work

A source-mix endpoint or field reports the three counts from stored member URLs with the same definition, and a test
proves a local profile, an estate hostname and an external domain land in different buckets. Until that exists, the
live count above is the honest disclosure and the expansion gate stays closed.

No product code, ranking change or deploy was made by this document.
