use super::*;

async fn status(socket: &mut Socket, expected: &str) -> Value {
    loop {
        let frame = next_frame(socket).await;
        assert_eq!(frame.kind, "update_status");
        let value: Value = serde_json::from_str(&frame.text).expect("status JSON");
        if value["state"] == expected {
            return value;
        }
    }
}

#[tokio::test]
async fn negotiated_update_reports_capabilities_and_refuses_managed_installation() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (stop, node) = start(&paths, &origin, wire::FILES).await;
    let mut socket = accept_announcing(&listener, &[wire::UPDATE_HEADER]).await;
    expect_auth(&mut socket, wire::FILES).await;
    send(&mut socket, frame("ready", 0, "", wire::FILES)).await;
    let initial = status(&mut socket, "idle").await;
    assert_eq!(initial["version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(initial["daemon"], false);
    assert_eq!(initial["can_update"], false);
    assert_eq!(initial["busy"], false);
    assert_eq!(initial["target"], "");
    assert_eq!(initial["error"], "");
    assert!(
        initial["platform"]
            .as_str()
            .is_some_and(|platform| !platform.is_empty())
    );
    send(
        &mut socket,
        frame(
            "update",
            0,
            r#"{"version":"999999999.0.0","force":true}"#,
            0,
        ),
    )
    .await;
    let refused = status(&mut socket, "failed").await;
    assert_eq!(refused["target"], "999999999.0.0");
    assert_eq!(
        refused["error"],
        "updates require a writable Linux or macOS daemon installation"
    );
    drop(stop);
    finish(socket).await;
    assert_eq!(exit_code(node).await, Some(0));
}

#[tokio::test]
async fn update_command_without_negotiation_or_before_authentication_cannot_run() {
    for negotiated in [false, true] {
        let paths = paths();
        let (listener, origin) = bind().await;
        let (stop, node) = start(&paths, &origin, wire::FILES).await;
        let mut socket = accept_announcing(
            &listener,
            if negotiated {
                &[wire::UPDATE_HEADER]
            } else {
                &[]
            },
        )
        .await;
        expect_auth(&mut socket, wire::FILES).await;
        if !negotiated {
            send(&mut socket, frame("ready", 0, "", wire::FILES)).await;
        }
        // With negotiation this is deliberately before ready; without it the
        // authenticated engine has not agreed to the update protocol at all.
        send(
            &mut socket,
            frame(
                "update",
                0,
                r#"{"version":"999999999.0.0","force":true}"#,
                0,
            ),
        )
        .await;
        finish(socket).await;
        drop(stop);
        assert_eq!(exit_code(node).await, Some(0));
    }
}

#[tokio::test]
async fn malformed_update_command_disconnects_instead_of_defaulting_force() {
    let paths = paths();
    let (listener, origin) = bind().await;
    let (stop, node) = start(&paths, &origin, wire::FILES).await;
    let mut socket = accept_announcing(&listener, &[wire::UPDATE_HEADER]).await;
    expect_auth(&mut socket, wire::FILES).await;
    send(&mut socket, frame("ready", 0, "", wire::FILES)).await;
    status(&mut socket, "idle").await;
    send(
        &mut socket,
        frame("update", 0, r#"{"version":"999999999.0.0"}"#, 0),
    )
    .await;
    finish(socket).await;
    drop(stop);
    assert_eq!(exit_code(node).await, Some(0));
}
