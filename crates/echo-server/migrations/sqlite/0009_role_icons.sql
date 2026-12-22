-- A role's icon: an uploaded picture (content-addressed key, like avatars) or a Unicode emoji; never both.
ALTER TABLE roles ADD COLUMN icon_key TEXT;
ALTER TABLE roles ADD COLUMN icon_emoji TEXT;
