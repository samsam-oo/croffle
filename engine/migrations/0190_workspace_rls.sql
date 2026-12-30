-- One schema, many private workspaces. Run as the schema/table owner, never
-- croffle_runtime. sqlx runs this entire migration in one transaction: no
-- unconstrained or temporarily unprotected table is visible to another writer.
-- Discover objects from the catalogs so migrations 0171-0184 (and gaps in their
-- numbering) participate without a second, inevitably stale table inventory.

CREATE FUNCTION croffle.workspace() RETURNS text
LANGUAGE sql STABLE PARALLEL SAFE
RETURN nullif(current_setting('croffle.workspace', true), '');

DO $$
BEGIN
    IF NOT EXISTS (SELECT FROM pg_roles WHERE rolname = 'croffle_runtime') THEN
        IF NOT (SELECT rolsuper FROM pg_roles WHERE rolname = current_user) THEN
            RAISE EXCEPTION 'preinstall LOGIN role croffle_runtime before migrating';
        END IF;
        -- Roles are cluster-wide but migrations can run in different databases.
        -- A database advisory lock cannot serialize that race. Catch either
        -- catalog insertion failure, then validate the winning role below.
        BEGIN
            CREATE ROLE croffle_runtime LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE
                NOREPLICATION NOBYPASSRLS;
        EXCEPTION WHEN duplicate_object OR unique_violation THEN
            NULL;
        END;
    END IF;
    IF EXISTS (
        SELECT FROM pg_roles WHERE rolname = 'croffle_runtime'
          AND (NOT rolcanlogin OR rolsuper OR rolbypassrls OR rolcreatedb
               OR rolcreaterole OR rolreplication)
    ) OR EXISTS (
        SELECT FROM pg_auth_members
        WHERE member = (SELECT oid FROM pg_roles WHERE rolname = 'croffle_runtime')
    ) THEN
        RAISE EXCEPTION 'croffle_runtime must be an unprivileged standalone LOGIN role';
    END IF;
    IF EXISTS (
        SELECT FROM pg_namespace WHERE nspname = 'croffle'
          AND nspowner = (SELECT oid FROM pg_roles WHERE rolname = 'croffle_runtime')
    ) OR EXISTS (
        SELECT FROM pg_class WHERE relnamespace = 'croffle'::regnamespace
          AND relowner = (SELECT oid FROM pg_roles WHERE rolname = 'croffle_runtime')
    ) OR EXISTS (
        SELECT FROM pg_proc WHERE pronamespace = 'croffle'::regnamespace
          AND proowner = (SELECT oid FROM pg_roles WHERE rolname = 'croffle_runtime')
    ) THEN
        RAISE EXCEPTION 'croffle_runtime must not own the schema or its relations';
    END IF;
END
$$;

DO $$
DECLARE
    item record;
    -- PostgreSQL tracks SQL-body dependencies on these table composite types.
    faded text := pg_get_functiondef('croffle.dream_faded(croffle.dream_strength)'::regprocedure);
    reachable text := pg_get_functiondef('croffle.document_reachable(croffle.documents,bigint)'::regprocedure);
BEGIN
    DROP FUNCTION croffle.dream_faded(croffle.dream_strength);
    DROP FUNCTION croffle.document_reachable(croffle.documents, bigint);
    FOR item IN
        SELECT oid FROM pg_class
        WHERE relnamespace = 'croffle'::regnamespace AND relkind IN ('r', 'p')
        ORDER BY oid
    LOOP
        -- A literal fast default fills old rows without UPDATE: immutable-event
        -- triggers, revision counters, room delivery and setup links stay intact.
        EXECUTE format('ALTER TABLE %s ADD COLUMN workspace_id text NOT NULL DEFAULT %L',
                       item.oid::regclass, 'primary');
        EXECUTE format('ALTER TABLE %s ALTER COLUMN workspace_id SET DEFAULT croffle.workspace()',
                       item.oid::regclass);
        EXECUTE format('ALTER TABLE %s ADD CONSTRAINT workspace_id_valid CHECK '
                       || '(workspace_id = %L OR workspace_id ~ %L)',
                       item.oid::regclass, 'primary', '^[0-9a-f]{32}$');
    END LOOP;
    EXECUTE faded;
    EXECUTE reachable;
