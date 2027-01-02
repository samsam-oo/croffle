use super::*;

mod background;

fn release() -> super::super::releases::Release {
    let binary = "croffle-node-1.0.6-linux-x86_64";
    serde_json::from_value(json!({"tag_name":"v1.0.6","draft":false,"prerelease":false,
        "assets":[{"name":binary,"state":"uploaded","size":100,"browser_download_url":format!("https://github.com/samsam-oo/croffle/releases/download/v1.0.6/{binary}")},
        {"name":format!("{binary}.sha256"),"state":"uploaded","size":100,"browser_download_url":format!("https://github.com/samsam-oo/croffle/releases/download/v1.0.6/{binary}.sha256")}] })).expect("release")
}

fn status(version: &str, state: &str, busy: bool) -> String {
    json!({"version":version,"platform":"linux-x86_64","daemon":true,"can_update":true,
        "busy":busy,"state":state,"target":"","error":""})
    .to_string()
}

fn request(force: bool) -> Start {
    Start {
        version: "1.0.6".into(),
        force,
    }
}

#[tokio::test]
async fn node_update_dispatch_is_dedicated_and_reserves_admission_until_result() {
    let hub = Hub::default();
    let (frames, mut incoming) = mpsc::channel(4);
    let attached = hub.attach(7, ALL, ALL, frames);
    hub.update_status(7, attached.conn, &status("1.0.5", "idle", false))
        .expect("status");
    let release = release();
    assert!(hub.update_view(7, Some(&release), String::new()).available);
    hub.start_update(7, request(false), &release, false)
        .expect("accepted");
    assert_eq!(
        hub.table().admit_work(7, attached.conn),
        Err(Fault::Conflict)
    );
    let frame = incoming.recv().await.expect("update frame");
    assert_eq!(frame.kind, "update");
    assert_eq!(frame.id, 0);
    assert!(frame.data.is_empty());
    assert_eq!(
        serde_json::from_str::<Value>(&frame.text).expect("JSON"),
        json!({"version":"1.0.6","force":false})
    );
    assert_eq!(
        hub.start_update(7, request(false), &release, false),
        Err(Fault::Conflict)
    );
    hub.update_status(7, attached.conn, &status("1.0.5", "verifying", false))
        .expect("verifying");
    assert_eq!(
        hub.update_view(7, Some(&release), String::new())
            .status
            .state,
        "verifying"
    );
    hub.update_status(7, attached.conn, &status("1.0.6", "idle", false))
        .expect("new version");
    let done = hub.update_view(7, Some(&release), String::new());
    assert_eq!(done.status.state, "done");
    assert_eq!(done.status.target, "1.0.6");
    assert!(!done.available);
    assert_eq!(hub.table().admit_work(7, attached.conn), Ok(()));
}

#[tokio::test]
async fn node_update_status_is_news_only_when_it_changed() {
    let hub = Hub::default();
    let (frames, _incoming) = mpsc::channel(4);
    let attached = hub.attach(7, ALL, ALL, frames);
    let news = |state, busy| hub.update_status(7, attached.conn, &status("1.0.5", state, busy));
    assert_eq!(news("idle", false), Ok(true));
    assert_eq!(news("idle", false), Ok(false));
    assert_eq!(news("idle", true), Ok(true));
    assert_eq!(news("idle", true), Ok(false));
    assert_eq!(news("failed", true), Ok(true));
}

