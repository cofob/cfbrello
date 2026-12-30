CREATE TABLE board (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  color TEXT NOT NULL DEFAULT 'blue',
  starred INTEGER NOT NULL DEFAULT 0,
  position INTEGER NOT NULL,
  archived_at TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ'))
);

-- The Inbox is the only list without a board.
CREATE TABLE list (
  id INTEGER PRIMARY KEY,
  board_id INTEGER REFERENCES board ON DELETE CASCADE,
  name TEXT NOT NULL,
  color TEXT NOT NULL DEFAULT 'gray',
  position INTEGER NOT NULL,
  archived_at TEXT
);
CREATE INDEX list_board ON list (board_id, position);
INSERT INTO list (id, board_id, name, position) VALUES (1, NULL, 'Inbox', 0);

CREATE TABLE card (
  id INTEGER PRIMARY KEY,
  list_id INTEGER NOT NULL REFERENCES list ON DELETE CASCADE,
  title TEXT NOT NULL,
  description TEXT NOT NULL DEFAULT '',
  position INTEGER NOT NULL,
  due TEXT,
  done_at TEXT,
  cover_attachment_id INTEGER REFERENCES attachment ON DELETE SET NULL,
  archived_at TEXT,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ')),
  updated_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ'))
);
CREATE INDEX card_list ON card (list_id, position);
CREATE INDEX card_due ON card (due) WHERE due IS NOT NULL;

CREATE TABLE label (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  color TEXT NOT NULL
);
CREATE TABLE card_label (
  card_id INTEGER NOT NULL REFERENCES card ON DELETE CASCADE,
  label_id INTEGER NOT NULL REFERENCES label ON DELETE CASCADE,
  PRIMARY KEY (card_id, label_id)
) WITHOUT ROWID;
CREATE INDEX card_label_label ON card_label (label_id);

CREATE TABLE checklist (
  id INTEGER PRIMARY KEY,
  card_id INTEGER NOT NULL REFERENCES card ON DELETE CASCADE,
  name TEXT NOT NULL
);
CREATE INDEX checklist_card ON checklist (card_id);
CREATE TABLE checklist_item (
  id INTEGER PRIMARY KEY,
  checklist_id INTEGER NOT NULL REFERENCES checklist ON DELETE CASCADE,
  text TEXT NOT NULL,
  done INTEGER NOT NULL DEFAULT 0,
  position INTEGER NOT NULL
);
CREATE INDEX checklist_item_checklist ON checklist_item (checklist_id, position);

CREATE TABLE attachment (
  id INTEGER PRIMARY KEY,
  card_id INTEGER NOT NULL REFERENCES card ON DELETE CASCADE,
  name TEXT NOT NULL,
  mime TEXT NOT NULL,
  size INTEGER NOT NULL,
  blob_key TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ'))
);
CREATE INDEX attachment_card ON attachment (card_id);

CREATE TABLE comment (
  id INTEGER PRIMARY KEY,
  card_id INTEGER NOT NULL REFERENCES card ON DELETE CASCADE,
  body TEXT NOT NULL,
  actor TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ')),
  edited_at TEXT
);
CREATE INDEX comment_card ON comment (card_id);

CREATE TABLE activity (
  id INTEGER PRIMARY KEY,
  card_id INTEGER REFERENCES card ON DELETE CASCADE,
  board_id INTEGER REFERENCES board ON DELETE CASCADE,
  actor TEXT NOT NULL,
  kind TEXT NOT NULL,
  data TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ'))
);
CREATE INDEX activity_card ON activity (card_id);
CREATE INDEX activity_board ON activity (board_id);

CREATE VIRTUAL TABLE card_fts USING fts5 (title, description, comments, tokenize = 'unicode61');
CREATE TRIGGER card_fts_insert AFTER INSERT ON card BEGIN
  INSERT INTO card_fts (rowid, title, description, comments) VALUES (new.id, new.title, new.description, '');
END;
CREATE TRIGGER card_fts_update AFTER UPDATE OF title, description ON card BEGIN
  UPDATE card_fts SET title = new.title, description = new.description WHERE rowid = new.id;
