use super::*;
use crate::chat::room;
use crate::events::Events;
use crate::testing::Database;

#[test]
fn only_canonical_chat_links_select_sources() {
    assert_eq!(
        ids("앞#[42:선택한 제목]뒤 #[7:100%25 %5B예%5D %40Atlas %23]"),
        [42, 7]
    );
    assert_eq!(ids("#[9223372036854775807:끝]"), [i64::MAX]);
    for text in [
        "#42",
        "# heading",
        "@#42",
        "[42:제목]",
        "#[0:제목]",
        "#[-1:제목]",
        "#[+1:제목]",
        "#[01:제목]",
        "#[9223372036854775808:제목]",
        "#[1:]",
        "#[1: 　]",
        "#[1:line\nbreak]",
        "#[1:a\u{7f}b]",
        "#[1:@Atlas]",
        "#[1:#42]",
        "#[1:[nested]",
        "#[1:%5b]",
        "#[1:%5d]",
        "#[1:%41]",
        "#[1:%]",
        "#[1:%2]",
        "#[1:no end",
    ] {
        assert!(ids(text).is_empty(), "{text:?}");
    }
    assert_eq!(ids("#[1:label]trailing] #[2:okay]"), [1, 2]);
    assert_eq!(ids("#[1:bad #[2:good]"), [2]);
}

#[test]
fn unicode_and_escaped_labels_have_decoded_limits_and_first_distinct_ids_win() {
    assert_eq!(ids(&format!("#[1:{}]", "한".repeat(120))), [1]);
    assert!(ids(&format!("#[1:{}]", "한".repeat(121))).is_empty());
    assert_eq!(ids(&format!("#[1:{}]", "%5B".repeat(120))), [1]);
    assert!(ids(&format!("#[1:{}]", "%5B".repeat(121))).is_empty());
    assert_eq!(
        ids("#[1:a] #[1:b] #[2:c] #[3:d] #[4:e] #[5:f]"),
        [1, 2, 3, 4]
    );
    let roster = room::Roster::new(1, &[1, 2], [(1, "Atlas"), (2, "Sage")]);
    let text = "비교#[42:%40all %40Sage %23title] 부탁";
    let (bots, prose) = roster.user_addressed(text).expect("literal chat label");
    assert!(bots.is_empty());
    assert_eq!(prose, text);
}

#[test]
fn display_projection_does_not_change_source_ids_or_bot_addressing() {
    let roster = room::Roster::new(1, &[1, 2], [(1, "Atlas"), (2, "Sage")]);
    let text = "앞#[42:%40all %23%5B7:other%5D] @Sage 뒤";
    assert_eq!(chat_links::titles(text), "앞#@all #[7:other] @Sage 뒤");
    assert_eq!(ids(text), [42]);
    let (bots, prose) = roster.user_addressed(text).expect("addressed user text");
    assert_eq!(bots, [2]);
    assert_eq!(prose, text);
}

#[test]
fn escaped_excerpt_budgets_include_metadata_and_do_not_split_unicode() {
    let row = Row {
        title: "<한".repeat(80),
        cursor: Some(i64::MAX),
        role: Some("user".into()),
        text: Some("<한\\\"\n".repeat(1000)),
        date: Some("2027-01-02".into()),
        author: None,
        author_bot: None,
        more: Some(true),
    };
    assert!(bounded_line(i64::MAX, &row, 0).is_none());
    for budget in [1024, 1300, MAX_BYTES] {
        let rendered = bounded_line(i64::MAX, &row, budget).expect("metadata fits");
        assert!(rendered.len() <= budget);
        assert!(!rendered.contains('<'));
        let value: Value = serde_json::from_str(&rendered).expect("whole JSON");
        assert_eq!(value["truncated"], true);
        assert!(
            value["text"]
                .as_str()
                .expect("text")
                .chars()
                .all(|c| "<한\\\"\n".contains(c))
        );
    }
}

