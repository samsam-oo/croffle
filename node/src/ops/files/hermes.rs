// SPDX-License-Identifier: Apache-2.0
//! Compact a large or journaled Hermes database for the SQLite history reader.
//! The source is an already authorized handle; only a new in-memory database
//! crosses the import boundary, never source pages, indexes or schema text.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::rc::Rc;
use std::time::{Duration, Instant};

use cap_std::fs::File;
use rusqlite::{
    Connection, Error, ErrorCode, MAIN_DB, Row, Statement, config::DbConfig, limits::Limit,
    serialize::Data, types::ToSqlOutput::Borrowed,
};

const MAX_CHATS: usize = 512;
const MAX_MESSAGES: usize = 50_000;
const MAX_BYTES: usize = 64 * 1024 * 1024;
const MAX_CONTENT: i64 = 12 * 1024 * 1024;
const PAGE_SIZE: usize = 4096;

pub(super) fn preview(file: File, wal: Option<File>) -> Result<Vec<u8>, &'static str> {
    let deadline = Instant::now() + Duration::from_secs(85);
    super::hermes_vfs::with_source(
        file,
        wal,
        |source| restrict(source, deadline),
        |source| compact(source, MAX_BYTES / PAGE_SIZE, deadline),
    )
}

fn restrict(source: &mut Connection, deadline: Instant) -> rusqlite::Result<()> {
    source.progress_handler(1000, Some(move || Instant::now() >= deadline))?;
    source.set_db_config(DbConfig::SQLITE_DBCONFIG_DEFENSIVE, true)?;
    source.set_db_config(DbConfig::SQLITE_DBCONFIG_TRUSTED_SCHEMA, false)?;
    source.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_VIEW, false)?;
    source.set_db_config(DbConfig::SQLITE_DBCONFIG_ENABLE_TRIGGER, false)?;
    for (limit, value) in [
        (Limit::SQLITE_LIMIT_ATTACHED, 0),
        (Limit::SQLITE_LIMIT_LENGTH, 16 * 1024 * 1024),
        (Limit::SQLITE_LIMIT_SQL_LENGTH, 64 * 1024),
        (Limit::SQLITE_LIMIT_SCHEMA, 1024),
        (Limit::SQLITE_LIMIT_COLUMN, 256),
        (Limit::SQLITE_LIMIT_EXPR_DEPTH, 64),
        (Limit::SQLITE_LIMIT_PARSER_DEPTH, 128),
    ] {
        source.set_limit(limit, value)?;
    }
    source.execute_batch(
        "PRAGMA query_only = ON; PRAGMA temp_store = MEMORY;
         PRAGMA cache_size = -4096; PRAGMA automatic_index = OFF; BEGIN;",
    )?;
    let ordinary: i64 = source.query_row(
        "SELECT count(*) FROM sqlite_schema WHERE type = 'table' AND rootpage > 0
         AND name IN ('messages', 'sessions')",
        [],
        |row| row.get(0),
    )?;
    if ordinary != 2 {
        return Err(Error::InvalidQuery);
    }
    Ok(())
}

fn columns(source: &Connection, pragma: &str) -> rusqlite::Result<HashSet<String>> {
    source
        .prepare(pragma)?
        .query_map([], |row| {
            // Generated columns can execute expressions from the source. A
            // shadowed _rowid_ would invalidate both the scan and point reads.
            let name = row.get::<_, String>(1)?.to_ascii_lowercase();
            if row.get::<_, i32>(6)? != 0 || name == "_rowid_" {
                return Err(Error::InvalidQuery);
            }
            Ok(name)
        })?
        .collect()
}

