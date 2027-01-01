-- D65: a creator's handle on somebody else's platform, indexed so a pasted profile link finds the
-- person. One row per (platform, handle); the parse lives in `src/social.rs` and both sides of the
-- lookup go through it, so what a member's links say and what a reader pastes agree by construction.
-- The table is derived data: `orbital handles` rebuilds it from links and canonical keys at will.

CREATE TABLE entity_handles (
    entity_id  uuid NOT NULL REFERENCES entities (id) ON DELETE CASCADE,
    platform   text NOT NULL CHECK (platform ~ '^[a-z][a-z0-9-]{0,23}$'),
    handle     text NOT NULL CHECK (handle = lower(handle) AND length(handle) BETWEEN 2 AND 64),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (platform, handle)
);

CREATE INDEX entity_handles_entity ON entity_handles (entity_id);

COMMENT ON TABLE entity_handles IS
    'D65: platform + handle -> entity. Filled by `orbital handles` from links and entity canonical keys.';