async fn append(db: &Database, device: i64, bot: i64, session: i64, kind: &str, text: &str) -> i64 {
    Events::new(db.pool.clone())
        .append(device, super::super::event(kind, bot, session, 0, text))
        .await
        .expect("append event")
        .cursor
}

fn messages(page: &Value) -> &[Value] {
    page["messages"].as_array().expect("messages")
}

#[tokio::test]
async fn pages_exclude_invisible_and_incomplete_messages_before_limiting() {
    let db = Database::create().await;
    let device = db.pair().await;
    let (_, origin) = db.chat(device, "Atlas").await;
    let (source_bot, target) = db.chat(device, "Source").await;
    let mut expected = Vec::new();
    for n in 0..12 {
        expected.push(
            append(
                &db,
                device,
                source_bot,
                target,
                "user",
                &format!("visible {n}"),
            )
            .await,
        );
    }
    let mut hidden = Vec::new();
    for _ in 0..20 {
        hidden.push(append(&db, device, source_bot, target, "user", "taken back").await);
    }
    let rewind = append(&db, device, source_bot, target, "chat_rewound", "{}").await;
    sqlx::query("UPDATE croffle.event_records SET hidden_by = $1 WHERE cursor = ANY($2)")
        .bind(rewind)
        .bind(&hidden)
        .execute(&db.pool)
        .await
        .expect("rewind");
    append(
        &db,
        device,
        source_bot,
        target,
        "ai_delta",
        "unfinished streaming",
    )
    .await;
    append(
        &db,
        device,
        source_bot,
        target,
        "assistant_part",
        "unfinished canonical prefix",
    )
    .await;
    expected.reverse();
    let first = page(&db.pool, origin, target, None)
        .await
        .expect("first page");
    assert_eq!(messages(&first).len(), PAGE_MESSAGES);
    let first_cursors: Vec<_> = messages(&first)
        .iter()
        .map(|m| m["cursor"].as_i64().expect("message cursor"))
        .collect();
    assert_eq!(first_cursors, expected[..PAGE_MESSAGES]);
    let next = first["next"].as_i64().expect("older page cursor");
    assert_eq!(Some(next), first_cursors.last().copied());
    let second = page(&db.pool, origin, target, Some(next))
        .await
        .expect("second page");
    assert_eq!(
        messages(&second)
            .iter()
            .map(|m| m["cursor"].as_i64().expect("message cursor"))
            .collect::<Vec<_>>(),
        expected[PAGE_MESSAGES..]
    );
    assert!(second["next"].is_null());
    assert!(
        messages(&second)
            .iter()
            .all(|m| m["cursor"].as_i64().expect("message cursor") < next)
    );
    db.drop().await;
}

#[tokio::test]
async fn canonical_endings_reassemble_bounded_prefixes_without_exposing_orphan_parts() {
    let db = Database::create().await;
    let device = db.pair().await;
    let (_, origin) = db.chat(device, "Atlas").await;
    let (bot, target) = db.chat(device, "Source").await;
    append(&db, device, bot, target, "ai_started", "earlier request").await;
    append(
        &db,
        device,
        bot,
        target,
        "assistant_part",
        "unfinished old reply",
    )
    .await;
    append(&db, device, bot, target, "ai_failed", "interrupted").await;
    append(&db, device, bot, target, "ai_started", "current request").await;
    append(&db, device, bot, target, "assistant_part", "reply first ").await;
    append(&db, device, bot, target, "ai_tool", "/read example.txt").await;
    append(&db, device, bot, target, "ai_delta", "streamed duplicate").await;
    append(&db, device, bot, target, "assistant_part", "reply middle ").await;
    let reply = append(&db, device, bot, target, "assistant", "reply end").await;
    append(
        &db,
        device,
        bot,
        target,
        "import_user_part",
        "import first ",
    )
    .await;
    let imported = append(&db, device, bot, target, "import_user", "import end").await;
    append(
        &db,
        device,
        bot,
        target,
        "import_assistant_part",
        "unclosed import",
    )
    .await;
    let result = page(&db.pool, origin, target, None)
        .await
        .expect("canonical messages");
    assert_eq!(
        messages(&result)
            .iter()
            .map(|m| {
                (
                    m["cursor"].as_i64().expect("message cursor"),
                    m["text"].as_str().expect("message text"),
                )
            })
            .collect::<Vec<_>>(),
        [
            (imported, "import first import end"),
            (reply, "reply first reply middle reply end")
        ]
    );
    assert!(result["next"].is_null());
    assert_eq!(messages(&result)[1]["truncated"], false);
    let older = page(&db.pool, origin, target, Some(imported))
        .await
        .expect("exclusive cursor");
    assert_eq!(messages(&older)[0]["cursor"], reply);
    db.drop().await;
}

