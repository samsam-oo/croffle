use axum::http::Method;
use serde_json::json;

use super::*;
use crate::ingress::IngressPolicy;

fn origin(mut headers: HeaderMap) -> Origin {
    let client = IngressPolicy::default()
        .admit(
            "127.0.0.1".parse().expect("loopback"),
            &Method::GET,
            &Uri::from_static("/rpc"),
            &mut headers,
        )
        .expect("admitted local client");
    Origin {
        headers,
        client,
        rooms: false.into(),
    }
}

fn invocation(method: RpcMethod) -> RpcInvoke {
    RpcInvoke {
        method: method.into(),
        ..RpcInvoke::default()
    }
}

#[test]
fn private_reactions_use_body_ids_without_transport_metadata_or_refresh_storms() {
    let body = br#"{"session_id":7,"cursor":300,"emoji":"ok","on":true}"#;
    let meta = RpcInvoke {
        size: body.len() as u32,
        ..invocation(RpcMethod::ChatReact)
    };
    assert_eq!(validate(RpcMethod::ChatReact, &meta, body.len()), Ok(()));
    assert!(!read_only(RpcMethod::ChatReact));
    assert!(!changes(RpcMethod::ChatReact, body));
    for invalid in [
        RpcInvoke {
            target: 7,
            ..meta.clone()
        },
        RpcInvoke {
            index: 1,
            ..meta.clone()
        },
        RpcInvoke {
            scopes: 1,
            ..meta.clone()
        },
        RpcInvoke {
            etag: "tag".to_owned(),
            ..meta.clone()
        },
        RpcInvoke {
            mime: "image/png".to_owned(),
            ..meta.clone()
        },
        RpcInvoke {
            port: 4000,
            ..meta.clone()
        },
        RpcInvoke {
            cookie: "flow=binding".to_owned(),
            ..meta.clone()
        },
    ] {
        assert_eq!(
            validate(RpcMethod::ChatReact, &invalid, body.len()),
            Err(Fault::Invalid)
        );
    }
}

#[test]
fn targets_and_image_indices_cannot_be_ignored_or_narrowed() {
    let mut create = invocation(RpcMethod::BotCreate);
    create.target = 7;
    assert_eq!(
        validate(RpcMethod::BotCreate, &create, 0),
        Err(Fault::Invalid)
    );

    let mut image = invocation(RpcMethod::ImageDownload);
    for target in [0, -1, i64::MIN] {
        image.target = target;
        assert_eq!(
            validate(RpcMethod::ImageDownload, &image, 0),
            Err(Fault::Invalid)
        );
    }
    image.target = i64::MAX;
    for index in [images::MAX_IMAGES as u32, 65536, u32::MAX] {
        image.index = index;
        assert_eq!(
            validate(RpcMethod::ImageDownload, &image, 0),
            Err(Fault::Invalid)
        );
    }
    image.index = 0;
    assert_eq!(validate(RpcMethod::ImageDownload, &image, 0), Ok(()));
}

#[test]
fn unrelated_metadata_and_unexpected_arguments_are_invalid() {
    for meta in [
        RpcInvoke {
            index: 1,
            ..invocation(RpcMethod::BotsList)
        },
        RpcInvoke {
            scopes: 1,
            ..invocation(RpcMethod::BotsList)
        },
        RpcInvoke {
            port: 4000,
            ..invocation(RpcMethod::BotsList)
        },
        RpcInvoke {
            cookie: "flow=value".into(),
            ..invocation(RpcMethod::BotsList)
        },
        RpcInvoke {
            mime: "image/png".into(),
            ..invocation(RpcMethod::BotsList)
        },
        RpcInvoke {
            etag: "tag".into(),
            ..invocation(RpcMethod::BotsList)
        },
        RpcInvoke {
            size: 1,
            ..invocation(RpcMethod::BotsList)
        },
        RpcInvoke {
            data: vec![1],
            ..invocation(RpcMethod::BotsList)
        },
    ] {
        assert_eq!(validate(RpcMethod::BotsList, &meta, 0), Err(Fault::Invalid));
    }
    let meta = RpcInvoke {
        size: 1,
        ..invocation(RpcMethod::BotsList)
    };
    assert_eq!(validate(RpcMethod::BotsList, &meta, 1), Err(Fault::Invalid));
    let scopes = RpcInvoke {
        scopes: 32,
        ..invocation(RpcMethod::NodesList)
    };
    assert_eq!(
        validate(RpcMethod::NodesList, &scopes, 0),
        Err(Fault::Invalid)
    );
    assert_eq!(
        validate(RpcMethod::Unspecified, &RpcInvoke::default(), 0),
        Err(Fault::Invalid)
    );
}

