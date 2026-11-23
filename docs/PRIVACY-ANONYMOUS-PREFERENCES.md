# Privacy — anonymous preference storage

Status: **policy and gate, 2026-11-23** (delegated best judgement). Engineering position, not legal advice. Written
because the 2026-11-07 estate review found that D14 stores a visitor's preference vector in Postgres keyed by a
truncated SHA-256 of the `orbital_v` cookie, with no retention period, deletion path, or statement on the site.

## What is stored

`preference_weights(owner_kind='visitor', owner_id, tag, weight, source)`. `owner_id` is a 32-hex-character SHA-256
of an existing browser cookie, not an account and not an email address. The vector is passive behavioural profiling
of someone who never signed up; calling it "anonymous" does not make it insignificant.

## Decision

1. **Retention is 30 days of inactivity.** A visitor row untouched for 30 days is deleted by a scheduled sweep; the
   period matches the old cookie TTL and is the maximum, not a target.
2. **Deletion is user-triggerable and immediate.** Clearing `orbital_v` or posting the documented forget action
   removes the visitor's rows in the same request path; a background sweep is a backstop, not the only exit.
3. **No cross-context joining.** Visitor rows are never joined to member accounts, analytics identities, or other
   estate sites, and are never exported or sold. Source hits already carry a viewer hash; that hash is not resolved
   to a person.
4. **Notice before collection.** The public pages display a short notice saying a returning-browser hash and tag
   weights are stored for 30 days, with a one-click forget link. Collection stays **gated off** until that notice
   and the forget route are live; a silent vector would be worse than no personalisation.
5. **Opt-out is default.** A visitor who does not want the lens can decline; weights stay empty and ranking is
   unpersonalised. The fifth-page-view rule in D14 does not override this.

## Acceptance for the follow-up code work

- A test proves a 31-day-old visitor row is removed and a 29-day-old one is retained.
- A forget request removes every row for that `owner_id` and the response states what was removed.
- A query audit shows no join from `preference_weights` to user or analytics tables.
- A page render includes the notice and the forget link before any weight is written.

## What this does not decide

It does not choose a legal basis or jurisdiction. Those need owner/legal review; this document only makes the
engineering commitments testable. Until the notice and forget route are live, no visitor weight should be written.
