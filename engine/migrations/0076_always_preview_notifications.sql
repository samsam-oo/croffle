-- Keep existing click bindings and push registrations intact. Every
-- delivery that can securely carry a preview now includes one.
ALTER TABLE croffle.devices DROP COLUMN notification_previews;