END
$$;

-- Remove the view's old primary-key functional dependency before dropping the
-- key. Group by every unaggregated field and the workspace explicitly: even an
-- administrative reader that bypasses RLS must not merge different workspaces.
CREATE OR REPLACE VIEW croffle.current_dream_ideas AS
SELECT r.bot_id, array_agg(i.idea ORDER BY i.position) AS ideas,
       floor(extract(epoch FROM r.ideas_until) * 1000)::bigint AS expires_at_ms
FROM croffle.dream_reviews r
CROSS JOIN LATERAL (
    SELECT DISTINCT ON (croffle.dream_idea_key(u.idea)) u.idea, u.position
    FROM unnest(r.ideas) WITH ORDINALITY AS u(idea, position)
    WHERE NOT EXISTS (
        SELECT 1 FROM croffle.dream_idea_choices c
        WHERE c.workspace_id = r.workspace_id
          AND c.bot_id = r.bot_id AND c.idea_key = croffle.dream_idea_key(u.idea)
          AND (c.hidden_until IS NULL OR c.hidden_until > statement_timestamp())
    )
    ORDER BY croffle.dream_idea_key(u.idea), u.position
) i
WHERE date_trunc('milliseconds', r.ideas_until) > statement_timestamp()
GROUP BY r.workspace_id, r.bot_id, r.ideas_until;

-- Preserve foreign keys before dropping their referenced keys. Keep the full
-- definition (match type, actions, deferrability, validation state and composite
-- column order), changing only the two column lists. SET NULL must null only
-- the old reference columns, never the new non-null workspace discriminator.
CREATE TEMP TABLE _croffle_0190_foreign_keys ON COMMIT DROP AS
SELECT c.conrelid AS table_oid, c.conname,
       c.confrelid AS referenced_oid, pg_get_constraintdef(c.oid) AS definition,
       (SELECT string_agg(quote_ident(a.attname), ', ' ORDER BY k.position)
        FROM unnest(c.conkey) WITH ORDINALITY AS k(attnum, position)
        JOIN pg_attribute a ON a.attrelid = c.conrelid AND a.attnum = k.attnum) AS columns
FROM pg_constraint c
WHERE c.contype = 'f'
  AND (c.connamespace = 'croffle'::regnamespace
       OR c.confrelid IN (SELECT oid FROM pg_class WHERE relnamespace = 'croffle'::regnamespace));

-- pg_get_indexdef retains expressions, predicates, INCLUDE, NULLS NOT DISTINCT,
-- collations, opclasses, ordering, storage parameters and tablespaces. Rebuild
-- the indexes themselves, then reattach constraint indexes under their original
-- names; reconstructing just pg_constraint.conkey would lose standalone indexes.
CREATE TEMP TABLE _croffle_0190_unique_indexes ON COMMIT DROP AS
SELECT i.indrelid AS table_oid, ci.relname AS index_name,
       pg_get_indexdef(i.indexrelid) AS definition,
       c.conname, c.contype, c.condeferrable, c.condeferred,
       i.indisclustered, i.indisreplident
FROM pg_index i
JOIN pg_class ci ON ci.oid = i.indexrelid
LEFT JOIN pg_constraint c ON c.conindid = i.indexrelid AND c.contype IN ('p', 'u')
WHERE ci.relnamespace = 'croffle'::regnamespace AND i.indisunique;

DO $$
DECLARE
    item record;
    definition text;
