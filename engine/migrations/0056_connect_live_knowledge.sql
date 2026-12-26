-- `knowledge:read` now lets a connected app read its bot's MEMORY and
-- documents (engine/src/connect/tools.rs). Until now it covered only the
-- notes the user published, so no approval given before this holds for it.
--
-- The order matters while an earlier engine still answers: a request turns
-- into a code and a code into a grant, and each statement sees what the one
-- before it waited for.

-- Sign-ins not decided yet: the app has to ask again.
DELETE FROM croffle.connect_requests
WHERE 'knowledge:read' = ANY (scopes);

-- Codes not redeemed yet. A used one stays, so using it again still revokes
-- the grant it created.
DELETE FROM croffle.connect_codes
WHERE grant_id IS NULL AND 'knowledge:read' = ANY (scopes);

-- Connections stay, tokens included. `allowed_scopes` keeps the permission,
-- so the user can turn it on again.
UPDATE croffle.connect_grants
SET scopes = array_remove(scopes, 'knowledge:read')
WHERE 'knowledge:read' = ANY (scopes);
