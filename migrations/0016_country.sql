-- D71: a creator's country, at country granularity only.
--
-- The stash-box crawl wrote the performer's `country` (ISO-2) into the bio as "Based in XX."; this
-- keeps it as a column so search can filter on it. Nothing finer is stored: no city, no coordinates,
-- and the 39% of members whose bio names no country stay NULL rather than being guessed.
-- `orbital countries` fills both tables from the bio phrase.

ALTER TABLE users
    ADD COLUMN country text CHECK (country ~ '^[A-Z]{2}$');

ALTER TABLE entities
    ADD COLUMN country text CHECK (country ~ '^[A-Z]{2}$');

CREATE INDEX users_country ON users (country) WHERE country IS NOT NULL;
CREATE INDEX entities_country ON entities (country) WHERE country IS NOT NULL;
