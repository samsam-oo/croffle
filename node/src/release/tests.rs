use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::Notify;

use super::*;

const TARGET: &str = "1.0.6";
const BINARY: &[u8] = b"verified fixture node binary";

struct Reply {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
    hang: Option<Arc<Notify>>,
}

impl Reply {
    fn body(body: impl Into<Vec<u8>>) -> Self {
        let body = body.into();
        Self {
            status: 200,
            headers: vec![("Content-Length".into(), body.len().to_string())],
            body,
            hang: None,
        }
    }
}

struct Server {
    transport: download::Transport,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}

async fn server(routes: HashMap<String, Reply>) -> Server {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("fixture listener");
    let address = listener.local_addr().expect("fixture address");
    let origin = reqwest::Url::parse(&format!("http://{address}")).expect("fixture origin");
    let task = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut request = Vec::new();
            let mut buffer = [0; 1024];
            while !request.windows(4).any(|bytes| bytes == b"\r\n\r\n") {
                let count = socket.read(&mut buffer).await.expect("fixture request");
                if count == 0 {
                    return;
                }
                request.extend_from_slice(&buffer[..count]);
                assert!(request.len() < 16 * 1024);
            }
            let request = String::from_utf8(request).expect("HTTP request");
            let path = request.split_whitespace().nth(1).expect("request path");
            let reply = routes.get(path).expect("unexpected fixture request");
            let mut headers = format!("HTTP/1.1 {} Fixture\r\nConnection: close\r\n", reply.status);
            for (name, value) in &reply.headers {
                headers.push_str(&format!("{name}: {value}\r\n"));
            }
            headers.push_str("\r\n");
            let _ = socket.write_all(headers.as_bytes()).await;
            let _ = socket.write_all(&reply.body).await;
            if let Some(notify) = &reply.hang {
                notify.notify_one();
                std::future::pending::<()>().await;
            }
        }
    });
    Server {
        transport: download::Transport::loopback(origin).expect("fixture client"),
        task,
    }
}

fn name() -> String {
    asset_name(TARGET, platform())
}
fn binary_path() -> String {
    format!("/{REPOSITORY}/releases/download/v{TARGET}/{}", name())
}
fn metadata_path() -> String {
    format!("/repos/{REPOSITORY}/releases/tags/v{TARGET}")
}
fn sum() -> String {
    "f92651aeb21208be61ad49ca8827bf3ad781b8391666a3e03eaf46a498bc1e6e".into()
}

fn metadata() -> Value {
    let name = name();
    let sums = format!("{}  {name}\n", sum());
    json!({
        "tag_name": format!("v{TARGET}"), "draft": false, "prerelease": false,
        "assets": [
            {"name":name, "state":"uploaded", "size":BINARY.len(),
             "browser_download_url":format!("https://github.com{}", binary_path()),
             "digest":format!("sha256:{}", sum())},
            {"name":format!("{name}.sha256"), "state":"uploaded", "size":sums.len(),
             "browser_download_url":format!("https://github.com{}.sha256", binary_path())}
        ]
    })
}

fn routes(metadata: &Value) -> HashMap<String, Reply> {
    HashMap::from([
        (
            metadata_path(),
            Reply::body(serde_json::to_vec(metadata).expect("metadata")),
        ),
        (binary_path(), Reply::body(BINARY)),
        (
            format!("{}.sha256", binary_path()),
            Reply::body(format!("{}  {}\n", sum(), name())),
        ),
    ])
}

#[test]
fn upgrades_are_numeric_stable_and_strictly_forward() {
    assert!(validate_upgrade("1.0.9", "1.0.10").is_ok());
    for target in [
        "1.0.5",
        "1.0.4",
        "0.9.99",
        "1.0.6-beta",
        "1.0.6+build",
        "v1.0.6",
        "01.0.6",
        "1.00.6",
        "1.0.6/other",
        "1.0",
        "1.0.6.0",
        "1.0.1000000000",
    ] {
        assert!(validate_upgrade("1.0.5", target).is_err(), "{target}");
    }
    assert!(validate_upgrade("development", "1.0.6").is_err());
}

