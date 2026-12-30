-- Requests of the app that created something. If the answer got lost, the app sends the request again with the same
-- key and gets the same row.
CREATE TABLE request (
  hash TEXT PRIMARY KEY,
  id INTEGER NOT NULL,
  created_at INTEGER NOT NULL DEFAULT (unixepoch())
) WITHOUT ROWID;
