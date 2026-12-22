// SPDX-License-Identifier: GPL-3.0-or-later
//! Serves a small site over a real socket and checks what comes back.

use std::path::PathBuf;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use veilvoice_host::headers;
use veilvoice_host::server::{Activity, Caching, Site, Stopped, serve};

fn site(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "veilvoice-host-serve-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("ips")).unwrap();
    std::fs::create_dir_all(root.join(".git")).unwrap();
    std::fs::write(root.join("index.html"), "<p>home</p>").unwrap();
    std::fs::write(root.join("faq.html"), "<p>faq</p>").unwrap();
    std::fs::write(root.join("ips/index.html"), "<p>ips</p>").unwrap();
    std::fs::write(root.join("404.html"), "<p>not here</p>").unwrap();
    std::fs::write(root.join("style.css"), "p{}").unwrap();
    std::fs::write(root.join(".git/config"), "secret").unwrap();
    std::fs::write(root.join(".env"), "secret").unwrap();
    root
}

/// Send one raw request and return the whole response as text.
async fn request(port: u16, raw: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    stream.write_all(raw.as_bytes()).await.unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.unwrap();
    String::from_utf8_lossy(&response).into_owned()
}

async fn get(port: u16, path: &str) -> String {
    request(
        port,
        &format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"),
    )
    .await
}

#[tokio::test]
async fn the_site_is_served_like_github_pages_with_the_real_headers() {
    let root = site("headers");
    let header_text = include_str!("../../nginx/veilvoice-headers.conf");
    let headers = headers::parse(header_text, false).unwrap();
    let site = Arc::new(Site::new(
        root.clone(),
        headers,
        Caching::None,
        Arc::new(Activity::new()),
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, site, None, async move {
        let _ = stopped.await;
    }));

    let home = get(port, "/").await;
    assert!(home.starts_with("HTTP/1.1 200"), "{home}");
    assert!(home.contains("<p>home</p>"));
    let lower = home.to_ascii_lowercase();
    assert!(lower.contains("content-security-policy: default-src 'none'"));
    assert!(
        !lower.contains("upgrade-insecure-requests"),
        "plain HTTP drops it"
    );
    assert!(
        !lower.contains("strict-transport-security"),
        "plain HTTP drops HSTS"
    );
    assert!(lower.contains("cache-control: no-store"));
    assert!(lower.contains("content-type: text/html; charset=utf-8"));

    let faq = get(port, "/faq").await;
    assert!(
        faq.starts_with("HTTP/1.1 200") && faq.contains("<p>faq</p>"),
        "short address: {faq}"
    );

    let ips = get(port, "/ips/").await;
    assert!(ips.contains("<p>ips</p>"), "{ips}");

    let css = get(port, "/style.css").await;
    assert!(
        css.to_ascii_lowercase()
            .contains("content-type: text/css; charset=utf-8"),
        "{css}"
    );

    for hidden in [
        "/.git/config",
        "/.env",
        "/%2egit/config",
        "/../../etc/passwd",
    ] {
        let response = get(port, hidden).await;
        assert!(response.starts_with("HTTP/1.1 404"), "{hidden}: {response}");
        assert!(!response.contains("secret"), "{hidden} leaked");
    }

    let missing = get(port, "/no-such-page").await;
    assert!(
        missing.starts_with("HTTP/1.1 404") && missing.contains("<p>not here</p>"),
        "{missing}"
    );
    assert!(
        missing
            .to_ascii_lowercase()
            .contains("content-security-policy"),
        "the 404 page has the headers too"
    );

    let refused = request(
        port,
        "POST / HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(refused.starts_with("HTTP/1.1 405"), "{refused}");
    assert!(refused.to_ascii_lowercase().contains("allow: get, head"));

    stop.send(()).unwrap();
    assert_eq!(server.await.unwrap().unwrap(), Stopped::Asked);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(start_paused = true)]
async fn an_idle_site_turns_itself_off() {
    let root = site("idle");
    let headers = headers::parse("add_header X-Frame-Options \"DENY\" always;", false).unwrap();
    let site = Arc::new(Site::new(
        root.clone(),
        headers,
        Caching::None,
        Arc::new(Activity::new()),
    ));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let limit = std::time::Duration::from_hours(4);
    let stopped = serve(listener, site, Some(limit), std::future::pending())
        .await
        .unwrap();
    assert_eq!(stopped, Stopped::Idle);
    std::fs::remove_dir_all(root).unwrap();
}

fn quiet_site(root: PathBuf) -> Arc<Site> {
    let headers = headers::parse("add_header X-Frame-Options \"DENY\" always;", false).unwrap();
    Arc::new(Site::new(
        root,
        headers,
        Caching::None,
        Arc::new(Activity::new()),
    ))
}

#[tokio::test(start_paused = true)]
async fn a_client_that_sends_nothing_is_disconnected() {
    let root = site("silent");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, quiet_site(root.clone()), None, async {
        let _ = stopped.await;
    }));
    let mut silent = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let mut buffer = Vec::new();
    // Without a header timeout this read would never finish.
    let read = tokio::time::timeout(
        std::time::Duration::from_mins(1),
        silent.read_to_end(&mut buffer),
    )
    .await;
    assert!(
        read.is_ok(),
        "the silent connection was still open after a minute"
    );
    let _ = stop.send(());
    assert_eq!(server.await.unwrap().unwrap(), Stopped::Asked);
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_client_that_stops_reading_cannot_hold_the_stop() {
    let root = site("stalled");
    std::fs::write(root.join("big.bin"), vec![0u8; 8 * 1024 * 1024]).unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(serve(listener, quiet_site(root.clone()), None, async {
        let _ = stopped.await;
    }));
    let mut stalled = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    stalled
        .write_all(b"GET /big.bin HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
        .await
        .unwrap();
    // The client never reads, so the response fills the socket and waits.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let _ = stop.send(());
    let finished = tokio::time::timeout(std::time::Duration::from_mins(1), server).await;
    let stopped = finished.expect("the stop waited on a client that stopped reading");
    assert_eq!(stopped.unwrap().unwrap(), Stopped::Asked);
    drop(stalled);
    std::fs::remove_dir_all(root).unwrap();
}