#[tokio::test]
async fn official_artifact_pair_is_verified_and_staged_not_installed() {
    let directory = tempfile::tempdir().expect("staging directory");
    let server = server(routes(&metadata())).await;
    let verifying = std::sync::atomic::AtomicBool::new(false);
    let path = stage(TARGET, directory.path(), &server.transport, || {
        verifying.store(true, std::sync::atomic::Ordering::Relaxed);
    })
    .await
    .expect("verified artifact");
    assert!(verifying.load(std::sync::atomic::Ordering::Relaxed));
    assert_eq!(std::fs::read(&path).expect("staged binary"), BINARY);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(path)
                .expect("binary mode")
                .permissions()
                .mode()
                & 0o777,
            0o700
        );
    }
}

#[tokio::test]
async fn verifying_progress_precedes_checksum_rejection() {
    let mut routes = routes(&metadata());
    let binary = routes.get_mut(&binary_path()).expect("binary route");
    binary.body = vec![b'x'; BINARY.len()];
    let server = server(routes).await;
    let directory = tempfile::tempdir().expect("staging directory");
    let verifying = std::sync::atomic::AtomicBool::new(false);
    let error = stage(TARGET, directory.path(), &server.transport, || {
        verifying.store(true, std::sync::atomic::Ordering::Relaxed);
    })
    .await
    .expect_err("checksum failure");
    assert_eq!(error, "node artifact failed SHA-256 verification");
    assert!(
        verifying.load(std::sync::atomic::Ordering::Relaxed),
        "checksum failures must be observed in the verifying state"
    );
    assert!(!directory.path().join(name()).exists());
}

#[tokio::test]
async fn absent_duplicate_unpublished_or_foreign_assets_fail_closed() {
    let mut cases = Vec::new();
    let base = metadata();
    for (key, value) in [
        ("draft", json!(true)),
        ("prerelease", json!(true)),
        ("tag_name", json!("v1.0.7")),
    ] {
        let mut case = base.clone();
        case[key] = value;
        cases.push(case);
    }
    for (key, value) in [
        ("state", json!("new")),
        ("size", json!(0)),
        ("size", json!(MAX_BINARY + 1)),
        ("browser_download_url", json!("https://evil.example/node")),
        ("digest", json!(format!("sha256:{}", "0".repeat(64)))),
    ] {
        let mut case = base.clone();
        case["assets"][0][key] = value;
        cases.push(case);
    }
    let mut missing = base.clone();
    missing["assets"].as_array_mut().expect("assets").pop();
    cases.push(missing);
    let mut duplicate = base.clone();
    duplicate["assets"]
        .as_array_mut()
        .expect("assets")
        .push(base["assets"][0].clone());
    cases.push(duplicate);
    for case in cases {
        let directory = tempfile::tempdir().expect("staging directory");
        let server = server(routes(&case)).await;
        assert!(
            stage(TARGET, directory.path(), &server.transport, || {})
                .await
                .is_err()
        );
        assert!(!directory.path().join(name()).exists());
    }
}

#[tokio::test]
async fn corrupted_truncated_and_oversized_binary_never_remain_staged() {
    for body in [
        b"corrupted fixture node data!".as_slice(),
        b"short",
        &[b'x'; 128],
    ] {
        let mut routes = routes(&metadata());
        // No Content-Length: exercise streamed size enforcement, not just headers.
        let reply = routes.get_mut(&binary_path()).expect("binary route");
        reply.body = body.to_vec();
        reply.headers.clear();
        let directory = tempfile::tempdir().expect("staging directory");
        let server = server(routes).await;
        assert!(
            stage(TARGET, directory.path(), &server.transport, || {})
                .await
                .is_err()
        );
        assert!(!directory.path().join(name()).exists());
    }
}

#[tokio::test]
async fn oversized_checksum_encoded_partial_and_failed_responses_are_rejected() {
    for case in 0..5 {
        let mut routes = routes(&metadata());
        match case {
            0 => {
                let reply = routes
                    .get_mut(&format!("{}.sha256", binary_path()))
                    .expect("checksum route");
                reply.headers.clear();
                reply.body = vec![b'x'; MAX_CHECKSUM + 1];
            }
            1 => routes
                .get_mut(&binary_path())
                .expect("binary route")
                .headers
                .push(("Content-Encoding".into(), "gzip".into())),
            2 => routes
                .get_mut(&binary_path())
                .expect("binary route")
                .headers
                .push(("Content-Range".into(), "bytes 0-27/28".into())),
            3 => routes.get_mut(&binary_path()).expect("binary route").status = 404,
            _ => routes.get_mut(&binary_path()).expect("binary route").status = 206,
        }
        let server = server(routes).await;
        let directory = tempfile::tempdir().expect("staging directory");
        assert!(
            stage(TARGET, directory.path(), &server.transport, || {})
                .await
                .is_err()
        );
        assert!(!directory.path().join(name()).exists());
    }
}

