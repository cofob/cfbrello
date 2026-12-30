-- When the work on a card starts, in the format of `due`. With it, a card has a period and not only a deadline.
ALTER TABLE card ADD COLUMN start TEXT;
-- The list takes the cards of the board that are due `today`, this `week`, or `later`. One list of a board can have
-- each value.
ALTER TABLE list ADD COLUMN takes_due TEXT NOT NULL DEFAULT 'none';

-- Calendars whose events become cards.
CREATE TABLE google_calendar (
  id TEXT PRIMARY KEY,
  board_id INTEGER NOT NULL REFERENCES board ON DELETE CASCADE,
  label_id INTEGER REFERENCES label ON DELETE SET NULL
);
-- The card of an event, or of a series of events. It stays when somebody deletes the card, so that the event does not
-- come back.
CREATE TABLE google_import (
  card_id INTEGER PRIMARY KEY,
  calendar_id TEXT NOT NULL,
  -- For a series, the ID of the series.
  event_id TEXT NOT NULL,
  -- The event that the card shows: its first start in a series, or an empty text. Null if there is no event now, and
  -- then the owner can change the card.
  occurrence TEXT,
  -- The last event that the owner marked as done.
  done_occurrence TEXT,
  repeats INTEGER NOT NULL,
  url TEXT NOT NULL,
  UNIQUE (calendar_id, event_id)
);
ALTER TABLE google_account ADD COLUMN imported_at INTEGER NOT NULL DEFAULT 0;

-- An event started at the due time of its card, and now it ends then. An event that got its length in Google keeps its
-- place, so its card gets a start. The others move with the next synchronization, because `google_link` has what is in
-- Google now.
ALTER TABLE google_link ADD COLUMN start TEXT;
INSERT INTO change (revision, data)
SELECT (SELECT coalesce(max(revision), 0) + 1 FROM change),
  json_object('boards', json_array(), 'cards', json_group_array(card.id))
FROM card JOIN google_link g ON g.card_id = card.id
WHERE g.kind = 'event' AND g.due LIKE '%T%' AND card.due = g.due AND (g.minutes <> 30 OR g.notes IS NULL)
HAVING count(*) > 0;
UPDATE card SET start = card.due, due = strftime('%Y-%m-%dT%H:%M', card.due, '+' || g.minutes || ' minutes')
FROM google_link g
WHERE g.card_id = card.id AND g.kind = 'event' AND g.due LIKE '%T%' AND card.due = g.due
  AND (g.minutes <> 30 OR g.notes IS NULL);
UPDATE google_link SET start = CASE WHEN minutes <> 30 OR notes IS NULL THEN due END,
  due = strftime('%Y-%m-%dT%H:%M', due, '+' || minutes || ' minutes')
WHERE kind = 'event' AND due LIKE '%T%';
ALTER TABLE google_link DROP COLUMN minutes;
