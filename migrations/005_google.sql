-- The Google account of the owner: one row, which stays after a disconnection, so that a new connection continues.
CREATE TABLE google_account (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  -- Empty without a connection. It works only with the client secret, which is not in the database.
  refresh_token TEXT NOT NULL,
  -- Address of this site, for links to cards.
  origin TEXT NOT NULL,
  -- The calendar for cards.
  calendar_id TEXT NOT NULL,
  time_zone TEXT NOT NULL,
  -- JSON with the IDs of the calendars that the planner shows.
  calendars TEXT NOT NULL,
  -- Where the next look at the events and tasks starts.
  events_token TEXT,
  tasks_since TEXT,
  -- Google has all changes until this revision.
  revision INTEGER NOT NULL DEFAULT 0,
  synced_at INTEGER NOT NULL DEFAULT 0,
  locked_until INTEGER NOT NULL DEFAULT 0,
  error TEXT
);
-- The event or the task of a card, and what both sides had after the last synchronization.
-- It stays when somebody deletes the card, so that the next synchronization can delete the other side.
CREATE TABLE google_link (
  card_id INTEGER PRIMARY KEY,
  kind TEXT NOT NULL,
  remote_id TEXT NOT NULL UNIQUE,
  title TEXT NOT NULL,
  due TEXT,
  done INTEGER NOT NULL,
  -- Length of the event.
  minutes INTEGER NOT NULL,
  -- Hash of the text that we wrote. Null if the text is from Google, and then we do not change it.
  notes TEXT
);
