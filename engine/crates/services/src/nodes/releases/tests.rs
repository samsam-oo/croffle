use super::*;
use axum::http::{HeaderMap, HeaderValue};
use axum::response::IntoResponse;
use axum::routing::get;
use std::sync::atomic::{AtomicUsize, Ordering};

fn release(version: &str, platform: &str) -> Release {
    let name = format!("croffle-node-{version}-{platform}");
    serde_json::from_value(serde_json::json!({
        "tag_name":format!("v{version}"),"draft":false,"prerelease":false,
        "assets":[{"name":name,"state":"uploaded","browser_download_url":format!("{DOWNLOAD}/v{version}/{name}"),"size":100},
            {"name":format!("{name}.sha256"),"state":"uploaded","browser_download_url":format!("{DOWNLOAD}/v{version}/{name}.sha256"),"size":100}]
    })).expect("release")
}

#[test]
fn node_release_requires_stable_version_and_exact_official_platform_assets() {
    let mut release = release("1.0.6", "linux-x86_64");
    assert!(release.available("linux-x86_64"));
    assert!(!release.available("linux-aarch64"));
    assert!(!release.available("windows-x86_64"));
    release.assets[0].state = "new".into();
    assert!(!release.available("linux-x86_64"));
    release.assets[0].state = "uploaded".into();
    release.assets[0].browser_download_url = "https://example.com/untrusted".into();
    assert!(!release.available("linux-x86_64"));
    release.assets.remove(0);
    assert!(!release.available("linux-x86_64"));
    for bad in [
        "01.2.3",
        "1.2",
        "1.2.3.4",
        "v1.2.3",
        "1.2.3-rc1",
        "1.2.3+build",
        "1.2.-3",
        "1000000000.2.3",
    ] {
        assert!(number(bad).is_none(), "{bad}");
    }
    assert!(number("1.0.10") > number("1.0.9"));
}

#[tokio::test]
async fn node_release_cache_uses_ttl_conditional_requests_and_backoff_on_loopback() {
    let requests = Arc::new(AtomicUsize::new(0));
    let count = requests.clone();
    let app = axum::Router::new().route(
        "/latest",
        get(move |headers: HeaderMap| {
            let count = count.clone();
            async move {
                match count.fetch_add(1, Ordering::SeqCst) {
                    0 => (
                        StatusCode::OK,
                        [(header::ETAG, HeaderValue::from_static("\"release\""))],
                        r#"{"tag_name":"v1.0.6","draft":false,"prerelease":false,"assets":[]}"#,
                    )
                        .into_response(),
                    1 => {
                        assert_eq!(
                            headers.get(header::IF_NONE_MATCH).expect("conditional"),
                            "\"release\""
                        );
                        StatusCode::NOT_MODIFIED.into_response()
                    }
                    _ => (
                        StatusCode::TOO_MANY_REQUESTS,
                        [(header::RETRY_AFTER, "3600")],
                    )
                        .into_response(),
                }
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .expect("listen");
    let endpoint = format!("http://{}/latest", listener.local_addr().expect("address"));
    let server = tokio::spawn(crate::server::serve(
        listener,
        app,
        crate::ingress::IngressPolicy::default(),
        std::future::pending(),
    ));
    let client = Client::builder().no_proxy().build().expect("client");
    let mut cache = Cache::default();
    let (first, error) = cache.get(&client, &endpoint).await;
    assert!(error.is_empty());
    assert_eq!(first.expect("release").version(), Some("1.0.6"));
    assert!(cache.get(&client, &endpoint).await.1.is_empty());
    assert_eq!(requests.load(Ordering::SeqCst), 1);
    cache.until = Some(Instant::now());
    assert!(cache.get(&client, &endpoint).await.1.is_empty());
    assert_eq!(requests.load(Ordering::SeqCst), 2);
    cache.until = Some(Instant::now());
    assert_eq!(cache.get(&client, &endpoint).await.1, "release_unavailable");
    assert_eq!(cache.get(&client, &endpoint).await.1, "release_unavailable");
    assert_eq!(requests.load(Ordering::SeqCst), 3);
    assert!(cache.until.expect("backoff") > Instant::now() + Duration::from_secs(3500));
    server.abort();
    let _ = server.await;
}
