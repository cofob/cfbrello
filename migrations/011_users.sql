-- More than one person. This migration only adds things, so the version before it still works until the deployment.

CREATE TABLE user (
  id INTEGER PRIMARY KEY,
  -- The `sub` claim of the identity provider. Null until the first sign-in of the owner.
  sub TEXT UNIQUE,
  -- For mentions: `@handle`.
  handle TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL,
  -- Only an address that the identity provider verified.
  email TEXT,
  admin INTEGER NOT NULL DEFAULT 0,
  disabled_at TEXT,
  time_zone TEXT,
  -- JSON with the choice of the mails.
  mail TEXT NOT NULL DEFAULT '{}',
  -- Secret for the link that ends the mails.
  mail_key TEXT UNIQUE,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ'))
);
-- The owner of everything that was here before. The account of CFBRELLO_OWNER_SUB gets it.
INSERT INTO user (id, handle, name, admin) VALUES (1, 'owner', 'Owner', 1);

CREATE TABLE team (
  id INTEGER PRIMARY KEY,
  name TEXT NOT NULL,
  color TEXT NOT NULL DEFAULT 'blue',
  -- For lists that take cards by their date.
  time_zone TEXT,
  week_start INTEGER,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ'))
);
CREATE TABLE team_member (
  team_id INTEGER NOT NULL REFERENCES team ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  admin INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (team_id, user_id)
) WITHOUT ROWID;
CREATE INDEX team_member_user ON team_member (user_id);

-- A board belongs to one person or to one team.
ALTER TABLE board ADD COLUMN owner_id INTEGER REFERENCES user ON DELETE CASCADE;
ALTER TABLE board ADD COLUMN team_id INTEGER REFERENCES team ON DELETE CASCADE;
-- Roles are numbers: 1 reads, 2 also comments, 3 also edits, 4 is an administrator. 0 is no access.
-- This one is for members of the team without their own role.
ALTER TABLE board ADD COLUMN team_role INTEGER NOT NULL DEFAULT 3;
-- The secret part of the public address. Null if the board is not public.
ALTER TABLE board ADD COLUMN public_key TEXT;
ALTER TABLE board ADD COLUMN public_files INTEGER NOT NULL DEFAULT 1;
ALTER TABLE board ADD COLUMN public_comments INTEGER NOT NULL DEFAULT 0;
ALTER TABLE board ADD COLUMN public_people INTEGER NOT NULL DEFAULT 0;
ALTER TABLE board ADD COLUMN public_history INTEGER NOT NULL DEFAULT 0;
UPDATE board SET owner_id = 1;
CREATE INDEX board_owner ON board (owner_id);
CREATE INDEX board_team ON board (team_id);
CREATE UNIQUE INDEX board_public ON board (public_key);

-- The own role of a person on a board of a team. The person can also be a guest from outside.
CREATE TABLE board_member (
  board_id INTEGER NOT NULL REFERENCES board ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  role INTEGER NOT NULL,
  PRIMARY KEY (board_id, user_id)
) WITHOUT ROWID;
CREATE INDEX board_member_user ON board_member (user_id);

-- How a person sees a board in the list of boards. It replaces `board.starred` and `board.position`.
CREATE TABLE board_user (
  board_id INTEGER NOT NULL REFERENCES board ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  starred INTEGER NOT NULL DEFAULT 0,
  position INTEGER,
  PRIMARY KEY (board_id, user_id)
) WITHOUT ROWID;
INSERT INTO board_user (board_id, user_id, starred, position) SELECT id, 1, starred, position FROM board;

-- The role of each person on each board that the person can see.
CREATE VIEW board_access AS
SELECT b.id AS board_id, b.owner_id AS user_id, 4 AS role FROM board b
WHERE b.team_id IS NULL AND b.owner_id IS NOT NULL
UNION ALL
SELECT b.id, m.user_id, CASE WHEN m.admin THEN 4 ELSE coalesce(o.role, b.team_role) END
FROM team_member m JOIN board b ON b.team_id = m.team_id
LEFT JOIN board_member o ON o.board_id = b.id AND o.user_id = m.user_id
WHERE m.admin OR coalesce(o.role, b.team_role) > 0
UNION ALL
SELECT o.board_id, o.user_id, o.role FROM board_member o JOIN board b ON b.id = o.board_id
WHERE b.team_id IS NOT NULL
  AND NOT EXISTS (SELECT 1 FROM team_member m WHERE m.team_id = b.team_id AND m.user_id = o.user_id);