#[tokio::test]
async fn excerpts_keep_real_metadata_bound_escaped_bytes_and_withhold_credentials() {
    let db = Database::create().await;
    let device = db.pair().await;
    let (bot, origin) = db.chat(device, "Atlas").await;
    let (source_bot, target) = db.chat(device, "Source").await;
    sqlx::query("UPDATE croffle.sessions SET title = 'Renamed source' WHERE id = $1")
        .bind(target)
        .execute(&db.pool)
        .await
        .expect("rename");
    let secret = format!("Bearer {}", "abcd1234".repeat(5));
    // Imported/legacy data can contain credential-shaped text even though new
    // user submissions cannot. It must be checked before excerpt truncation.
    sqlx::query(
        "INSERT INTO croffle.events \
        (actor_id, kind, bot_id, session_id, approval_id, text, created_at_ms) \
        VALUES ($1,'import_user',$2,$3,0,$4,0)",
    )
    .bind(device)
    .bind(source_bot)
    .bind(target)
    .bind(&secret)
    .execute(&db.pool)
    .await
    .expect("legacy credential-shaped import");
    let secret_page = page(&db.pool, origin, target, None)
        .await
        .expect("guarded page");
    assert_eq!(messages(&secret_page)[0]["text"], guard::WITHHELD);
    assert_eq!(messages(&secret_page)[0]["origin"]["date"], "unknown");
    assert!(!secret_page.to_string().contains(&secret));
    append(
        &db,
        device,
        source_bot,
        target,
        "user",
        &"<한\"".repeat(1800),
    )
    .await;
    let token = format!("#[{target}:old picker label]");
    let block = room::references(&db.pool, origin, &token)
        .await
        .expect("context");
    assert!(block.len() <= MAX_BYTES);
    assert!(!block.contains("old picker label"));
    assert!(!block.contains("<한"));
    let quote: Value = block
        .lines()
        .find_map(|line| serde_json::from_str(line).ok())
        .expect("JSON quote");
    assert_eq!(quote["begin"], provenance::BEGIN);
    assert_eq!(quote["end"], provenance::END);
    assert_eq!(quote["origin"]["chat_id"], target);
    assert_eq!(quote["origin"]["title"], "Renamed source");
    assert_eq!(
        quote["origin"]["date"].as_str().expect("UTC date").len(),
        10
    );
    assert_eq!(quote["source"], "other_private_chat");
    assert_eq!(quote["role"], "user");
    assert_eq!(quote["truncated"], true);
    let full = page(&db.pool, origin, target, None)
        .await
        .expect("bounded page");
    assert!(crate::text::json_line(&full).len() <= MAX_BYTES);
    assert!(
        full["untrusted"]
            .as_str()
            .is_some_and(|s| s.contains("NOT this conversation"))
    );
    // Placeholder metadata must not be replaced with the user's first message.
    sqlx::query("UPDATE croffle.sessions SET title = $2 WHERE id = $1")
        .bind(target)
        .bind(tree::NEW_CHAT)
        .execute(&db.pool)
        .await
        .expect("unnamed");
    let unnamed = page(&db.pool, origin, target, None)
        .await
        .expect("unnamed source");
    assert_eq!(messages(&unnamed)[0]["origin"]["title"], "Untitled chat");
    let at = room::references(&db.pool, origin, "보자@Source, 의견")
        .await
        .expect("bot reference");
    assert!(at.contains(&format!("\"bot_id\":{source_bot}")));
    assert!(!at.contains(&format!("\"bot_id\":{bot}")));
    db.drop().await;
}