#[tokio::test]
async fn node_update_busy_force_reconnect_rollback_and_timeout_are_distinct() {
    let hub = Hub::default();
    let (frames, mut incoming) = mpsc::channel(8);
    let attached = hub.attach(7, ALL, ALL, frames);
    hub.update_status(7, attached.conn, &status("1.0.5", "busy", true))
        .expect("busy");
    let release = release();
    assert_eq!(
        hub.start_update(7, request(false), &release, false),
        Err(Fault::Conflict)
    );
    hub.start_update(7, request(true), &release, true)
        .expect("explicit force");
    assert!(
        serde_json::from_str::<Value>(&incoming.recv().await.expect("update").text).expect("JSON")
            ["force"]
            .as_bool()
            .expect("boolean")
    );
    drop(attached);
    let offline = hub.update_view(7, Some(&release), String::new());
    assert!(!offline.online);
    assert_eq!(offline.status.state, "downloading");
    let (frames, _incoming) = mpsc::channel(4);
    let reconnected = hub.attach(7, ALL, ALL, frames);
    hub.update_status(7, reconnected.conn, &status("1.0.5", "idle", false))
        .expect("old reconnect");
    assert_eq!(
        hub.update_view(7, Some(&release), String::new())
            .status
            .state,
        "restarting"
    );
    let mut rollback: Value =
        serde_json::from_str(&status("1.0.5", "failed", false)).expect("status");
    rollback["target"] = json!("1.0.6");
    rollback["error"] = json!("new process failed; rolled back");
    hub.update_status(7, reconnected.conn, &rollback.to_string())
        .expect("rollback");
    let failed = hub.update_view(7, Some(&release), String::new());
    assert_eq!(failed.status.state, "failed");
    assert_eq!(failed.status.version, "1.0.5");
    assert!(failed.available);
    assert_eq!(hub.table().admit_work(7, reconnected.conn), Ok(()));
    hub.start_update(7, request(false), &release, false)
        .expect("retry");
    hub.table().updates.get_mut(&7).expect("tracked").pending =
        Some(("1.0.6".into(), Instant::now() - RECONNECT_LIMIT));
    let expired = hub.update_view(7, Some(&release), String::new());
    assert_eq!(expired.status.state, "failed");
    assert!(expired.status.error.contains("unknown"));
}

#[tokio::test]
async fn node_update_rejects_unknown_status_stale_links_downgrades_and_database_busy() {
    let hub = Hub::default();
    let (frames, mut incoming) = mpsc::channel(8);
    let attached = hub.attach(7, ALL, ALL, frames);
    assert!(!hub.update_capable(7));
    assert!(!hub.update_reported(7));
    assert_eq!(
        hub.update_status(7, attached.conn, r#"{"version":"1.0.5"}"#),
        Err(Fault::Invalid)
    );
    hub.update_status(7, attached.conn, &status("1.0.5", "idle", false))
        .expect("status");
    assert_eq!(
        hub.update_status(7, attached.conn + 1, &status("1.0.6", "done", false)),
        Err(Fault::Forbidden)
    );
    assert_eq!(
        hub.start_update(7, request(false), &release(), true),
        Err(Fault::Conflict)
    );
    assert_eq!(
        hub.start_update(
            7,
            Start {
                version: "1.0.4".into(),
                force: true
            },
            &release(),
            false
        ),
        Err(Fault::Conflict)
    );
    let stale = hub.update_view(7, Some(&release()), "release_unavailable".into());
    assert!(!stale.available);
    assert!(incoming.try_recv().is_err());
}

#[tokio::test]
async fn node_update_tells_a_foreground_node_of_a_release_it_cannot_install() {
    let hub = Hub::default();
    let (frames, mut incoming) = mpsc::channel(4);
    let attached = hub.attach(7, ALL, ALL, frames);
    let mut foreground: Value =
        serde_json::from_str(&status("1.0.5", "idle", false)).expect("status");
    foreground["daemon"] = json!(false);
    foreground["can_update"] = json!(false);
    hub.update_status(7, attached.conn, &foreground.to_string())
        .expect("status");
    assert!(hub.update_reported(7));
    assert!(!hub.update_capable(7));
    let view = hub.update_view(7, Some(&release()), String::new());
    assert_eq!(view.latest_version, "1.0.6");
    assert!(!view.available);
    assert_eq!(
        hub.start_update(7, request(true), &release(), false),
        Err(Fault::Conflict)
    );
    assert!(incoming.try_recv().is_err());
}

#[tokio::test]
async fn node_update_stored_acp_including_waiting_approval_is_busy() {
    let database = croffle_engine_core::testing::Database::create().await;
    assert!(!stored_busy(&database.pool, 7).await.expect("initial busy"));
    sqlx::query("INSERT INTO croffle.acp_sessions (bot_id,chat_id,turn,device_id,node_id,worker_key,title,folder,task,manual,state) VALUES (1,1,1,1,7,'test-worker','Test','/tmp','test',false,'approval')")
        .execute(&database.pool).await.expect("waiting ACP");
    assert!(
        stored_busy(&database.pool, 7)
            .await
            .expect("waiting is busy")
    );
    assert!(!stored_busy(&database.pool, 8).await.expect("other node"));
    sqlx::query("UPDATE croffle.acp_sessions SET state='done',ended_at=now() WHERE node_id=7")
        .execute(&database.pool)
        .await
        .expect("finish ACP");
    assert!(!stored_busy(&database.pool, 7).await.expect("finished"));
    database.drop().await;
}