BEGIN
    FOR item IN SELECT * FROM _croffle_0190_foreign_keys LOOP
        IF (SELECT relnamespace FROM pg_class WHERE oid = item.table_oid) <> 'croffle'::regnamespace
           OR (SELECT relnamespace FROM pg_class WHERE oid = item.referenced_oid) <> 'croffle'::regnamespace THEN
            RAISE EXCEPTION 'a croffle foreign key crosses schema boundaries: %', item.conname;
        END IF;
        EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', item.table_oid::regclass, item.conname);
    END LOOP;
    FOR item IN SELECT * FROM _croffle_0190_unique_indexes LOOP
        IF item.conname IS NOT NULL THEN
            EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', item.table_oid::regclass, item.conname);
        ELSE
            EXECUTE format('DROP INDEX croffle.%I', item.index_name);
        END IF;
    END LOOP;

    FOR item IN SELECT * FROM _croffle_0190_unique_indexes LOOP
        definition := regexp_replace(item.definition, '( USING [[:alnum:]_]+ \()', '\1workspace_id, ');
        IF definition = item.definition THEN
            RAISE EXCEPTION 'cannot scope unique index %', item.index_name;
        END IF;
        EXECUTE definition;
        IF item.conname IS NOT NULL THEN
            EXECUTE format('ALTER TABLE %s ADD CONSTRAINT %I %s USING INDEX %I%s%s',
                item.table_oid::regclass, item.conname,
                CASE item.contype WHEN 'p' THEN 'PRIMARY KEY' ELSE 'UNIQUE' END,
                item.index_name,
                CASE WHEN item.condeferrable THEN ' DEFERRABLE' ELSE ' NOT DEFERRABLE' END,
                CASE WHEN item.condeferred THEN ' INITIALLY DEFERRED' ELSE ' INITIALLY IMMEDIATE' END);
        END IF;
        IF item.indisclustered THEN
            EXECUTE format('ALTER TABLE %s CLUSTER ON %I', item.table_oid::regclass, item.index_name);
        END IF;
        IF item.indisreplident THEN
            EXECUTE format('ALTER TABLE %s REPLICA IDENTITY USING INDEX %I', item.table_oid::regclass, item.index_name);
        END IF;
    END LOOP;

    FOR item IN SELECT * FROM _croffle_0190_foreign_keys LOOP
        definition := regexp_replace(item.definition, '^FOREIGN KEY \(', 'FOREIGN KEY (workspace_id, ');
        definition := regexp_replace(definition, '(REFERENCES [^(]+\()', '\1workspace_id, ');
        IF definition ~ 'ON DELETE SET NULL($| [^(])' THEN
            definition := replace(definition, 'ON DELETE SET NULL',
                                  'ON DELETE SET NULL (' || item.columns || ')');
        END IF;
        EXECUTE format('ALTER TABLE %s ADD CONSTRAINT %I %s',
                       item.table_oid::regclass, item.conname, definition);
    END LOOP;
END
$$;

-- Existing, already-provisioned member databases must be copied by the offline
-- importer before serving anything. New accounts are born in this schema and
-- need no import. Suppress only the revision trigger for this bookkeeping edit;
-- UPDATE OF/profile triggers do not fire, and the primary row is not updated.
ALTER TABLE croffle.users ADD COLUMN workspace_imported boolean NOT NULL DEFAULT true;
DO $$
DECLARE
    mode "char";
BEGIN
    SELECT tgenabled INTO STRICT mode FROM pg_trigger
    WHERE tgrelid = 'croffle.users'::regclass AND tgname = 'users_revise';
    ALTER TABLE croffle.users DISABLE TRIGGER users_revise;
    UPDATE croffle.users SET workspace_imported = false
    WHERE workspace_id = 'primary' AND provisioned AND NOT is_primary;
    IF mode = 'O' THEN
        ALTER TABLE croffle.users ENABLE TRIGGER users_revise;
    ELSIF mode = 'R' THEN
        ALTER TABLE croffle.users ENABLE REPLICA TRIGGER users_revise;
    ELSIF mode = 'A' THEN
        ALTER TABLE croffle.users ENABLE ALWAYS TRIGGER users_revise;
    END IF;
END
$$;