async fn legacy_grant(db: &Database, device: i64, bot: i64, session: i64) {
    let client = "0123456789abcdef0123456789abcdef";
    sqlx::query("INSERT INTO croffle.connect_clients (id, name, redirect_uris, approved) \
        VALUES ($1, 'Example app', ARRAY['https://app.example.com/callback'], true) ON CONFLICT DO NOTHING")
        .bind(client).execute(&db.pool).await.expect("client");
    sqlx::query(
        "INSERT INTO croffle.connect_grants \
        (bot_id, device_id, client_id, client_name, resource, scopes, allowed_scopes, \
         expires_at, access_hash, access_expires_at, refresh_family, refresh_hash, session_id) \
        VALUES ($1, $2, $3, 'Example app', 'https://engine.example.com/mcp', '{}', '{}', \
            now() - interval '1 day', $4, now(), $4, $4, $5)",
    )
    .bind(bot)
    .bind(device)
    .bind(client)
    .bind(vec![7_u8; 32])
    .bind(session)
    .execute(&db.pool)
    .await
    .expect("legacy connection without persistent mark");
}

#[tokio::test]
async fn every_read_rechecks_origin_target_and_archive_ancestors() {
    let db = Database::create().await;
    let device = db.pair().await;
    let (bot, _) = db.chat(device, "Atlas").await;
    let (source_bot, _) = db.chat(device, "Source").await;
    let origin: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
         VALUES ($1, false, 'Origin') RETURNING id",
    )
    .bind(bot)
    .fetch_one(&db.pool)
    .await
    .expect("non-primary origin");
    let target: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id, is_primary, title) \
         VALUES ($1, false, 'Source') RETURNING id",
    )
    .bind(source_bot)
    .fetch_one(&db.pool)
    .await
    .expect("non-primary source");
    append(&db, device, source_bot, target, "user", "source words").await;
    let parent: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.chat_folders (title, archived) VALUES ('Archive', true) RETURNING id",
    )
    .fetch_one(&db.pool)
    .await
    .expect("parent folder");
    let child: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.chat_folders (title, parent_id) VALUES ('Child', $1) RETURNING id",
    )
    .bind(parent)
    .fetch_one(&db.pool)
    .await
    .expect("child folder");
    for id in [origin, target] {
        for (archived, hidden, channel_only, connected, folder) in [
            (true, false, false, false, None),
            (false, true, false, false, None),
            (false, false, true, false, None),
            (false, false, false, true, None),
            (false, false, false, false, Some(child)),
        ] {
            sqlx::query("UPDATE croffle.sessions SET archived=$2, hidden=$3, channel_only=$4, connected_app=$5, folder_id=$6 WHERE id=$1")
                .bind(id).bind(archived).bind(hidden).bind(channel_only).bind(connected).bind(folder)
                .execute(&db.pool).await.expect("change eligibility");
            assert!(matches!(
                page(&db.pool, origin, target, None).await,
                Err(Fault::Forbidden)
            ));
            assert!(
                context(&db.pool, origin, &format!("#[{target}:picked]"))
                    .await
                    .expect("unavailable stays literal")
                    .is_empty()
            );
        }
        sqlx::query("UPDATE croffle.sessions SET archived=false, hidden=false, channel_only=false, connected_app=false, folder_id=NULL WHERE id=$1")
            .bind(id).execute(&db.pool).await.expect("restore visibility");
        assert!(
            !messages(
                &page(&db.pool, origin, target, None)
                    .await
                    .expect("visible again")
            )
            .is_empty()
        );
    }
    let foreign = db.pool.workspace("cccccccccccccccccccccccccccccccc");
    assert!(matches!(
        page(&foreign, origin, target, None).await,
        Err(Fault::Forbidden)
    ));
    assert!(matches!(
        page(&db.pool, origin, origin, None).await,
        Err(Fault::Forbidden)
    ));
    assert!(matches!(
        page(&db.pool, origin, i64::MAX, None).await,
        Err(Fault::Forbidden)
    ));
    legacy_grant(&db, device, source_bot, target).await;
    assert!(matches!(
        page(&db.pool, origin, target, None).await,
        Err(Fault::Forbidden)
    ));
    sqlx::query("DELETE FROM croffle.connect_grants WHERE session_id=$1")
        .bind(target)
        .execute(&db.pool)
        .await
        .expect("revoke");
    legacy_grant(&db, device, bot, origin).await;
    assert!(matches!(
        page(&db.pool, origin, target, None).await,
        Err(Fault::Forbidden)
    ));
    db.drop().await;
}

