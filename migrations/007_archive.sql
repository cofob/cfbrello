-- Automation: a card goes to the archive when it is in the list for this number of days.
ALTER TABLE list ADD COLUMN archive_after_days INTEGER;
-- When the card came into its list.
ALTER TABLE card ADD COLUMN listed_at TEXT;
UPDATE card SET listed_at = coalesce(
  (SELECT max(created_at) FROM activity WHERE card_id = card.id AND kind IN ('created', 'moved', 'restored')),
  created_at
);
CREATE TRIGGER card_listed_insert AFTER INSERT ON card BEGIN
  UPDATE card SET listed_at = strftime('%Y-%m-%dT%H:%M:%SZ') WHERE id = new.id;
END;
CREATE TRIGGER card_listed_move AFTER UPDATE OF list_id ON card WHEN new.list_id <> old.list_id BEGIN
  UPDATE card SET listed_at = strftime('%Y-%m-%dT%H:%M:%SZ') WHERE id = new.id;
END;
-- What comes back from the archive must not go there again at once.
CREATE TRIGGER card_listed_restore AFTER UPDATE OF archived_at ON card
WHEN new.archived_at IS NULL AND old.archived_at IS NOT NULL BEGIN
  UPDATE card SET listed_at = strftime('%Y-%m-%dT%H:%M:%SZ') WHERE id = new.id;
END;
CREATE TRIGGER list_listed_restore AFTER UPDATE OF archived_at ON list
WHEN new.archived_at IS NULL AND old.archived_at IS NOT NULL BEGIN
  UPDATE card SET listed_at = strftime('%Y-%m-%dT%H:%M:%SZ') WHERE list_id = new.id;
END;
CREATE TRIGGER board_listed_restore AFTER UPDATE OF archived_at ON board
WHEN new.archived_at IS NULL AND old.archived_at IS NOT NULL BEGIN
  UPDATE card SET listed_at = strftime('%Y-%m-%dT%H:%M:%SZ') WHERE list_id IN (SELECT id FROM list WHERE board_id = new.id);
END;

-- The place of a change in the order of all changes. An ID is not enough, because SQLite uses the IDs of deleted rows
-- again. Older changes have revision 0.
ALTER TABLE activity ADD COLUMN revision INTEGER NOT NULL DEFAULT 0;
-- The MCP connection that made the change.
ALTER TABLE activity ADD COLUMN grant_id INTEGER REFERENCES oauth_grant ON DELETE SET NULL;
CREATE INDEX activity_revision ON activity (revision, id);
CREATE INDEX activity_grant ON activity (grant_id) WHERE grant_id IS NOT NULL;
ALTER TABLE ticket ADD COLUMN grant_id INTEGER REFERENCES oauth_grant ON DELETE SET NULL;
-- The connection read all changes until this one. Null before its first call of read_updates.
ALTER TABLE oauth_grant ADD COLUMN seen_revision INTEGER;
ALTER TABLE oauth_grant ADD COLUMN seen_id INTEGER;