END;
CREATE TRIGGER card_fts_delete AFTER DELETE ON card BEGIN
  DELETE FROM card_fts WHERE rowid = old.id;
END;
CREATE TRIGGER comment_fts_insert AFTER INSERT ON comment BEGIN
  UPDATE card_fts SET comments = (SELECT group_concat(body, char(10)) FROM comment WHERE card_id = new.card_id)
  WHERE rowid = new.card_id;
END;
CREATE TRIGGER comment_fts_update AFTER UPDATE OF body ON comment BEGIN
  UPDATE card_fts SET comments = (SELECT group_concat(body, char(10)) FROM comment WHERE card_id = new.card_id)
  WHERE rowid = new.card_id;
END;
CREATE TRIGGER comment_fts_delete AFTER DELETE ON comment BEGIN
  UPDATE card_fts SET comments = coalesce((SELECT group_concat(body, char(10)) FROM comment WHERE card_id = old.card_id), '')
  WHERE rowid = old.card_id;
END;

-- Blobs to delete. An upload adds its key first and removes it when the attachment exists,
-- so a failed upload leaves no blob behind.
CREATE TABLE dead_blob (
  key TEXT PRIMARY KEY,
  delete_after INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TRIGGER attachment_blob_delete AFTER DELETE ON attachment BEGIN
  INSERT OR REPLACE INTO dead_blob (key, delete_after) VALUES (old.blob_key, unixepoch());
END;

-- Secrets are stored only as SHA-256 hashes. Times below are Unix seconds.
CREATE TABLE session (
  hash BLOB PRIMARY KEY,
  expires_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE login_flow (
  hash BLOB PRIMARY KEY,
  nonce TEXT NOT NULL,
  verifier TEXT NOT NULL,
  return_to TEXT NOT NULL,
  expires_at INTEGER NOT NULL
) WITHOUT ROWID;

CREATE TABLE oauth_client (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL,
  redirect_uris TEXT NOT NULL,
  created_at INTEGER NOT NULL DEFAULT (unixepoch())
);
CREATE TABLE oauth_request (
  id TEXT PRIMARY KEY,
  client_id TEXT NOT NULL REFERENCES oauth_client ON DELETE CASCADE,
  redirect_uri TEXT NOT NULL,
  state TEXT,
  scope TEXT NOT NULL,
  challenge TEXT NOT NULL,
  expires_at INTEGER NOT NULL
);
-- One approval of the owner. Deleting it revokes all its tokens.
CREATE TABLE oauth_grant (
  id INTEGER PRIMARY KEY,
  client_id TEXT NOT NULL REFERENCES oauth_client ON DELETE CASCADE,
  scope TEXT NOT NULL,
  created_at INTEGER NOT NULL DEFAULT (unixepoch()),
  last_used_at INTEGER
);
CREATE TABLE oauth_code (
  hash BLOB PRIMARY KEY,
  grant_id INTEGER NOT NULL REFERENCES oauth_grant ON DELETE CASCADE,
  redirect_uri TEXT NOT NULL,
  challenge TEXT NOT NULL,
  used INTEGER NOT NULL DEFAULT 0,
  expires_at INTEGER NOT NULL
) WITHOUT ROWID;
CREATE TABLE oauth_token (
  hash BLOB PRIMARY KEY,
  grant_id INTEGER NOT NULL REFERENCES oauth_grant ON DELETE CASCADE,
  refresh INTEGER NOT NULL,
  used INTEGER NOT NULL DEFAULT 0,
  expires_at INTEGER NOT NULL
) WITHOUT ROWID;

-- Links that work without a session: one upload to a card, or downloads of one attachment.
CREATE TABLE ticket (
  hash BLOB PRIMARY KEY,
  card_id INTEGER REFERENCES card ON DELETE CASCADE,
  attachment_id INTEGER REFERENCES attachment ON DELETE CASCADE,
  name TEXT,
  actor TEXT NOT NULL,
  expires_at INTEGER NOT NULL
) WITHOUT ROWID;
