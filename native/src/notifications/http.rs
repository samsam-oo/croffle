//! Android's gateway transport. The address and method come from the native
//! registration flow, not the webview. Never forward credentials on redirects.

use std::time::Duration;

use reqwest::{Client, ClientBuilder, StatusCode, header::CONTENT_TYPE, redirect::Policy};

use super::{Failure, Request, Response};

/// Room for the two largest tokens and the surrounding JSON.
const MAX_BYTES: usize = 8 * 1024;

pub(crate) fn client(builder: ClientBuilder) -> Result<Client, Failure> {
    builder
        .no_proxy()
        .redirect(Policy::none())
        .retry(reqwest::retry::never())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|_| Failure::Unavailable)
}

pub(crate) async fn send(client: &Client, request: Request) -> Result<Response, Failure> {
    let outgoing = match (request.method, request.bearer, request.body) {
        ("POST", None, Some(body)) if body.len() <= MAX_BYTES => client
            .post(request.url)
            .header(CONTENT_TYPE, "application/json")
            .body(body),
        ("DELETE", Some(token), None) => client.delete(request.url).bearer_auth(token),
        _ => return Err(Failure::Unavailable),
    };
    let mut response = outgoing.send().await.map_err(|_| Failure::Unavailable)?;
    let status = response.status();
    let mut bytes = Vec::new();
    // Only a successful confirmation has a body we need.
    if status == StatusCode::OK {
        while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Unavailable)? {
            if chunk.len() > MAX_BYTES - bytes.len() {
                return Err(Failure::Unavailable);
            }
            bytes.extend_from_slice(&chunk);
        }
    }
    Ok(Response {
        status: status.as_u16(),
        body: String::from_utf8(bytes).map_err(|_| Failure::Unavailable)?,
    })
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    async fn exchange(reply: &str) -> Result<Response, Failure> {
        let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind");
        let address = listener.local_addr().expect("address");
        let client = client(Client::builder()).expect("client");
        let request = Request {
            method: "POST",
            url: format!("http://{address}/confirm"),
            bearer: None,
            body: Some("{}".into()),
        };
        let server = async {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut received = Vec::new();
            while !received.ends_with(b"\r\n\r\n{}") {
                assert_ne!(socket.read_buf(&mut received).await.expect("request"), 0);
            }
            let received = String::from_utf8(received).expect("HTTP");
            assert!(received.starts_with("POST /confirm HTTP/1.1\r\n"));
            assert!(received.contains("content-type: application/json\r\n"));
            socket.write_all(reply.as_bytes()).await.expect("reply");
            drop(listener);
        };
        let (answer, ()) = tokio::join!(send(&client, request), server);
        answer
    }

    #[tokio::test]
    async fn refuses_redirects_and_bounds_even_an_unframed_confirmation() {
        let redirect = "HTTP/1.1 307 Temporary Redirect\r\nLocation: /other\r\n\r\n";
        let answer = exchange(redirect).await.expect("no follow");
        assert_eq!(answer.status, 307);
        let mut response = format!("HTTP/1.0 200 OK\r\n\r\n{}", "a".repeat(MAX_BYTES));
        let answer = exchange(&response).await.expect("at limit");
        assert_eq!(answer.body.len(), MAX_BYTES);
        response.push('b');
        assert!(matches!(
            exchange(&response).await,
            Err(Failure::Unavailable)
        ));
    }
}
