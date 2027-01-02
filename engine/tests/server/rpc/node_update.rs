use super::*;
use crate::support::node::Node;
use croffle_engine::node_wire::{FILES, Frame, SCREEN, SHELL};
use serde_json::Value;
use v1::RpcMethod::{NodeInvite, NodeSetScopes, NodeUpdateStart, NodeUpdateStatus};

async fn paired_node(device: &Device) -> (i64, String) {
    let mut client = Client::connect(device).await;
    let invitation = client.invoke(1, NodeInvite, Some(&json!({}))).await;
    assert_eq!(invitation.status, 200);
    let paired = accounts::parsed(
        accounts::redeem(device.addr, &value(&invitation)["token"], "node").await,
        200,
    );
    client.close().await;
    assert_eq!(paired["kind"], "node");
    (
        paired["id"].as_i64().expect("node ID"),
        paired["key"].as_str().expect("node key").to_owned(),
    )
}

fn invocation(method: v1::RpcMethod, target: i64, body: Option<&Value>) -> v1::RpcInvoke {
    let data = body.map_or_else(Vec::new, |body| {
        encode_value(body.to_string().as_bytes()).expect("structured arguments")
    });
    v1::RpcInvoke {
        method: method as i32,
        target,
        size: u32::try_from(data.len()).expect("small arguments"),
        data,
        ..Default::default()
    }
}

async fn call(
    client: &mut Client,
    id: u32,
    method: v1::RpcMethod,
    target: i64,
    body: Option<&Value>,
) -> v1::RpcReply {
    client
        .send(
            id,
            CALL_MS,
            Payload::Invoke(invocation(method, target, body)),
        )
        .await;
    client.reply(id).await
}

fn unsupported(reply: &v1::RpcReply, online: bool) {
    assert_eq!(reply.status, 200);
    let status = value(reply);
    assert_eq!(status["supported"], false);
    assert_eq!(status["online"], online);
    assert_eq!(status["can_update"], false);
    assert_eq!(status["state"], "idle");
    assert_eq!(status["available"], false);
    assert_eq!(status["latest_version"], "");
    assert_eq!(status["release_error"], "");
}

