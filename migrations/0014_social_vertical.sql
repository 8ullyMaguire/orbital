-- D67: a home for the feed-native creators the Wikidata import brings in (TikTokers, Instagrammers,
-- influencers, internet personalities) — until now the vertical list had no place for them, so
-- they would have been filed under YouTubers or left empty. Sort 95 puts it after Indie Web and
-- before the adult vertical, and `populated_verticals` keeps it out of the nav until it has members.

INSERT INTO verticals (slug, label, description, icon, nsfw, sort)
VALUES ('social', 'Social Creators', 'TikTok, Instagram and the feed-native.', 'camera', false, 95)
ON CONFLICT (slug) DO NOTHING;
