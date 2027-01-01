-- D72: the bio is searched with ILIKE '%term%' and had no trigram index (display_name and handle
-- had one since the beginning), so every search scanned all 62k users' bios. On a loaded host that
-- was ~360 ms of the ~3.5 s a search took. Same index shape as users_display_trgm.
CREATE INDEX users_bio_trgm ON users USING gin (bio gin_trgm_ops);