#[tokio::test]
async fn shared_logs_require_current_membership_and_use_only_current_post_text() {
    let db = Database::create().await;
    let device = db.pair().await;
    let (_, origin) = db.chat(device, "Atlas").await;
    let target = posts::testing::fill(&db.pool, 12).await;
    // A readable-looking stale session alone is not a membership grant.
    assert!(matches!(
        page(&db.pool, origin, target, None).await,
        Err(Fault::Forbidden)
    ));
    let me: String = sqlx::query_scalar("SELECT me FROM croffle.people_rooms")
        .fetch_one(&db.pool)
        .await
        .expect("room member");
    sqlx::query("UPDATE croffle.people_rooms SET timeline = jsonb_set(timeline, '{members}', $1)")
        .bind(json!([{"id":me,"name":"Owner"}, {"id":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb","name":"Friend"}]))
        .execute(&db.pool).await.expect("current membership");
    sqlx::query("INSERT INTO croffle.chat_events \
        (actor_id, bot_id, approval_id, session_id, kind, text, created_at_ms, room_seq, of_seq, author, post) \
        VALUES (0,0,0,$1,'post_edit','current edited words',1700000000000,13,12,$2, \
            jsonb_build_object('id', md5('edit'), 'step', 'edit'))")
        .bind(target).bind(&me).execute(&db.pool).await.expect("edit");
    sqlx::query("INSERT INTO croffle.chat_events \
        (actor_id, bot_id, approval_id, session_id, kind, text, created_at_ms, room_seq, of_seq, author, post) \
        VALUES (0,0,0,$1,'post_delete','',1700000000000,14,11,$2, \
            jsonb_build_object('id', md5('delete'), 'step', 'delete'))")
        .bind(target).bind(&me).execute(&db.pool).await.expect("delete");
    sqlx::query(
        "UPDATE croffle.event_records SET deleted_by=14 WHERE session_id=$1 AND room_seq=11",
    )
    .bind(target)
    .execute(&db.pool)
    .await
    .expect("mark deletion");
    sqlx::query("UPDATE croffle.chat_sessions SET title='Guessed displayed opening' WHERE id=$1")
        .bind(target)
        .execute(&db.pool)
        .await
        .expect("stale displayed title");
    sqlx::query("UPDATE croffle.people_rooms SET timeline=jsonb_set(timeline, '{title}', '\"Current room metadata\"')")
        .execute(&db.pool).await.expect("current metadata title");
    let result = page(&db.pool, origin, target, None)
        .await
        .expect("read shared log");
    let first = &messages(&result)[0];
    assert_eq!(first["text"], "current edited words");
    assert_eq!(first["origin"]["date"], "2023-11-14");
    assert_eq!(first["source"], "other_shared_chat");
    assert_eq!(first["origin"]["title"], "Current room metadata");
    assert_eq!(first["author"], me);
    assert_eq!(messages(&result).len(), PAGE_MESSAGES);
    assert!(!result.to_string().contains("Post number 12"));
    assert!(!result.to_string().contains("Post number 11"));
    // Membership departure must revoke access even before the replica has
    // archived the corresponding chat session.
    sqlx::query("UPDATE croffle.people_rooms SET timeline=jsonb_set(timeline, '{members,0,left_after}', '14')")
        .execute(&db.pool).await.expect("departure");
    assert!(matches!(
        page(&db.pool, origin, target, None).await,
        Err(Fault::Forbidden)
    ));
    sqlx::query("UPDATE croffle.people_rooms SET timeline=timeline #- '{members,0,left_after}'")
        .execute(&db.pool)
        .await
        .expect("restore membership");
    assert_eq!(
        messages(
            &page(&db.pool, origin, target, None)
                .await
                .expect("membership restored")
        )[0]["text"],
        "current edited words"
    );
    // The room document knows a newer edit/deletion before log replication.
    // Do not quote any potentially superseded data during that interval.
    let pending: Vec<_> = (0..15)
        .map(|n| {
            json!({
                "id":format!("{n:032x}"), "author":me, "kind":"message",
                "via_bot":false, "text":"new room data"
            })
        })
        .collect();
    sqlx::query(
        "UPDATE croffle.people_rooms \
         SET timeline=jsonb_set(timeline, '{messages}', $1), \
             sent_at=array_fill(0::bigint, ARRAY[jsonb_array_length($1::jsonb)])",
    )
    .bind(json!(pending))
    .execute(&db.pool)
    .await
    .expect("replica behind document");
    assert!(matches!(
        page(&db.pool, origin, target, None).await,
        Err(Fault::Forbidden)
    ));
    db.drop().await;
}

#[tokio::test]
async fn private_groups_are_sources_but_only_form_bot_identities_expand_there() {
    let db = Database::create().await;
    let device = db.pair().await;
    let (bot, origin) = db.chat(device, "Atlas").await;
    let (other, target) = db.chat(device, "Sage").await;
    let group: i64 = sqlx::query_scalar(
        "INSERT INTO croffle.sessions (bot_id,members,title,is_primary) \
         VALUES ($1,$2,'Team',false) RETURNING id",
    )
    .bind(bot)
    .bind(vec![bot, other])
    .fetch_one(&db.pool)
    .await
    .expect("group");
    append(&db, device, other, group, "user", "group source").await;
    assert_eq!(
        messages(
            &page(&db.pool, origin, group, None)
                .await
                .expect("group source")
        )[0]["text"],
        "group source"
    );
    let answer = format!("비교@Sage, #[{target}:picked]");
    assert!(
        room::references(&db.pool, group, &answer)
            .await
            .expect("ordinary group")
            .is_empty()
    );
    let resolved = room::answer_references(&db.pool, group, &answer)
        .await
        .expect("form identities");
    assert!(resolved.contains(&format!("\"bot_id\":{other}")));
    assert!(!resolved.contains(provenance::BEGIN));
    let command_like = room::answer_references(&db.pool, group, "/run @all review")
        .await
        .expect("form prose");
    assert!(command_like.contains(&format!("\"bot_id\":{bot}")));
    assert!(command_like.contains(&format!("\"bot_id\":{other}")));
    assert!(matches!(
        page(&db.pool, group, target, None).await,
        Err(Fault::Forbidden)
    ));
    sqlx::query("UPDATE croffle.sessions SET peer_bot=$2 WHERE id=$1")
        .bind(origin)
        .bind(other)
        .execute(&db.pool)
        .await
        .expect("worker session");
    assert!(
        room::answer_references(&db.pool, origin, &answer)
            .await
            .expect("no worker references")
            .is_empty()
    );
    db.drop().await;
}
