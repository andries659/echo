-- Profile customisation: an "about me" text and a banner image.
-- banner_key, like avatar_key, names a file in the media store
-- (<sha256 of the stored bytes>.<ext>); the bytes live outside the database.
ALTER TABLE users ADD COLUMN bio TEXT;
ALTER TABLE users ADD COLUMN banner_key TEXT;
