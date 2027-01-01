-- The yearly creator awards (D64): ranked ballots counted by Borda, never by traffic.
--
-- One row per voter per category per award year. `ranking` is an ordered list of entity ids, most
-- preferred first; length is constrained here because a one-item list is not a ranking and nobody
-- ranks forty-eight thousand candidates. The unique index is the one-vote rule: the insert is
-- `ON CONFLICT DO NOTHING`, so a second ballot is a refusal (409), never an overwrite.
-- No click, visit or impression column exists in this table or is read by its tally.
-- The voting window (when a year accepts ballots, when its ranking is published) is data in
-- `awards::window`, not a column: the schedule is the same for every category of a year.

CREATE TABLE award_ballots (
    id            bigserial PRIMARY KEY,
    year          int NOT NULL CHECK (year BETWEEN 2000 AND 2999),
    category_slug text NOT NULL REFERENCES categories (slug) ON DELETE CASCADE,
    user_id       uuid REFERENCES users (id) ON DELETE SET NULL,
    visitor_hash  text,
    ranking       uuid[] NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT award_ballots_have_a_voter CHECK (user_id IS NOT NULL OR visitor_hash IS NOT NULL),
    CONSTRAINT award_ballots_ranking_shape CHECK (cardinality(ranking) BETWEEN 2 AND 10)
);

CREATE UNIQUE INDEX award_ballots_once_per_voter
    ON award_ballots (year, category_slug, coalesce(user_id::text, visitor_hash));
CREATE INDEX award_ballots_tally ON award_ballots (year, category_slug);

COMMENT ON TABLE award_ballots IS
    'D64: one ranked ballot per voter per category per award year. The tally reads this table only.';