#[tokio::test]
async fn existing_staging_file_is_not_overwritten() {
    let directory = tempfile::tempdir().expect("staging directory");
    let path = directory.path().join(name());
    std::fs::write(&path, b"existing").expect("existing binary");
    let server = server(routes(&metadata())).await;
    assert!(
        stage(TARGET, directory.path(), &server.transport, || {})
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(path).expect("original binary"), b"existing");
}

#[tokio::test]
async fn cancelled_download_removes_partial_binary() {
    let mut routes = routes(&metadata());
    let started = Arc::new(Notify::new());
    let reply = routes.get_mut(&binary_path()).expect("binary route");
    reply.body = b"partial".to_vec();
    reply.hang = Some(started.clone());
    let server = server(routes).await;
    let directory = tempfile::tempdir().expect("staging directory");
    let path = directory.path().to_path_buf();
    let task = tokio::spawn(async move { stage(TARGET, &path, &server.transport, || {}).await });
    tokio::time::timeout(Duration::from_secs(2), started.notified())
        .await
        .expect("download began");
    assert!(directory.path().join(name()).exists());
    task.abort();
    assert!(task.await.expect_err("cancelled download").is_cancelled());
    assert!(!directory.path().join(name()).exists());
}

#[test]
fn checksum_is_one_exact_named_lowercase_sha256_record() {
    for text in [
        format!("{}  other\n", sum()),
        format!("{}  {}\n\n", sum(), name()),
        format!("{}  {}\n", sum().to_uppercase(), name()),
        format!("abc  {}\n", name()),
    ] {
        assert!(checksum(text.as_bytes(), &name()).is_err());
    }
    assert_eq!(
        checksum(format!("{}  {}\n", sum(), name()).as_bytes(), &name()).expect("checksum"),
        sum()
    );
}

#[cfg(unix)]
#[test]
fn staging_directory_must_be_private_and_not_a_symlink() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let root = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()
        .expect("private fixture root");
    assert!(private_directory(root.path()).is_ok());
    let link = root.path().join("link");
    symlink(root.path(), &link).expect("fixture symlink");
    assert!(private_directory(&link).is_err());
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o755))
        .expect("public directory");
    assert!(private_directory(root.path()).is_err());
}

#[tokio::test]
async fn redirects_only_follow_github_asset_cdn_and_metadata_never_redirects() {
    for (path, location, accepted) in [
        (
            binary_path(),
            "https://release-assets.githubusercontent.com/fixture",
            true,
        ),
        (
            binary_path(),
            "http://release-assets.githubusercontent.com/fixture",
            false,
        ),
        (binary_path(), "https://evil.example/fixture", false),
        (
            metadata_path(),
            "https://release-assets.githubusercontent.com/fixture",
            false,
        ),
    ] {
        let mut routes = routes(&metadata());
        let reply = routes.get_mut(&path).expect("redirect route");
        reply.status = 302;
        reply.headers.push(("Location".into(), location.into()));
        routes.insert("/fixture".into(), Reply::body(BINARY));
        let server = server(routes).await;
        let directory = tempfile::tempdir().expect("staging directory");
        assert_eq!(
            stage(TARGET, directory.path(), &server.transport, || {})
                .await
                .is_ok(),
            accepted
        );
    }
}

#[tokio::test]
async fn small_responses_are_bounded_without_content_length() {
    let mut routes = routes(&metadata());
    let reply = routes.get_mut(&metadata_path()).expect("metadata route");
    reply.headers.clear();
    reply.body = vec![b' '; MAX_METADATA + 1];
    let server = server(routes).await;
    let directory = tempfile::tempdir().expect("staging directory");
    assert!(
        stage(TARGET, directory.path(), &server.transport, || {})
            .await
            .is_err()
    );
    assert!(!directory.path().join(name()).exists());
}