#[tokio::test]
async fn node_update_owner_can_read_offline_and_legacy_nodes_without_release_discovery() {
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let (node, key) = paired_node(&owner).await;
    let mut client = Client::connect(&owner).await;
    let start = json!({"version":"99.0.0", "force":false});

    unsupported(
        &call(&mut client, 1, NodeUpdateStatus, node, None).await,
        false,
    );
    let refused = call(&mut client, 2, NodeUpdateStart, node, Some(&start)).await;
    assert_eq!(refused.status, 409);
    assert_eq!(value(&refused), json!({"error":"conflict"}));

    let grant = json!({"scopes":SHELL | FILES | SCREEN});
    assert_eq!(
        call(&mut client, 3, NodeSetScopes, node, Some(&grant))
            .await
            .status,
        200
    );
    // The legacy link authenticates normally but never advertises update_status.
    let mut link = Node::connect(owner.addr, &key).await;
    unsupported(
        &call(&mut client, 4, NodeUpdateStatus, node, None).await,
        true,
    );
    let refused = call(&mut client, 5, NodeUpdateStart, node, Some(&start)).await;
    assert_eq!(refused.status, 409);
    assert_eq!(value(&refused), json!({"error":"conflict"}));
    unsupported(
        &call(&mut client, 6, NodeUpdateStatus, node, None).await,
        true,
    );

    link.0.close(None).await.expect("close legacy node");
    client.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn node_update_admin_sees_a_foreground_node_but_cannot_force_it_to_install() {
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let admin = owner.invite("admin").await;
    owner
        .post(
            ACCOUNTS,
            &json!({"op":"role", "user":admin.user, "role":"admin"}),
        )
        .await;
    let (node, key) = paired_node(&admin).await;
    let mut client = Client::connect(&admin).await;
    let grant = json!({"scopes":SHELL | FILES | SCREEN});
    assert_eq!(
        call(&mut client, 1, NodeSetScopes, node, Some(&grant))
            .await
            .status,
        200
    );
    let mut link = Node::connect(admin.addr, &key).await;
    let mut live = Client::connect(&admin).await;
    live.send(
        1,
        CALL_MS,
        Payload::Subscribe(v1::RpcSubscribe {
            recent: true,
            ..Default::default()
        }),
    )
    .await;
    live.subscribed(1).await;
    link.send(Frame {
        kind: "update_status".into(),
        text: json!({
            "version": "1.0.5", "platform": "linux-x86_64",
            "daemon": false, "can_update": false, "busy": true,
            "state": "idle", "target": "", "error": ""
        })
        .to_string(),
        ..Default::default()
    })
    .await;
    loop {
        if let Some(Payload::Changed(change)) = live.wire_next().await.payload
            && change.methods.contains(&(NodeUpdateStatus as i32))
        {
            break;
        }
    }
    let status = value(&call(&mut client, 2, NodeUpdateStatus, node, None).await);
    assert_eq!(status["platform"], "linux-x86_64");
    assert_eq!(status["version"], "1.0.5");
    assert_eq!(status["busy"], true);
    assert_eq!(status["can_update"], false);
    // It was looked up, which no release answers here.
    assert_eq!(status["release_error"], "release_unavailable");
    assert!(
        status["manual_command"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    let start = json!({"version":"99.0.0", "force":true});
    assert_eq!(
        call(&mut client, 3, NodeUpdateStart, node, Some(&start))
            .await
            .status,
        409
    );
    live.close().await;
    link.0.close(None).await.expect("close node");
    client.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn node_update_member_cannot_read_or_start_even_for_its_own_node() {
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let member = owner.invite("member").await;
    // Pair in the member's workspace: a cross-workspace refusal alone would
    // not prove that ordinary members lack update authority.
    let (node, _) = paired_node(&member).await;
    let mut client = Client::connect(&member).await;
    for (id, method, body) in [
        (1, NodeUpdateStatus, None),
        (
            2,
            NodeUpdateStart,
            Some(json!({"version":"99.0.0", "force":false})),
        ),
    ] {
        let refused = call(&mut client, id, method, node, body.as_ref()).await;
        assert_eq!(refused.status, 403);
        assert_eq!(value(&refused), json!({"error":"forbidden"}));
    }
    client.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn node_update_rejects_device_targets_and_invalid_start_bodies() {
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let (node, _) = paired_node(&owner).await;
    let mut client = Client::connect(&owner).await;
    for (id, method, body) in [
        (1, NodeUpdateStatus, None),
        (
            2,
            NodeUpdateStart,
            Some(json!({"version":"99.0.0", "force":false})),
        ),
    ] {
        let refused = call(&mut client, id, method, owner.number, body.as_ref()).await;
        assert_eq!(refused.status, 400);
        assert_eq!(value(&refused), json!({"error":"invalid"}));
    }

    let mut id = 3;
    for body in [
        None,
        Some(json!([])),
        Some(json!({})),
        Some(json!({"version":"99.0.0"})),
        Some(json!({"force":false})),
        Some(json!({"version":99, "force":false})),
        Some(json!({"version":"99.0.0", "force":"false"})),
        Some(json!({"version":"not-a-version", "force":false})),
        Some(json!({"version":"99.0.0", "force":false, "url":"https://example.com/node"})),
    ] {
        let refused = call(&mut client, id, NodeUpdateStart, node, body.as_ref()).await;
        assert_eq!(refused.status, 400, "body: {body:?}");
        assert_eq!(value(&refused), json!({"error":"invalid"}));
        id += 1;
    }
    unsupported(
        &call(&mut client, id, NodeUpdateStatus, node, None).await,
        false,
    );
    client.close().await;
    accounts::finish(harness).await;
}

#[tokio::test]
async fn node_update_rejects_malformed_metadata_and_status_arguments() {
    let (harness, _home) = accounts::start().await;
    let owner = Device::owner(&harness).await;
    let (node, _) = paired_node(&owner).await;
    let mut client = Client::connect(&owner).await;
    let start = json!({"version":"99.0.0", "force":false});
    let mut id = 1;
    for method in [NodeUpdateStatus, NodeUpdateStart] {
        let base = invocation(method, node, (method == NodeUpdateStart).then_some(&start));
        // Negative IDs fail wire validation before domain-level checks.
        let mut malformed = Client::connect(&owner).await;
        malformed
            .unchecked(frame(
                1,
                CALL_MS,
                Payload::Invoke(v1::RpcInvoke {
                    target: -1,
                    ..base.clone()
                }),
            ))
            .await;
        malformed.terminal("invalid").await;
        for meta in [
            v1::RpcInvoke {
                target: 0,
                ..base.clone()
            },
            v1::RpcInvoke {
                index: 1,
                ..base.clone()
            },
            v1::RpcInvoke {
                scopes: SHELL,
                ..base.clone()
            },
            v1::RpcInvoke {
                etag: "unexpected".to_owned(),
                ..base.clone()
            },
            v1::RpcInvoke {
                mime: "application/json".to_owned(),
                ..base.clone()
            },
            v1::RpcInvoke {
                port: 12345,
                ..base.clone()
            },
            v1::RpcInvoke {
                cookie: "unexpected".to_owned(),
                ..base
            },
        ] {
            client.send(id, CALL_MS, Payload::Invoke(meta)).await;
            client.error(id, "invalid").await;
            id += 1;
        }
    }
    // Status is read-only: even an empty structured object is an argument.
    client
        .send(
            id,
            CALL_MS,
            Payload::Invoke(invocation(NodeUpdateStatus, node, Some(&json!({})))),
        )
        .await;
    client.error(id, "invalid").await;
    unsupported(
        &call(&mut client, id + 1, NodeUpdateStatus, node, None).await,
        false,
    );
    client.close().await;
    accounts::finish(harness).await;
}