-- Each person has an Inbox.
ALTER TABLE list ADD COLUMN owner_id INTEGER REFERENCES user ON DELETE CASCADE;
UPDATE list SET owner_id = 1 WHERE id = 1;
CREATE UNIQUE INDEX list_owner ON list (owner_id);

-- Labels of a person are for the Inbox and the own boards, and labels of a team for the boards of the team.
ALTER TABLE label ADD COLUMN owner_id INTEGER REFERENCES user ON DELETE CASCADE;
ALTER TABLE label ADD COLUMN team_id INTEGER REFERENCES team ON DELETE CASCADE;
UPDATE label SET owner_id = 1;
CREATE INDEX label_owner ON label (owner_id);
CREATE INDEX label_team ON label (team_id);

ALTER TABLE image ADD COLUMN owner_id INTEGER REFERENCES user ON DELETE CASCADE;
UPDATE image SET owner_id = 1;

-- The version before this one can still add rows until the deployment. They belong to the owner.
CREATE TRIGGER board_old_insert AFTER INSERT ON board WHEN new.owner_id IS NULL AND new.team_id IS NULL BEGIN
  UPDATE board SET owner_id = 1 WHERE id = new.id;
END;
CREATE TRIGGER label_old_insert AFTER INSERT ON label WHEN new.owner_id IS NULL AND new.team_id IS NULL BEGIN
  UPDATE label SET owner_id = 1 WHERE id = new.id;
END;
CREATE TRIGGER image_old_insert AFTER INSERT ON image WHEN new.owner_id IS NULL BEGIN
  UPDATE image SET owner_id = 1 WHERE id = new.id;
END;

-- Without a person, a session or a grant gives no access.
ALTER TABLE session ADD COLUMN user_id INTEGER REFERENCES user ON DELETE CASCADE;
UPDATE session SET user_id = 1;
CREATE INDEX session_user ON session (user_id);
ALTER TABLE oauth_grant ADD COLUMN user_id INTEGER REFERENCES user ON DELETE CASCADE;
UPDATE oauth_grant SET user_id = 1;
CREATE INDEX oauth_grant_user ON oauth_grant (user_id);
ALTER TABLE ticket ADD COLUMN user_id INTEGER REFERENCES user ON DELETE CASCADE;
UPDATE ticket SET user_id = 1;
-- The hash of the invitation that the person opened before the sign-in.
ALTER TABLE login_flow ADD COLUMN invitation TEXT;

ALTER TABLE comment ADD COLUMN user_id INTEGER REFERENCES user ON DELETE SET NULL;
UPDATE comment SET user_id = 1;
-- A file can belong to a comment of its card, and goes away with it.
ALTER TABLE attachment ADD COLUMN comment_id INTEGER REFERENCES comment ON DELETE CASCADE;
CREATE INDEX attachment_comment ON attachment (comment_id) WHERE comment_id IS NOT NULL;
ALTER TABLE ticket ADD COLUMN comment_id INTEGER REFERENCES comment ON DELETE CASCADE;
ALTER TABLE activity ADD COLUMN user_id INTEGER REFERENCES user ON DELETE SET NULL;
UPDATE activity SET user_id = 1 WHERE actor NOT IN ('auto', 'google');

CREATE TABLE user_preferences (
  user_id INTEGER PRIMARY KEY REFERENCES user ON DELETE CASCADE,
  data TEXT NOT NULL
);
INSERT INTO user_preferences (user_id, data) SELECT 1, data FROM preferences;

-- The choices of the administrators: one row with JSON.
CREATE TABLE setting (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  data TEXT NOT NULL
);

-- A link that works one time. It leads to the site, to a team, or to a board.
CREATE TABLE invitation (
  id INTEGER PRIMARY KEY,
  hash TEXT NOT NULL UNIQUE,
  created_by INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  -- Where the mail went, if there was one.
  email TEXT,
  team_id INTEGER REFERENCES team ON DELETE CASCADE,
  board_id INTEGER REFERENCES board ON DELETE CASCADE,
  role INTEGER NOT NULL DEFAULT 3,
  created_at INTEGER NOT NULL DEFAULT (unixepoch()),
  expires_at INTEGER NOT NULL
);

CREATE TABLE card_assignee (
  card_id INTEGER NOT NULL REFERENCES card ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  PRIMARY KEY (card_id, user_id)
) WITHOUT ROWID;
CREATE INDEX card_assignee_user ON card_assignee (user_id);
-- With `muted`, the person does not want to hear about the card, also as an assignee.
CREATE TABLE card_watch (
  card_id INTEGER NOT NULL REFERENCES card ON DELETE CASCADE,
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  muted INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (card_id, user_id)
) WITHOUT ROWID;
CREATE INDEX card_watch_user ON card_watch (user_id);