#[test]
fn scopes_of_installed_desktop_apps_are_accepted_and_dropped() {
    let origin = origin(HeaderMap::new());
    for (method, target) in [
        (RpcMethod::LinkedNodeGet, 0),
        (RpcMethod::LinkedNodeInvite, 0),
        (RpcMethod::BotsList, 0),
        (RpcMethod::DeviceRevoke, 7),
    ] {
        let sent = |scopes| RpcInvoke {
            target,
            scopes,
            ..invocation(method)
        };
        assert_eq!(validate(method, &sent(31), 0), Ok(()), "{method:?}");
        let adapted = headers(&origin, method, &sent(31)).expect("headers");
        assert!(!adapted.contains_key(nodes::SCOPES_HEADER), "{method:?}");
        for scopes in [1, 30, 32, 63, u32::MAX] {
            let refused = validate(method, &sent(scopes), 0);
            assert_eq!(refused, Err(Fault::Invalid), "{method:?} {scopes}");
        }
    }
    // The app never calls these.
    for method in [
        RpcMethod::NodeInvite,
        RpcMethod::DevicesList,
        RpcMethod::BotCreate,
    ] {
        let meta = RpcInvoke {
            scopes: 31,
            ..invocation(method)
        };
        assert_eq!(validate(method, &meta, 0), Err(Fault::Invalid));
    }
}

#[test]
fn existing_conditional_reads_preserve_their_validators() {
    let origin = origin(HeaderMap::new());
    for method in [
        RpcMethod::AccountsGet,
        RpcMethod::SocialGet,
        RpcMethod::PeopleGet,
        RpcMethod::UsageGet,
        RpcMethod::InboxGet,
    ] {
        let meta = RpcInvoke {
            etag: "W/\"example\"".into(),
            ..invocation(method)
        };
        assert_eq!(validate(method, &meta, 0), Ok(()));
        let adapted = headers(&origin, method, &meta).expect("conditional read");
        assert_eq!(adapted[header::IF_NONE_MATCH], meta.etag);
    }
}

