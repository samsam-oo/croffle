-- Whether an automatic turn came from one that may change no memory, kept
-- after the schedule that links the two is edited or deleted. Null before.
ALTER TABLE croffle.turn_chains ADD COLUMN memory_restricted boolean;
