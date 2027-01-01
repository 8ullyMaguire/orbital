-- D68: how many followers a creator has on the platform that publishes a number, kept over time so
-- "creators above N followers" can filter search, and so the site can honestly say which platforms
-- still need credentials.
--
-- `entities.followers` is the latest measurement and is what search filters on (one index, one
-- column); `follower_snapshots` keeps every observation so a trend is possible later without
-- changing the read path. A platform with no public count never writes a row: absence means "not
-- measurable here", not "zero".

ALTER TABLE entities
    ADD COLUMN followers          int CHECK (followers >= 0),
    ADD COLUMN followers_platform text,
    ADD COLUMN followers_at       timestamptz,
    ADD COLUMN followers_tried_at timestamptz;

CREATE INDEX entities_followers ON entities (followers DESC) WHERE followers IS NOT NULL;

CREATE TABLE follower_snapshots (
    id          bigserial PRIMARY KEY,
    entity_id   uuid NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    platform    text NOT NULL,
    followers   int  NOT NULL CHECK (followers >= 0),
    observed_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (entity_id, platform, observed_at)
);

CREATE INDEX follower_snapshots_entity ON follower_snapshots (entity_id, observed_at DESC);
