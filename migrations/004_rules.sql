-- What happens when a card comes into a list: `done` and `open` change its state.
ALTER TABLE list ADD COLUMN mark_cards TEXT NOT NULL DEFAULT 'keep';
ALTER TABLE list ADD COLUMN add_label_id INTEGER REFERENCES label ON DELETE SET NULL;
-- A card of the board moves to this list when it is done. One list of a board can have this.
ALTER TABLE list ADD COLUMN collects_done INTEGER NOT NULL DEFAULT 0;
