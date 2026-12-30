-- Each change of the boards has the next revision. Two changes with the same revision cannot both be stored, so
-- a change that read old data fails and runs again. Open windows also read this table to see what is new.
CREATE TABLE change (
  revision INTEGER PRIMARY KEY,
  data TEXT NOT NULL,
  created_at INTEGER NOT NULL DEFAULT (unixepoch())
);

-- Hashes are text now, because not all databases return binary values in the same way.
UPDATE session SET hash = lower(hex(hash));
UPDATE oauth_code SET hash = lower(hex(hash));
UPDATE oauth_token SET hash = lower(hex(hash));
UPDATE ticket SET hash = lower(hex(hash));
DELETE FROM login_flow;