CREATE TABLE notification (
  id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  kind TEXT NOT NULL,
  -- Who did it.
  actor TEXT NOT NULL,
  actor_id INTEGER REFERENCES user ON DELETE SET NULL,
  card_id INTEGER REFERENCES card ON DELETE CASCADE,
  board_id INTEGER REFERENCES board ON DELETE CASCADE,
  team_id INTEGER REFERENCES team ON DELETE CASCADE,
  data TEXT NOT NULL,
  created_at TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%SZ')),
  read_at TEXT,
  -- Unix seconds. Null if no mail waits.
  mail_after INTEGER
);
CREATE INDEX notification_user ON notification (user_id, id);
CREATE INDEX notification_mail ON notification (mail_after) WHERE mail_after IS NOT NULL;

-- Phones that Firebase can wake. A phone goes away with the sign-in of its app.
CREATE TABLE push_device (
  grant_id INTEGER PRIMARY KEY REFERENCES oauth_grant ON DELETE CASCADE,
  -- The installation ID of Firebase.
  fid TEXT NOT NULL UNIQUE,
  -- When to wake the phone. NULL if there is nothing new.
  wake_at INTEGER,
  attempts INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX push_device_wake ON push_device (wake_at) WHERE wake_at IS NOT NULL;

-- The same tables for Google as before, but for each person.
CREATE TABLE google_user (
  user_id INTEGER PRIMARY KEY REFERENCES user ON DELETE CASCADE,
  refresh_token TEXT NOT NULL,
  origin TEXT NOT NULL,
  calendar_id TEXT NOT NULL,
  time_zone TEXT NOT NULL,
  calendars TEXT NOT NULL,
  events_token TEXT,
  tasks_since TEXT,
  revision INTEGER NOT NULL DEFAULT 0,
  synced_at INTEGER NOT NULL DEFAULT 0,
  imported_at INTEGER NOT NULL DEFAULT 0,
  locked_until INTEGER NOT NULL DEFAULT 0,
  error TEXT
);
INSERT INTO google_user (user_id, refresh_token, origin, calendar_id, time_zone, calendars, events_token, tasks_since,
  revision, synced_at, imported_at, error)
SELECT 1, refresh_token, origin, calendar_id, time_zone, calendars, events_token, tasks_since,
  revision, synced_at, imported_at, error FROM google_account;
-- The version before this one must not change Google anymore, because its notes about the cards stay behind.
UPDATE google_account SET locked_until = unixepoch() + 86400;
CREATE TABLE google_card (
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  -- No reference: the row stays when somebody deletes the card.
  card_id INTEGER NOT NULL,
  kind TEXT NOT NULL,
  remote_id TEXT NOT NULL,
  title TEXT NOT NULL,
  start TEXT,
  due TEXT,
  done INTEGER NOT NULL,
  notes TEXT,
  PRIMARY KEY (user_id, card_id),
  UNIQUE (user_id, remote_id)
);
INSERT INTO google_card (user_id, card_id, kind, remote_id, title, start, due, done, notes)
SELECT 1, card_id, kind, remote_id, title, start, due, done, notes FROM google_link;
CREATE TABLE google_source (
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  id TEXT NOT NULL,
  board_id INTEGER NOT NULL REFERENCES board ON DELETE CASCADE,
  label_id INTEGER REFERENCES label ON DELETE SET NULL,
  PRIMARY KEY (user_id, id)
);
INSERT INTO google_source (user_id, id, board_id, label_id) SELECT 1, id, board_id, label_id FROM google_calendar;
CREATE TABLE google_event (
  card_id INTEGER PRIMARY KEY,
  user_id INTEGER NOT NULL REFERENCES user ON DELETE CASCADE,
  calendar_id TEXT NOT NULL,
  event_id TEXT NOT NULL,
  occurrence TEXT,
  done_occurrence TEXT,
  repeats INTEGER NOT NULL,
  url TEXT NOT NULL,
  UNIQUE (user_id, calendar_id, event_id)
);
INSERT INTO google_event (card_id, user_id, calendar_id, event_id, occurrence, done_occurrence, repeats, url)
SELECT card_id, 1, calendar_id, event_id, occurrence, done_occurrence, repeats, url FROM google_import;
