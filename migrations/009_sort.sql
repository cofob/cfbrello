-- The order in which a list shows its cards: `manual`, `oldest`, `newest`, or `due`. The positions stay, so that the
-- manual order can come back.
ALTER TABLE list ADD COLUMN sort_cards TEXT NOT NULL DEFAULT 'manual';
