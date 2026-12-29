//! Invoked only on an opted-in HTTPS node link with effective MCP scope.
//! These frames never enter the tool dispatcher, relay or CLI result path.

use croffle_provider::Registry;
use tokio::sync::mpsc;

use super::Engine;
use crate::wire::{Frame, MAX_TEXT, VAULT_HEADER};

pub(super) fn negotiated(engine: &Engine, headers: &hyper::HeaderMap) -> bool {
    let mut versions = headers.get_all(VAULT_HEADER).iter();
    engine.tls() && versions.next().is_some_and(|v| v == "1") && versions.next().is_none()
}

pub(super) fn announce(registry: &Registry, tx: &mpsc::Sender<Frame>) -> bool {
    let schemas = registry.schemas().collect::<Vec<_>>();
    if schemas.is_empty() {
        return false;
    }
    let Ok(data) = serde_json::to_vec(&schemas) else {
        return false;
    };
    data.len() <= MAX_TEXT
        && tx
            .try_send(Frame {
                kind: "vault_catalog".to_owned(),
                data,
                ..Frame::default()
            })
            .is_ok()
}

pub(super) async fn resolve(registry: &Registry, data: Vec<u8>) -> Option<String> {
    registry
        .resolve_frame(data)
        .await
        .inspect_err(|failure| eprintln!("croffle node: vault reader: {}", failure.reason()))
        .ok()
}

pub(super) fn reply(id: u64, value: Option<String>) -> Frame {
    Frame {
        kind: "vault_result".to_owned(),
        id,
        data: value.unwrap_or_default().into_bytes(),
        ..Frame::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plain_link_cannot_negotiate_private_frames_even_on_loopback() {
        let plain = Engine::parse("http://localhost").expect("local");
        let tls = Engine::parse("https://engine.example.com").expect("secure");
        let mut headers = hyper::HeaderMap::new();
        assert!(!negotiated(&tls, &headers));
        headers.insert(VAULT_HEADER, hyper::header::HeaderValue::from_static("0"));
        assert!(!negotiated(&tls, &headers));
        headers.insert(VAULT_HEADER, hyper::header::HeaderValue::from_static("1"));
        assert!(!negotiated(&plain, &headers));
        assert!(negotiated(&tls, &headers));
        headers.append(VAULT_HEADER, hyper::header::HeaderValue::from_static("1"));
        assert!(!negotiated(&tls, &headers));
    }

    #[tokio::test]
    async fn no_operator_opt_in_means_no_discovery_or_execution() {
        let registry = Registry::default();
        let (tx, mut rx) = mpsc::channel(1);
        assert!(!announce(&registry, &tx));
        assert!(rx.try_recv().is_err());
        let data = br#"{"kind":"custom","config":{"token":"private"},"reference":"item"}"#;
        let frame = reply(1, resolve(&registry, data.to_vec()).await);
        assert!(frame.text.is_empty() && frame.data.is_empty());
        assert!(!format!("{:?}", reply(1, Some("private".to_owned()))).contains("private"));
    }
}