// As in hermesDatabase.ts, column presence chooses between fixed fragments.
// Never interpolate identifiers or expressions supplied by the file.
fn session_query(fields: &HashSet<String>) -> String {
    let title = if fields.contains("title") {
        "CASE WHEN typeof(title) = 'text' AND octet_length(title) <= 65536 THEN title END"
    } else {
        "NULL"
    };
    let mut sql =
        format!("SELECT CASE WHEN ?2 THEN {title} END FROM sessions WHERE id = ?1 COLLATE BINARY");
    if fields.contains("hidden") {
        sql.push_str(" AND hidden = 0");
    }
    if fields.contains("source") {
        sql.push_str(" AND coalesce(source, '') NOT IN ('tool', 'subagent')");
    }
    if fields.contains("created_source") {
        sql.push_str(" AND created_source IS NOT 'subagent'");
    }
    sql.push_str(" LIMIT 1");
    sql
}

fn message_query(fields: &HashSet<String>) -> (String, String) {
    let id = if fields.contains("id") {
        "id"
    } else {
        "_rowid_"
    };
    let slot = if fields.contains("display_order") {
        format!("coalesce(display_order, {id})")
    } else {
        id.to_owned()
    };
    let active = if fields.contains("active") {
        "active"
    } else {
        "1"
    };
    let compacted = if fields.contains("compacted") {
        "compacted"
    } else {
        "0"
    };
    // octet_length reads the record header, not multi-page text or media.
    let metadata = format!(
        "session_id, _rowid_, {id}, CAST({slot} AS INTEGER),
                {active} IS 1, octet_length(content)"
    );
    let mut sql = format!(
        "typeof(session_id) = 'text' AND octet_length(session_id) BETWEEN 1 AND 4096
         AND instr(session_id, char(0)) = 0 AND role COLLATE BINARY IN ('user', 'assistant')
         AND ({active} = 1 OR {compacted} = 1) AND typeof(content) = 'text'
         AND typeof({id}) = 'integer' AND typeof({slot}) IN ('integer','real')
         AND {slot} BETWEEN -9007199254740991 AND 9007199254740991
         AND {slot} = CAST({slot} AS INTEGER)"
    );
    if fields.contains("_compressed_summary") {
        sql.push_str(" AND _compressed_summary = 0");
    }
    if fields.contains("compressed_summary") {
        sql.push_str(" AND compressed_summary = 0");
    }
    if fields.contains("display_kind") {
        sql.push_str(
            " AND coalesce(display_kind, '') NOT IN
            ('hidden', 'reasoning', 'analysis', 'thinking', 'tool_call', 'tool_result')",
        );
    }
    if fields.contains("display_metadata") {
        sql.push_str(" AND CASE WHEN display_metadata IS NULL THEN 1
            WHEN json_valid(display_metadata) THEN coalesce(json_extract(display_metadata, '$.model_only'), 0) = 0
            ELSE 0 END");
    }
    (metadata, sql)
}

// The first component is Hermes' insertion id, not a wall-clock time. The
// second is an unambiguous point lookup, even if id isn't the rowid alias.
type Rank = (i64, i64);

#[derive(Default)]
struct Chat {
    // slot -> (live, insertion rank, bytes); prefer live over compacted,
    // then the newest copy. Only load the winning content at copy time.
    slots: BTreeMap<i64, (bool, Rank, i64)>,
}

impl Chat {
    fn observe(&mut self, row: &Row<'_>, rank: Rank) -> rusqlite::Result<()> {
        if self.slots.len() <= MAX_MESSAGES {
            let candidate = (row.get::<_, bool>(4)?, rank, row.get::<_, i64>(5)?);
            self.slots
                .entry(row.get(3)?)
                .and_modify(|old| *old = candidate.max(*old))
                .or_insert(candidate);
        }
        Ok(())
    }
}

#[derive(Default)]
struct Candidates {
    by_id: HashMap<Rc<str>, (Rank, Option<Chat>)>,
    newest: BTreeMap<Rank, Rc<str>>,
    truncated: bool,
    retained: usize,
}

impl Candidates {
    fn collect(scan: &mut Statement<'_>, sessions: &mut Statement<'_>) -> rusqlite::Result<Self> {
        let mut result = Self::default();
        let mut rows = scan.query([])?;
        while let Some(row) = rows.next()? {
            let Ok(session) = row.get_ref(0)?.as_str() else {
                continue;
            };
            let rank = (row.get(2)?, row.get(1)?);
            if !result.by_id.contains_key(session) {
                // Once there is a known omission we can ignore all older
                // unknown sessions without looking up their titles or flags.
                if result.truncated
                    && result
                        .newest
                        .first_key_value()
                        .is_some_and(|(oldest, _)| rank <= *oldest)
                {
                    continue;
                }
                if !sessions.exists((session, false))? {
                    continue;
                }
                let id = Rc::<str>::from(session);
                // With non-rowid insertion ids a previously evicted session
                // could return. Never keep just its tail in that case.
                result
                    .by_id
                    .insert(id.clone(), (rank, (!result.truncated).then(Chat::default)));
                result.newest.insert(rank, id);
                if result.newest.len() > MAX_CHATS {
                    let (_, removed) = result.newest.pop_first().ok_or(Error::InvalidQuery)?;
                    if let Some((_, Some(chat))) = result.by_id.remove(&removed) {
                        result.retained -= chat.slots.len();
                    }
                    result.truncated = true;
                }
            }
            let Some((latest, cached)) = result.by_id.get_mut(session) else {
                continue;
            };
            if rank > *latest {
                let id = result.newest.remove(latest).ok_or(Error::InvalidQuery)?;
                result.newest.insert(rank, id);
                *latest = rank;
            }
            if let Some(chat) = cached {
                let before = chat.slots.len();
                chat.observe(row, rank)?;
                result.retained += chat.slots.len() - before;
                // Bounded even for many interleaved giant chats. Discard an
                // entire index, not a prefix; rebuild only if still needed.
                if result.retained > 2 * MAX_MESSAGES {
                    result.retained -= chat.slots.len();
                    *cached = None;
                }
            }
        }
        Ok(result)
    }
}

fn reread(messages: &mut Statement<'_>, session: &str) -> rusqlite::Result<Chat> {
    let mut chat = Chat::default();
    let mut rows = messages.query([session])?;
    while let Some(row) = rows.next()? {
        chat.observe(row, (row.get(2)?, row.get(1)?))?;
        if chat.slots.len() > MAX_MESSAGES {
            break;
        }
    }
    Ok(chat)
}

fn copy_chat(
    output: &mut Connection,
    sessions: &mut Statement<'_>,
    payload: &mut Statement<'_>,
    session: &str,
    chat: Chat,
    last_id: i64,
    deadline: Instant,
) -> rusqlite::Result<()> {
    let tx = output.transaction()?;
    sessions.query_row((session, true), |row| {
        tx.execute(
            "INSERT INTO sessions VALUES (?, ?)",
            (session, Borrowed(row.get_ref(0)?)),
        )
    })?;
    // Give successive chats disjoint id ranges in recency order, even if a
    // newer compacted copy lost to an older live row. Keep original slots.
    let first_id = last_id + 1 - chat.slots.len() as i64;
    let mut insert = tx.prepare("INSERT INTO messages VALUES (?, ?, ?, ?, ?, ?)")?;
    for (id, (slot, (_, (_, rowid), _))) in (first_id..).zip(chat.slots) {
        // Point reads can be too short to invoke the SQL progress hook.
        if Instant::now() >= deadline {
            return Err(Error::InvalidQuery);
        }
        payload.query_row((rowid, session), |row| {
            // Bind SQLite TEXT directly, including the NUL-prefixed Hermes
            // JSON marker. Decoding text and inline images stays in the app.
            insert.execute((
                id,
                session,
                Borrowed(row.get_ref(0)?),
                Borrowed(row.get_ref(1)?),
                Borrowed(row.get_ref(2)?),
                slot,
            ))
        })?;
    }
    drop(insert);
    tx.commit()
}

fn compact(source: &Connection, pages: usize, deadline: Instant) -> rusqlite::Result<Vec<u8>> {
    let session_fields = columns(source, "PRAGMA main.table_xinfo(sessions)")?;
    let fields = columns(source, "PRAGMA main.table_xinfo(messages)")?;
    let mut sessions = source.prepare(&session_query(&session_fields))?;
    let (metadata, visible) = message_query(&fields);
    // Never ORDER BY an unindexed id or group raw messages. Common Hermes
    // schemas use the rowid as id, so walk that B-tree backwards once.
    let mut candidates = Candidates::collect(
        &mut source.prepare(&format!(
            "SELECT {metadata} FROM messages NOT INDEXED WHERE {visible} ORDER BY _rowid_ DESC"
        ))?,
        &mut sessions,
    )?;
    let mut lookup = source.prepare(&format!(
        "SELECT {metadata} FROM messages WHERE session_id = ? COLLATE BINARY AND {visible}"
    ))?;
    let time = if fields.contains("timestamp") {
        "CASE WHEN typeof(timestamp) IN ('integer', 'real') THEN timestamp END"
    } else {
        "NULL"
    };
    let mut payload = source.prepare(&format!(
        "SELECT role, content, {time} FROM messages NOT INDEXED
         WHERE _rowid_ = ? AND session_id = ? COLLATE BINARY AND {visible}"
    ))?;
    let mut output = Connection::open_in_memory()?;
    // Bound the SQLite image itself, including all B-tree overhead. Reserve
    // one page for the omission marker, created only when needed.
    output.execute_batch(&format!(
        "PRAGMA page_size = {PAGE_SIZE}; PRAGMA max_page_count = {};
         CREATE TABLE sessions(id TEXT PRIMARY KEY, title TEXT);
         CREATE TABLE messages(id INTEGER PRIMARY KEY, session_id TEXT, role TEXT,
                               content TEXT, timestamp REAL, display_order INTEGER);",
        pages - 1
    ))?;
    let mut remaining = MAX_MESSAGES;
    for session in candidates.newest.into_values().rev() {
        if remaining == 0 {
            candidates.truncated = true;
            break;
        }
        let (_, cached) = candidates
            .by_id
            .remove(&session)
            .ok_or(Error::InvalidQuery)?;
        let chat = match cached {
            Some(chat) => chat,
            None => reread(&mut lookup, &session)?,
        };
        let count = chat.slots.len();
        let sizes = chat.slots.values().map(|(_, _, size)| *size);
        if count > remaining
            || sizes.clone().any(|size| size > MAX_CONTENT)
            || sizes.sum::<i64>() > MAX_BYTES as i64
        {
            candidates.truncated = true;
            continue;
        }
        match copy_chat(
            &mut output,
            &mut sessions,
            &mut payload,
            &session,
            chat,
            remaining as i64,
            deadline,
        ) {
            Ok(()) => remaining -= count,
            // SQLITE_FULL rolls back this chat only. A smaller, older chat
            // can still fit; don't return a partial transcript or stop here.
            Err(e) if e.sqlite_error_code() == Some(ErrorCode::DiskFull) => {
                candidates.truncated = true
            }
            Err(e) => return Err(e),
        }
    }
    if candidates.truncated {
        output.execute_batch(&format!(
            "PRAGMA max_page_count = {pages}; CREATE TABLE croffle_preview_truncated(omitted);"
        ))?;
    }
    // Cached source pages can keep the allocator from returning the memory
    // of `output` once it is dropped below.
    source.execute_batch("PRAGMA shrink_memory")?;
    let image = output.serialize(MAIN_DB)?;
    if image.len() > MAX_BYTES {
        return Err(Error::InvalidQuery);
    }
    let image = match image {
        Data::Owned(image) => image,
        Data::Shared(image) => return Ok(image.to_vec()),
    };
    // The image is already a full copy; free the database before the next one.
    drop(output);
    Ok(image.to_vec())
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;

    use super::*;

    fn project(mut source: Connection, pages: usize) -> rusqlite::Result<Vec<u8>> {
        let deadline = Instant::now() + Duration::from_secs(85);
        restrict(&mut source, deadline)?;
        compact(&source, pages, deadline)
    }

    fn fixture(sql: &str) -> Connection {
        let source = Connection::open_in_memory().expect("source");
        source.execute_batch(sql).expect("fixture");
        source
    }

    fn read(image: &[u8]) -> Connection {
        let mut result = Connection::open_in_memory().expect("output");
        result
            .deserialize_read_exact(MAIN_DB, image, image.len(), true)
            .expect("readable SQLite preview");
        result
    }

    fn truncated(db: &Connection) -> bool {
        db.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_schema WHERE type='table' AND name='croffle_preview_truncated')",
            [], |row| row.get(0)
        ).expect("omission marker")
    }

    fn handle(path: &Path) -> File {
        File::from_std(fs::File::open(path).expect("read-only handle"))
    }

    fn messages(path: &Path, wal: Option<&Path>) -> String {
        let image = preview(handle(path), wal.map(handle)).expect("preview");
        read(&image)
            .query_one(
                "SELECT group_concat(content, '|' ORDER BY id) FROM messages",
                [],
                |row| row.get(0),
            )
            .expect("messages")
    }

    #[test]
    fn retained_wal_includes_commits_but_not_a_flushed_uncommitted_tail()
    -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let live = temp.path().join("live.db");
        let log = temp.path().join("live.db-wal");
        let db = temp.path().join("state.db");
        let wal = temp.path().join("state.db-wal");
        let writer = Connection::open(&live)?;
        writer.execute_batch(
            "PRAGMA page_size = 1024;
             CREATE TABLE sessions(id TEXT PRIMARY KEY);
             CREATE TABLE messages(session_id TEXT, role TEXT, content TEXT);
             INSERT INTO sessions VALUES ('s');
             INSERT INTO messages VALUES ('s','user','old');
             PRAGMA journal_mode = WAL;
             UPDATE messages SET content = 'edited';
             INSERT INTO messages VALUES ('s','assistant','latest');",
        )?;
        let mut committed = fs::read(&log)?;
        writer.execute_batch("BEGIN; UPDATE messages SET content = 'not committed';")?;
        writer.cache_flush()?;
        fs::copy(&live, &db)?;
        fs::copy(&log, &wal)?;
        drop(writer);
        let main = fs::read(&db)?;
        let retained = fs::read(&wal)?;
        assert!(retained.starts_with(&committed));
        assert_eq!(&retained[committed.len() + 4..committed.len() + 8], &[0; 4]);

        assert_eq!(messages(&db, None), "old");
        assert_eq!(messages(&db, Some(&wal)), "edited|latest");
        assert_eq!(messages(&live, None), "edited|latest"); // Checkpointed on close.
        assert_eq!(fs::read(&db)?, main);
        assert_eq!(fs::read(&wal)?, retained);
        assert!(!temp.path().join("state.db-shm").exists());

        // SQLite alone would stop at the bad frame and silently omit 'latest'.
        *committed.last_mut().expect("last committed frame") ^= 1;
        fs::write(&wal, committed)?;
        assert_eq!(
            preview(handle(&db), Some(handle(&wal))),
            Err("state.db has an active journal")
        );
        Ok(())
    }

    #[test]
    fn restarted_wal_ignores_older_checkpointed_frames() -> Result<(), Box<dyn std::error::Error>> {
        let temp = tempfile::tempdir()?;
        let db = temp.path().join("state.db");
        let wal = temp.path().join("state.db-wal");
        let writer = Connection::open(&db)?;
        writer.execute_batch(
            "PRAGMA page_size = 65536;
             PRAGMA journal_mode = WAL;
             CREATE TABLE sessions(id TEXT PRIMARY KEY);
             CREATE TABLE messages(session_id TEXT, role TEXT, content TEXT);
             INSERT INTO sessions VALUES ('s');
             INSERT INTO messages VALUES ('s','user','old');
             PRAGMA wal_checkpoint(RESTART);
             UPDATE messages SET content = 'new';",
        )?;
        assert_eq!(messages(&db, Some(&wal)), "new");
        Ok(())
    }

    #[test]
    fn projects_only_visible_slots_and_preserves_hermes_text() -> rusqlite::Result<()> {
        let source = fixture(
            r#"
            CREATE TABLE sessions(id TEXT PRIMARY KEY, title TEXT, hidden INTEGER DEFAULT 0,
                                  source TEXT, created_source TEXT);
            INSERT INTO sessions VALUES ('a','Travel',0,NULL,NULL), ('b','Notes',0,'cli',NULL),
                ('hide','private',1,NULL,NULL), ('tool','private',0,'tool',NULL),
                ('sub','private',0,'subagent',NULL), ('child','private',0,NULL,'subagent');
            CREATE TABLE messages(id INTEGER, session_id TEXT, role TEXT, content TEXT, timestamp REAL,
                active INTEGER DEFAULT 1, compacted INTEGER DEFAULT 0, display_order INTEGER,
                display_kind TEXT, display_metadata TEXT, _compressed_summary INTEGER DEFAULT 0,
                compressed_summary INTEGER DEFAULT 0, reasoning TEXT DEFAULT 'private',
                tool_calls TEXT DEFAULT 'private', api_content TEXT DEFAULT 'private');
            INSERT INTO messages(id,session_id,role,content,timestamp,active,compacted,display_order) VALUES
                (8,'a','assistant','  answer  ',1.125,1,0,2),
                (7,'a','assistant','private',5,1,0,2),
                (6,'a','user','first',9,0,1,1),
                (11,'b','user',char(0) || 'json:[{"type":"text","text":"안녕"}]',NULL,1,0,NULL),
                (12,'a','assistant','private',8,0,1,2),
                (13,'a','assistant','private',9,0,0,3);
            INSERT INTO messages(id,session_id,role,content) VALUES
                (14,'a','tool','private'), (15,'a','system','private'), (16,'hide','user','private'),
                (17,'sub','user','private'), (18,'child','user','private'), (19,'tool','user','private'),
                (20,'missing','user','private'), (21,'a','assistant',CAST('private' AS BLOB));
            INSERT INTO messages(id,session_id,role,content,display_kind,display_metadata,_compressed_summary,compressed_summary) VALUES
                (22,'a','assistant','private','thinking',NULL,0,0),
                (23,'a','assistant','private',NULL,'{"model_only":true}',0,0),
                (24,'a','assistant','private',NULL,'invalid',0,0),
                (25,'a','assistant','private',NULL,NULL,1,0),
                (26,'a','assistant','private',NULL,NULL,0,1);
            CREATE TABLE other(unrelated TEXT);
            INSERT INTO other VALUES ('private');
        "#,
        );
        let image = project(source, MAX_BYTES / PAGE_SIZE)?;
        assert!(!image.windows(7).any(|w| w == b"private"));
        let db = read(&image);
        assert!(!truncated(&db));
        let rows = db
            .prepare(
                "SELECT title, role, content, timestamp, display_order FROM messages m
            JOIN sessions s ON s.id=m.session_id ORDER BY m.id DESC",
            )?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, Option<f64>>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(
            rows,
            [
                (
                    "Travel".into(),
                    "assistant".into(),
                    "  answer  ".into(),
                    Some(1.125),
                    2
                ),
                ("Travel".into(), "user".into(), "first".into(), Some(9.0), 1),
                (
                    "Notes".into(),
                    "user".into(),
                    "\0json:[{\"type\":\"text\",\"text\":\"안녕\"}]".into(),
                    None,
                    11
                ),
            ]
        );
        Ok(())
    }

    #[test]
    fn newest_sessions_win_even_without_optional_columns() -> rusqlite::Result<()> {
        let source = fixture(
            "
            CREATE TABLE sessions(id TEXT PRIMARY KEY);
            CREATE TABLE messages(session_id TEXT, role TEXT, content TEXT);
            WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<513)
              INSERT INTO sessions SELECT i FROM n;
            INSERT INTO messages SELECT id, 'user', id FROM sessions ORDER BY rowid;
            INSERT INTO messages VALUES ('1','assistant','most recent');
        ",
        );
        let db = read(&project(source, MAX_BYTES / PAGE_SIZE)?);
        assert!(truncated(&db));
        let result = db.query_row(
            "SELECT count(*), sum(session_id='1'), sum(session_id='2'), sum(session_id='513') FROM messages",
            [], |r| Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,i64>(2)?,r.get::<_,i64>(3)?))
        )?;
        assert_eq!(result, (513, 2, 0, 1));
        Ok(())
    }

    #[test]
    fn a_chat_over_the_message_limit_does_not_hide_smaller_chats() -> rusqlite::Result<()> {
        let source = fixture(
            "
            CREATE TABLE sessions(id TEXT PRIMARY KEY);
            INSERT INTO sessions VALUES ('large'), ('small');
            CREATE TABLE messages(session_id TEXT, role TEXT, content TEXT);
            INSERT INTO messages VALUES ('small','user','kept');
            WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<=50000)
              INSERT INTO messages SELECT 'large', 'user', 'omitted' FROM n;
        ",
        );
        let db = read(&project(source, MAX_BYTES / PAGE_SIZE)?);
        assert!(truncated(&db));
        assert_eq!(
            db.query_one("SELECT content FROM messages", [], |r| r
                .get::<_, String>(0))?,
            "kept"
        );
        Ok(())
    }

    #[test]
    fn page_limit_rolls_back_the_whole_chat_and_keeps_looking() -> rusqlite::Result<()> {
        let source = fixture(
            "
            CREATE TABLE sessions(id TEXT PRIMARY KEY);
            INSERT INTO sessions VALUES ('old'), ('large'), ('new');
            CREATE TABLE messages(session_id TEXT, role TEXT, content TEXT);
            INSERT INTO messages VALUES ('old','user','old'), ('large','user','omitted'),
              ('large','assistant',printf('%040000d',1)), ('new','user','new');
        ",
        );
        let image = project(source, 8)?;
        assert!(image.len() <= 8 * PAGE_SIZE);
        let db = read(&image);
        assert!(truncated(&db));
        assert_eq!(
            db.query_row(
                "SELECT group_concat(content ORDER BY id DESC) FROM messages",
                [],
                |r| r.get::<_, String>(0)
            )?,
            "new,old"
        );
        assert_eq!(
            db.query_row("SELECT count(*) FROM sessions", [], |r| r.get::<_, i64>(0))?,
            2
        );
        Ok(())
    }

    #[test]
    fn rejects_views_and_generated_or_shadowed_columns_without_sqlite_details() {
        for schema in [
            "CREATE VIEW messages AS SELECT 's' session_id, 'user' role, 'private' content;",
            "CREATE TABLE messages(session_id TEXT, role TEXT, content TEXT AS ('private'));",
            "CREATE TABLE messages(session_id TEXT, role TEXT, content TEXT, _ROWID_ INTEGER);",
        ] {
            let file = tempfile::NamedTempFile::new().expect("test file");
            let source = Connection::open(file.path()).expect("source");
            source
                .execute_batch("CREATE TABLE sessions(id TEXT PRIMARY KEY);")
                .expect("sessions");
            source.execute_batch(schema).expect("messages");
            drop(source);
            assert_eq!(
                preview(handle(file.path()), None),
                Err("invalid Hermes database")
            );
        }
    }
}
