-- The gateway's send tokens have a new format, and it takes none of the
-- earlier ones (engine/src/notifications.rs). Forgetting them here, before
-- the engine sends anything, keeps them from ever being sent again; the app
-- finds its device without one and registers it again. The sealed files,
-- which no row names any more, are swept like those of revoked devices.
DELETE FROM croffle.notifications;
