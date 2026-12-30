-- Unknown historical archive dates stay unknown. Record only future archive
-- transitions, including imports and folders; no message or tree behavior changes.
ALTER TABLE croffle.session_records ADD COLUMN archived_at_ms bigint
    CHECK (archived_at_ms >= 0);
ALTER TABLE croffle.chat_folders ADD COLUMN archived_at_ms bigint
    CHECK (archived_at_ms >= 0);

CREATE FUNCTION croffle.archive_date() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NOT NEW.archived THEN
        NEW.archived_at_ms := NULL;
    ELSIF TG_OP = 'INSERT' THEN
        NEW.archived_at_ms := floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint;
    ELSIF NOT OLD.archived THEN
        NEW.archived_at_ms := floor(extract(epoch FROM clock_timestamp()) * 1000)::bigint;
    ELSE
        NEW.archived_at_ms := OLD.archived_at_ms;
    END IF;
    RETURN NEW;
END
$$;

CREATE TRIGGER session_archive_date
BEFORE INSERT OR UPDATE OF archived ON croffle.session_records
FOR EACH ROW EXECUTE FUNCTION croffle.archive_date();
CREATE TRIGGER folder_archive_date
BEFORE INSERT OR UPDATE OF archived ON croffle.chat_folders
FOR EACH ROW EXECUTE FUNCTION croffle.archive_date();