-- An unpublished old setup reservation may already have a database/profile
-- directory. Never reuse those unknown files or credentials for a new account.
UPDATE croffle.member_setup SET id = DEFAULT WHERE workspace_id = 'primary';

-- Explicit columns preserve this INSERT ... SELECT after adding workspace_id;
-- conflict inference must name the new workspace-scoped unique key as well.
CREATE OR REPLACE FUNCTION croffle.social_changed() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    INSERT INTO croffle.social_updates (me, domain)
    SELECT DISTINCT me, domain FROM croffle.social_links WHERE me = NEW.id
    ON CONFLICT (workspace_id, me, domain) DO UPDATE SET me = EXCLUDED.me;
    RETURN NULL;
END
$$;

DO $$
DECLARE
    item record;
    policy record;
BEGIN
    FOR item IN
        SELECT oid FROM pg_class
        WHERE relnamespace = 'croffle'::regnamespace AND relkind IN ('r', 'p')
        ORDER BY oid
    LOOP
        -- A pre-existing permissive policy must not OR around isolation.
        FOR policy IN SELECT polname FROM pg_policy WHERE polrelid = item.oid LOOP
            EXECUTE format('DROP POLICY %I ON %s', policy.polname, item.oid::regclass);
        END LOOP;
        EXECUTE format('ALTER TABLE %s ENABLE ROW LEVEL SECURITY', item.oid::regclass);
        EXECUTE format('ALTER TABLE %s FORCE ROW LEVEL SECURITY', item.oid::regclass);
        EXECUTE format('CREATE POLICY workspace_isolation ON %s '
                       || 'USING (workspace_id = croffle.workspace()) '
                       || 'WITH CHECK (workspace_id = croffle.workspace())', item.oid::regclass);
    END LOOP;
    FOR item IN
        SELECT oid FROM pg_class
        WHERE relnamespace = 'croffle'::regnamespace AND relkind = 'v'
    LOOP
        EXECUTE format('ALTER VIEW %s SET (security_invoker = true)', item.oid::regclass);
    END LOOP;
    FOR item IN
        SELECT p.oid::regprocedure AS signature FROM pg_proc p
        WHERE p.pronamespace = 'croffle'::regnamespace AND p.prokind = 'f'
    LOOP
        EXECUTE format('ALTER FUNCTION %s SECURITY INVOKER', item.signature);
    END LOOP;
END
$$;

-- Runtime can work with rows and allocate identities, but cannot change schema,
-- policies/triggers, truncate data, reset sequences, or acquire ownership. The
-- migration login retains ownership for transactional offline DDL/imports; FORCE
-- means even that login must set a workspace locally before reading or writing.
REVOKE ALL ON SCHEMA croffle FROM PUBLIC, croffle_runtime;
GRANT USAGE ON SCHEMA croffle TO croffle_runtime;
REVOKE ALL ON ALL TABLES IN SCHEMA croffle FROM PUBLIC, croffle_runtime;
GRANT SELECT, INSERT, UPDATE, DELETE ON ALL TABLES IN SCHEMA croffle TO croffle_runtime;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA croffle FROM PUBLIC, croffle_runtime;
GRANT USAGE, SELECT ON ALL SEQUENCES IN SCHEMA croffle TO croffle_runtime;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA croffle FROM PUBLIC, croffle_runtime;
GRANT EXECUTE ON ALL FUNCTIONS IN SCHEMA croffle TO croffle_runtime;

-- Do not default-grant future tables/functions: a later migration must first
-- provide workspace keys, FORCE RLS and invoker views, then explicitly grant DML.
ALTER DEFAULT PRIVILEGES IN SCHEMA croffle REVOKE ALL ON TABLES FROM PUBLIC, croffle_runtime;
ALTER DEFAULT PRIVILEGES IN SCHEMA croffle REVOKE ALL ON SEQUENCES FROM PUBLIC, croffle_runtime;
ALTER DEFAULT PRIVILEGES IN SCHEMA croffle REVOKE ALL ON FUNCTIONS FROM PUBLIC, croffle_runtime;
