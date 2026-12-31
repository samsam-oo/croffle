-- Whether the user closed a folder in the chat list, the same on all devices of
-- the account (engine/src/chat/tree.rs). Existing folders stay open.
ALTER TABLE croffle.chat_folders ADD COLUMN closed boolean NOT NULL DEFAULT false;
