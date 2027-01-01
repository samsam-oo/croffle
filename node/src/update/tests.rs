use super::*;
use serde_json::Value;

fn writable() -> Runtime {
    let runtime = Runtime::new(false);
    runtime.status().can_update = true;
    runtime
}

#[test]
fn update_frames_reject_task_ids_payloads_and_oversized_statuses() {
    for kind in ["update", "update_status"] {
        let frame = Frame {
            kind: kind.to_owned(),
            text: "{}".to_owned(),
            ..Frame::default()
        };
        let encoded = crate::wire::encode(&frame).expect("bounded update frame");
        assert_eq!(crate::wire::decode(&encoded).expect("round trip"), frame);
        for invalid in [
            Frame {
                id: 1,
                ..frame.clone()
            },
            Frame {
                data: vec![1],
                ..frame.clone()
            },
            Frame {
                scopes: crate::wire::SHELL,
                ..frame.clone()
            },
            Frame {
                hostname: "node".to_owned(),
                ..frame.clone()
            },
            Frame {
                text: String::new(),
                ..frame.clone()
            },
            Frame {
                text: "x".repeat(4097),
                ..frame.clone()
            },
        ] {
            assert!(crate::wire::encode(&invalid).is_err(), "{kind}");
        }
    }
}

#[test]
fn update_requires_explicit_force_and_never_allows_a_downgrade() {
    let runtime = writable();
    let mut request = Request {
        version: "999999999.0.0".to_owned(),
        force: false,
    };
    assert_eq!(
        runtime
            .admit(&request, true)
            .expect_err("busy without force"),
        "node is busy; explicit force is required"
    );
    request.force = true;
    runtime.admit(&request, true).expect("explicit force");
    assert_eq!(runtime.status().state, "downloading");
    request.version = crate::release::version().to_owned();
    assert!(
        runtime.admit(&request, false).is_err(),
        "force cannot reinstall or downgrade"
    );
    assert!(
        Runtime::new(false)
            .admit(
                &Request {
                    version: "999999999.0.0".to_owned(),
                    force: true
                },
                false
            )
            .is_err()
    );
}

#[tokio::test]
async fn update_status_has_stable_fields_and_interrupted_download_is_not_replayed() {
    let runtime = Runtime::new(false);
    let (tx, mut rx) = mpsc::channel(4);
    runtime.announce(&tx, true);
    let frame = rx.recv().await.expect("status");
    assert_eq!(frame.kind, "update_status");
    assert_eq!(frame.id, 0);
    let status: Value = serde_json::from_str(&frame.text).expect("status JSON");
    assert_eq!(
        status,
        serde_json::json!({
            "version": crate::release::version(), "platform": crate::release::platform(),
            "daemon": false, "can_update": false, "busy": true,
            "state": "busy", "target": "", "error": "",
        })
    );
    crate::wire::encode(&frame).expect("valid update wire frame");
    runtime.set("downloading", "999999999.0.0", "");
    runtime.interrupted();
    runtime.announce(&tx, false);
    let status: Value =
        serde_json::from_str(&rx.recv().await.expect("failure").text).expect("JSON");
    assert_eq!(status["state"], "failed");
    assert_eq!(status["target"], "999999999.0.0");
    assert!(
        status["error"]
            .as_str()
            .expect("error")
            .contains("disconnected")
    );
}

#[test]
fn verified_candidate_abandoned_before_supervisor_handoff_is_removed_for_retry() {
    let directory = tempfile::tempdir().expect("staging directory");
    let path = directory.path().join("verified-candidate");
    std::fs::write(&path, b"verified executable").expect("candidate");
    drop(Prepared {
        path: path.clone(),
        transferred: false,
    });
    assert!(
        !path.exists(),
        "a disconnected session must not strand its verified candidate"
    );
}

#[test]
fn update_command_rejects_missing_force_and_arbitrary_urls() {
    for invalid in [
        r#"{"version":"1.0.6"}"#,
        r#"{"version":"1.0.6","force":null}"#,
        r#"{"version":"1.0.6","force":false,"url":"https://example.com/node"}"#,
        r#"{"version":"1.0.6","version":"1.0.7","force":false}"#,
    ] {
        assert!(
            serde_json::from_str::<Request>(invalid).is_err(),
            "{invalid}"
        );
    }
    let runtime = writable();
    assert!(
        runtime
            .admit(
                &Request {
                    version: "https://example.com/node".to_owned(),
                    force: true
                },
                false
            )
            .is_err()
    );
}

#[cfg(unix)]
#[tokio::test]
async fn background_job_remains_busy_between_link_requests_until_drained() {
    let home = tempfile::tempdir().expect("home");
    let root = crate::ops::Root::new(home.path());
    let runtime = writable();
    let request = Request {
        version: "999999999.0.0".to_owned(),
        force: false,
    };
    crate::ops::start(
        &root,
        "0123456789abcdef0123456789abcdef",
        "sleep 30",
        std::time::Duration::from_secs(60),
    )
    .await
    .expect("background job");
    assert!(crate::ops::busy(&root));
    assert!(runtime.admit(&request, crate::ops::busy(&root)).is_err());
    crate::ops::close(&root).await;
    assert!(!crate::ops::busy(&root));
    runtime
        .admit(&request, crate::ops::busy(&root))
        .expect("drained node");
}
