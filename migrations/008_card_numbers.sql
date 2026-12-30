-- The highest ID of a deleted card. A text can mention a card by its ID, so no other card may get the same one.
CREATE TABLE deleted_card (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  last INTEGER NOT NULL
);
INSERT INTO deleted_card (id, last) SELECT 1, max(
  (SELECT coalesce(max(id), 0) FROM card),
  (SELECT coalesce(max(card_id), 0) FROM google_link),
  (SELECT coalesce(max(value), 0) FROM change, json_each(change.data, '$.cards'))
);
CREATE TRIGGER card_number_delete AFTER DELETE ON card BEGIN
  UPDATE deleted_card SET last = max(last, old.id);
END;
