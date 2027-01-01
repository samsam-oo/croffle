-- Authority follows a delayed answer and the work it starts.
ALTER TABLE croffle.asking ADD COLUMN origin jsonb;
ALTER TABLE croffle.turn_chains ADD COLUMN origin jsonb;
-- True for a turn that a person started, which has a row only for its origin:
-- it is part of no chain and has none of a chain's limits.
ALTER TABLE croffle.turn_chains ADD COLUMN person boolean;
