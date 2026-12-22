-- App accounts added from a connection the provider's project already had
-- (engine/src/integrations/registry.rs), next to those signed in to here.
--
-- The provider's user who owns the connection, or the profile's own user
-- for a connection shared with it, as checked when it was added; NULL for a
-- sign-in made here. The provider is always asked as this user. The user
-- manages such a connection at the provider: croffle never signs in to it
-- again, revokes it, or deletes it.
ALTER TABLE croffle.integration_accounts
    ADD COLUMN import_user_id text
        CHECK (octet_length(import_user_id) BETWEEN 1 AND 256);