#[test]
fn native_ports_apply_only_to_starts_and_approvals() {
    let mut meta = invocation(RpcMethod::Manage);
    meta.port = 4000;
    assert_eq!(
        validate_arguments(RpcMethod::Manage, &meta, br#"{"action":"review"}"#),
        Err(Fault::Invalid)
    );
    assert_eq!(
        validate_arguments(RpcMethod::Manage, &meta, br#"{"action":"complete"}"#),
        Err(Fault::Invalid)
    );
    assert_eq!(
        validate_arguments(RpcMethod::Manage, &meta, br#"{"action":"approve"}"#),
        Ok(())
    );
    assert_eq!(
        validate_arguments(RpcMethod::McpOauthChange, &meta, br#"{"op":"disconnect"}"#),
        Err(Fault::Invalid)
    );
    assert_eq!(
        validate_arguments(RpcMethod::McpOauthChange, &meta, br#"{"op":"start"}"#),
        Ok(())
    );
    let mut complete = invocation(RpcMethod::McpOauthNativeComplete);
    assert_eq!(
        validate(RpcMethod::McpOauthNativeComplete, &complete, 0),
        Err(Fault::Invalid)
    );
    complete.port = 4000;
    // The domain, not structural validation, refuses an absent flow binding.
    assert_eq!(
        validate(RpcMethod::McpOauthNativeComplete, &complete, 0),
        Ok(())
    );
    complete.cookie = "flow=value".into();
    for port in [1, 1023, 65536, u32::MAX] {
        complete.port = port;
        assert_eq!(
            validate(RpcMethod::McpOauthNativeComplete, &complete, 0),
            Err(Fault::Invalid)
        );
    }
}

#[test]
fn browser_headers_never_enable_native_cookie_or_port_metadata() {
    for marker in [
        header::ORIGIN,
        header::HeaderName::from_static("sec-fetch-site"),
    ] {
        let mut handshake = HeaderMap::new();
        handshake.insert(
            marker,
            HeaderValue::from_static("https://engine.example.com"),
        );
        let origin = origin(handshake);
        for meta in [
            RpcInvoke {
                port: 4000,
                ..invocation(RpcMethod::Manage)
            },
            RpcInvoke {
                cookie: "flow=value".into(),
                ..invocation(RpcMethod::McpOauthNativeComplete)
            },
        ] {
            assert_eq!(
                headers(&origin, RpcMethod::Manage, &meta),
                Err(Fault::Forbidden)
            );
        }
    }
}

#[test]
fn only_the_upgrade_browser_binding_survives_context_adaptation() {
    let mut handshake = HeaderMap::new();
    handshake.insert(header::HOST, HeaderValue::from_static("engine.example.com"));
    handshake.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://engine.example.com"),
    );
    handshake.insert(
        header::COOKIE,
        HeaderValue::from_static("browser_binding=example"),
    );
    handshake.insert(
        "x-croffle-rpc-oauth-binding",
        HeaderValue::from_static("browser_binding"),
    );
    handshake.insert(mcp::oauth::PORT_HEADER, HeaderValue::from_static("4000"));
    handshake.insert(
        header::AUTHORIZATION,
        HeaderValue::from_static("Bearer example"),
    );
    let origin = origin(handshake);
    let adapted =
        headers(&origin, RpcMethod::Manage, &invocation(RpcMethod::Manage)).expect("context");
    assert_eq!(adapted[header::COOKIE], "browser_binding=example");
    assert_eq!(adapted["x-croffle-rpc-oauth-binding"], "browser_binding");
    assert!(!adapted.contains_key(mcp::oauth::PORT_HEADER));
    assert!(!adapted.contains_key(header::AUTHORIZATION));
}

#[test]
fn native_callback_uses_one_metadata_cookie_not_handshake_cookies() {
    let mut handshake = HeaderMap::new();
    handshake.insert(
        header::COOKIE,
        HeaderValue::from_static("unrelated=example"),
    );
    handshake.insert(mcp::oauth::PORT_HEADER, HeaderValue::from_static("5000"));
    let origin = origin(handshake);
    let meta = RpcInvoke {
        port: 4000,
        cookie: "croffle_mcp_oauth_example=example_binding".into(),
        ..invocation(RpcMethod::McpOauthNativeComplete)
    };
    let adapted =
        headers(&origin, RpcMethod::McpOauthNativeComplete, &meta).expect("native context");
    assert_eq!(adapted[header::COOKIE], meta.cookie);
    assert_eq!(adapted[mcp::oauth::PORT_HEADER], "4000");
    for cookie in [
        "flow=value; other=example",
        "flow=value\r\nHost: example.com",
        "flow=",
        "=value",
    ] {
        let meta = RpcInvoke {
            cookie: cookie.into(),
            ..meta.clone()
        };
        assert_eq!(
            headers(&origin, RpcMethod::McpOauthNativeComplete, &meta),
            Err(Fault::Invalid)
        );
    }
}

#[test]
fn query_values_cannot_add_fields_paths_or_verbs() {
    for body in [
        json!({"path": "/api/vault"}),
        json!({"method": "POST"}),
        json!({"session_id": 7}),
        json!({"session_id": null}),
        json!({"session_id": ["7"]}),
    ] {
        assert_eq!(
            query(
                RpcMethod::JobsList,
                &serde_json::to_vec(&body).expect("JSON")
            ),
            Err(Fault::Invalid)
        );
    }
    let uri = query(
        RpcMethod::JobsList,
        br#"{"session_id":"7&path=/api/vault?op=unlock"}"#,
    )
    .expect("escaped value");
    assert_eq!(uri.path(), "/");
    let pairs: Vec<_> =
        url::form_urlencoded::parse(uri.query().expect("query").as_bytes()).collect();
    assert_eq!(
        pairs,
        [("session_id".into(), "7&path=/api/vault?op=unlock".into())]
    );
    let uri = query(
        RpcMethod::BotWaitReply,
        br#"{"session_id":"9223372036854775807","offset":"18446744073709551615"}"#,
    )
    .expect("exact strings");
    assert!(uri.query().expect("query").contains("18446744073709551615"));
}

#[test]
fn refresh_queries_do_not_invalidate_themselves() {
    for (method, body) in [
        (RpcMethod::BotProfile, br#"{"op":"get"}"#.as_slice()),
        (RpcMethod::BotProfile, br#"{"op":"proxy"}"#.as_slice()),
        (RpcMethod::Skills, br#"{"op":"history"}"#.as_slice()),
        (RpcMethod::Documents, br#"{"op":"read"}"#.as_slice()),
        (RpcMethod::SchedulesChange, br#"{"op":"runs"}"#.as_slice()),
        (RpcMethod::Manage, br#"{"action":"review"}"#.as_slice()),
        (RpcMethod::ConnectedApps, br#"{"op":"get"}"#.as_slice()),
        (RpcMethod::ChannelsChange, br#"{"op":"test"}"#.as_slice()),
        (
            RpcMethod::ChatTreeChange,
            br#"{"op":"fold","id":1,"closed":true}"#.as_slice(),
        ),
    ] {
        assert!(!changes(method, body));
    }
    assert!(changes(RpcMethod::BotProfile, br#"{"op":"save_proxy"}"#));
    assert!(changes(RpcMethod::Skills, br#"{"op":"visibility"}"#));
    assert!(changes(
        RpcMethod::ChatTreeChange,
        br#"{"op":"pin","id":1,"pinned":true}"#
    ));
    assert!(changes(RpcMethod::Skills, br#"{"op":"batch"}"#));
    assert!(changes(RpcMethod::Manage, br#"{"action":"approve"}"#));
}

#[tokio::test]
async fn node_files_are_lossless_and_structured_refusals_keep_status_and_integers() {
    let mut response = Response::new(Body::from(b"a\0b\r\n".as_slice()));
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/octet-stream"),
    );
    let result = reply(response, RpcMethod::NodeBotImport, false)
        .await
        .expect("binary reply");
    assert_eq!(result.mime, "application/octet-stream");
    assert_eq!(result.data, b"a\0b\r\n");

    let response = http::json(
        StatusCode::CONFLICT,
        r#"{"error":"confirmation_required","cursor":9223372036854775807,"count":18446744073709551615}"#,
    );
    let result = reply(response, RpcMethod::ImageDownload, false)
        .await
        .expect("structured refusal");
    assert_eq!(result.status, 409);
    assert!(result.mime.is_empty());
    let decoded = croffle_proto::decode_value(&result.data).expect("domain value");
    let value: Value = serde_json::from_slice(&decoded).expect("JSON");
    assert_eq!(value["cursor"].as_i64(), Some(i64::MAX));
    assert_eq!(value["count"].as_u64(), Some(u64::MAX));
    assert_eq!(value["error"], "confirmation_required");
}

#[tokio::test]
async fn conditional_replies_remain_empty_and_browser_replies_never_expose_cookies() {
    let mut response = Response::new(Body::empty());
    *response.status_mut() = StatusCode::NOT_MODIFIED;
    response
        .headers_mut()
        .insert(header::ETAG, HeaderValue::from_static("W/\"example\""));
    let result = reply(response, RpcMethod::InboxGet, true)
        .await
        .expect("unchanged reply");
    assert_eq!(result.status, 304);
    assert_eq!(result.etag, "W/\"example\"");
    assert!(result.data.is_empty());
    assert_eq!(result.size, 0);

    for is_browser in [true, false] {
        let mut response = http::json(StatusCode::OK, r#"{"url":"https://auth.example.com"}"#);
        response.headers_mut().insert(
            header::SET_COOKIE,
            HeaderValue::from_static("flow=example; HttpOnly; SameSite=Lax"),
        );
        let result = reply(response, RpcMethod::McpOauthChange, is_browser)
            .await
            .expect("OAuth reply");
        assert_eq!(result.cookie.is_empty(), is_browser);
    }
}
