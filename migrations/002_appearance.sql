-- Pictures for the background of boards.
CREATE TABLE image (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  mime TEXT NOT NULL,
  size INTEGER NOT NULL,
  blob_key TEXT NOT NULL
);
CREATE TRIGGER image_blob_delete AFTER DELETE ON image BEGIN
  INSERT OR REPLACE INTO dead_blob (key, delete_after) VALUES (old.blob_key, unixepoch());
END;

ALTER TABLE board ADD COLUMN style TEXT NOT NULL DEFAULT 'soft';
-- With an image, the style is not visible.
ALTER TABLE board ADD COLUMN image_id INTEGER REFERENCES image ON DELETE SET NULL;
ALTER TABLE board ADD COLUMN dim INTEGER NOT NULL DEFAULT 20;

-- The appearance of the application: one row with JSON.
CREATE TABLE preferences (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  data TEXT NOT NULL
);
