// SPDX-License-Identifier: GPL-3.0-or-later
//! Serving `site/`, and stopping when nobody has visited for a while.
//!
//! Files are served by tower-http's `ServeDir`, which handles ranges, ETags
//! and paths that try to climb out of the folder. Around it this module adds
//! what GitHub Pages and the nginx config do: `/faq` finds `faq.html`, hidden
//! files are never served, a missing page gets `404.html` with a 404 status,
//! and only GET and HEAD are answered. Every response gets the security
//! headers from [`crate::headers`].

use crate::headers::Header;
use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use std::future::Future;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::time::Instant;
use tower_http::services::ServeDir;

/// How the site is cached by browsers and Cloudflare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Caching {
    /// Nothing is kept. Local mode, so a new release shows at once.
    None,
    /// Pages are checked every time and other files kept for a day, as the
    /// nginx config does. VPS mode.
    Release,
}

/// When the last request arrived, readable from any thread.
pub struct Activity {
    start: Instant,
    last_ms: AtomicU64,
}

impl Activity {
    /// Starts counting from now.
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            last_ms: AtomicU64::new(0),
        }
    }

    /// Record a request.
    pub fn touch(&self) {
        let ms = u64::try_from(self.start.elapsed().as_millis()).unwrap_or(u64::MAX);
        self.last_ms.store(ms, Ordering::Relaxed);
    }

    /// How long since the last request, or since the start if there was none.
    pub fn idle_for(&self) -> Duration {
        let last = Duration::from_millis(self.last_ms.load(Ordering::Relaxed));
        self.start.elapsed().saturating_sub(last)
    }
}

impl Default for Activity {
    fn default() -> Self {
        Self::new()
    }
}

/// Resolves once nobody has made a request for `limit`.
pub async fn idle(activity: Arc<Activity>, limit: Duration) {
    loop {
        let idle = activity.idle_for();
        if idle >= limit {
            return;
        }
        tokio::time::sleep(limit.saturating_sub(idle)).await;
    }
}

/// Everything the request handler needs.
pub struct Site {
    files: ServeDir,
    headers: Vec<Header>,
    caching: Caching,
    activity: Arc<Activity>,
}

impl Site {
    pub fn new(
        root: PathBuf,
        headers: Vec<Header>,
        caching: Caching,
        activity: Arc<Activity>,
    ) -> Self {
        Self {
            files: ServeDir::new(root).append_index_html_on_directories(true),
            headers,
            caching,
            activity,
        }
    }

    /// Ask `ServeDir` for one path, passing on only the headers it uses.
    async fn fetch(
        &self,
        method: &Method,
        uri: Uri,
        from: &HeaderMap,
    ) -> std::io::Result<Response> {
        const PASSED_ON: [header::HeaderName; 6] = [
            header::RANGE,
            header::IF_RANGE,
            header::IF_MATCH,
            header::IF_NONE_MATCH,
            header::IF_MODIFIED_SINCE,
            header::IF_UNMODIFIED_SINCE,
        ];
        let mut request = Request::new(Body::empty());
        *request.method_mut() = method.clone();
        *request.uri_mut() = uri;
        for name in PASSED_ON {
            if let Some(value) = from.get(&name) {
                request.headers_mut().insert(name, value.clone());
            }
        }
        let response = self.files.clone().try_call(request).await?;
        Ok(response.map(Body::new))
    }

    /// The response for one request, before the headers are added.
    async fn respond(&self, method: &Method, uri: &Uri, headers: &HeaderMap) -> (Response, String) {
        if method != Method::GET && method != Method::HEAD {
            let mut response = StatusCode::METHOD_NOT_ALLOWED.into_response();
            response
                .headers_mut()
                .insert(header::ALLOW, HeaderValue::from_static("GET, HEAD"));
            return (response, String::new());
        }
        let path = uri.path().to_owned();
        if refused(&path) {
            return (self.not_found(method).await, "/404.html".into());
        }
        match self.fetch(method, uri.clone(), headers).await {
            Ok(response) if response.status() != StatusCode::NOT_FOUND => return (response, path),
            Ok(_) => {}
            Err(_) => {
                return (
                    StatusCode::INTERNAL_SERVER_ERROR.into_response(),
                    String::new(),
                );
            }
        }
        if let Some(html) = html_alternative(&path) {
            let rebuilt = match uri.query() {
                Some(query) => format!("{html}?{query}"),
                None => html.clone(),
            };
            if let Ok(uri) = rebuilt.parse::<Uri>()
                && let Ok(response) = self.fetch(method, uri, headers).await
                && response.status() != StatusCode::NOT_FOUND
            {
                return (response, html);
            }
        }
        (self.not_found(method).await, "/404.html".into())
    }

    /// The site's own 404 page, with a 404 status.
    async fn not_found(&self, method: &Method) -> Response {
        let uri = Uri::from_static("/404.html");
        match self.fetch(method, uri, &HeaderMap::new()).await {
            Ok(mut response) if response.status() == StatusCode::OK => {
                *response.status_mut() = StatusCode::NOT_FOUND;
                response
            }
            _ => StatusCode::NOT_FOUND.into_response(),
        }
    }

    /// Add the security headers, caching and a fixed content type.
    fn decorate(&self, response: &mut Response, served: &str) {
        let headers = response.headers_mut();
        for (name, value) in &self.headers {
            headers.insert(name.clone(), value.clone());
        }
        if let Some(kind) = content_type(served)
            && headers.contains_key(header::CONTENT_TYPE)
        {
            headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
        }
        let is_page = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|v| v.starts_with("text/html"));
        let cache = match (self.caching, is_page) {
            (Caching::None, _) => "no-store",
            (Caching::Release, true) => "no-cache",
            (Caching::Release, false) => "public, max-age=86400",
        };
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    }
}

/// The one handler: every path goes through it.
pub async fn handle(State(site): State<Arc<Site>>, request: Request) -> Response {
    site.activity.touch();
    let (method, uri, headers) = (
        request.method().clone(),
        request.uri().clone(),
        request.headers().clone(),
    );
    let (mut response, served) = site.respond(&method, &uri, &headers).await;
    site.decorate(&mut response, &served);
    response
}

/// Whether a path is never served, once percent-decoded: any part that
/// starts with a dot (`.well-known` is the one exception, as in the nginx
/// config), holds a `~` (a Windows short name such as `GIT~1` could reach
/// `.git`), or is not a portable name, such as `CON` or `a.html::$DATA`.
pub fn refused(path: &str) -> bool {
    let decoded = percent_decode(path);
    decoded
        .split(['/', '\\'])
        .filter(|segment| !segment.is_empty())
        .any(|segment| {
            (segment.starts_with('.') && segment != ".well-known")
                || segment.contains('~')
                || !crate::names::portable(segment)
        })
}

/// Decode `%XX` escapes. Invalid escapes are left as they are, which is
/// safe here because the result is only inspected, never used as a path.
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok();
            if let Some(byte) = hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(byte);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// `/faq` becomes `/faq.html`, the way GitHub Pages serves the short
/// addresses. Paths that end in `/` or already have an extension do not.
pub fn html_alternative(path: &str) -> Option<String> {
    let last = path.rsplit('/').next().unwrap_or_default();
    (!last.is_empty() && !last.contains('.')).then(|| format!("{path}.html"))
}

/// The content type for a served path, fixed so it does not depend on the
/// machine's own tables. `None` leaves the choice to `ServeDir`.
pub fn content_type(served: &str) -> Option<&'static str> {
    if served.ends_with('/') {
        return Some("text/html; charset=utf-8");
    }
    let extension = served
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())?;
    Some(match extension.as_str() {
        "html" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" => "text/javascript; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "woff2" => "font/woff2",
        "xml" => "application/xml; charset=utf-8",
        "txt" | "asc" => "text/plain; charset=utf-8",
        _ => return None,
    })
}

/// Why the server stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stopped {
    /// You stopped it.
    Asked,
    /// Nobody visited for the idle limit.
    Idle,
}

/// Build the router for a site.
pub fn router(site: Arc<Site>) -> axum::Router {
    axum::Router::new().fallback(handle).with_state(site)
}

/// How many connections are served at once. Past this, new connections are
/// closed at once, so a flood cannot use up the open-file limit.
const MAX_CONNECTIONS: usize = 512;

/// How long a client has to send a request's headers, including while a
/// kept-alive connection waits for its next request.
const HEADER_LIMIT: Duration = Duration::from_secs(10);

/// How long requests already in progress get to finish after a stop. Short,
/// because Windows gives a closing console only a few seconds.
const DRAIN_LIMIT: Duration = Duration::from_secs(3);

/// Serve until `stop` resolves or the site has been idle for `idle_limit`.
///
/// Each connection gets [`HEADER_LIMIT`] to send its headers, at most
/// [`MAX_CONNECTIONS`] are open at once, and after a stop the server waits
/// [`DRAIN_LIMIT`] at most, so a client that stops reading cannot keep the
/// site, and its firewall rule, open.
pub async fn serve<L>(
    mut listener: L,
    site: Arc<Site>,
    idle_limit: Option<Duration>,
    stop: impl Future<Output = ()> + Send + 'static,
) -> std::io::Result<Stopped>
where
    L: axum::serve::Listener,
{
    use hyper_util::rt::{TokioIo, TokioTimer};
    use hyper_util::server::graceful::GracefulShutdown;
    use hyper_util::service::TowerToHyperService;

    let activity = site.activity.clone();
    let service = TowerToHyperService::new(router(site));
    let mut http = hyper::server::conn::http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(HEADER_LIMIT);
    let graceful = GracefulShutdown::new();
    let slots = Arc::new(tokio::sync::Semaphore::new(MAX_CONNECTIONS));
    let idle_stop = async move {
        match idle_limit {
            Some(limit) => idle(activity, limit).await,
            None => std::future::pending().await,
        }
    };
    tokio::pin!(stop, idle_stop);

    let why = loop {
        tokio::select! {
            () = &mut stop => break Stopped::Asked,
            () = &mut idle_stop => break Stopped::Idle,
            (io, _) = listener.accept() => {
                let Ok(slot) = slots.clone().try_acquire_owned() else {
                    continue;
                };
                let connection = graceful.watch(http.serve_connection(TokioIo::new(io), service.clone()));
                tokio::spawn(async move {
                    let _ = connection.await;
                    drop(slot);
                });
            }
        }
    };
    drop(listener);
    let _ = tokio::time::timeout(DRAIN_LIMIT, graceful.shutdown()).await;
    Ok(why)
}

/// The address to listen on.
pub fn bind_address(port: u16, everywhere: bool) -> SocketAddr {
    let ip = if everywhere {
        std::net::Ipv4Addr::UNSPECIFIED
    } else {
        std::net::Ipv4Addr::LOCALHOST
    };
    SocketAddr::from((ip, port))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dotfiles_are_hidden_but_well_known_is_not() {
        assert!(refused("/.git/config"));
        assert!(refused("/assets/.env"));
        assert!(refused("/%2egit/config"));
        assert!(refused("/%2Egit/HEAD"));
        assert!(!refused("/.well-known/security.txt"));
        assert!(!refused("/faq.html"));
        assert!(!refused("/"));
        assert!(!refused("/ips/"));
    }

    #[test]
    fn paths_windows_reads_differently_are_refused() {
        for path in [
            "/GIT~1/config",
            "/ENV~1",
            "/%7e1",
            "/CON",
            "/assets/com1.css",
            "/index.html::$DATA",
            "/index.html%3A%3A%24DATA",
            "/index.html.",
            "/index.html%20",
            "/a%5c..%5cb",
        ] {
            assert!(refused(path), "{path}");
        }
    }

    #[test]
    fn short_addresses_find_their_page() {
        assert_eq!(html_alternative("/faq").as_deref(), Some("/faq.html"));
        assert_eq!(
            html_alternative("/ips/download").as_deref(),
            Some("/ips/download.html")
        );
        assert_eq!(html_alternative("/faq.html"), None);
        assert_eq!(html_alternative("/ips/"), None);
    }

    #[test]
    fn content_types_are_fixed() {
        assert_eq!(content_type("/"), Some("text/html; charset=utf-8"));
        assert_eq!(
            content_type("/assets/key.asc"),
            Some("text/plain; charset=utf-8")
        );
        assert_eq!(
            content_type("/js/app.JS"),
            Some("text/javascript; charset=utf-8")
        );
        assert_eq!(content_type("/file.bin"), None);
    }

    #[test]
    fn local_mode_listens_on_this_computer_only() {
        assert!(bind_address(8720, false).ip().is_loopback());
        assert!(bind_address(8720, true).ip().is_unspecified());
    }

    #[test]
    fn percent_decoding_leaves_bad_escapes_alone() {
        assert_eq!(percent_decode("/a%2Fb"), "/a/b");
        assert_eq!(percent_decode("/100%"), "/100%");
        assert_eq!(percent_decode("/%zz"), "/%zz");
    }

    #[tokio::test(start_paused = true)]
    async fn idle_resolves_only_after_the_limit_without_requests() {
        let activity = Arc::new(Activity::new());
        let limit = Duration::from_hours(4);
        let waiter = tokio::spawn(idle(activity.clone(), limit));
        tokio::time::sleep(Duration::from_hours(3)).await;
        activity.touch();
        tokio::time::sleep(Duration::from_hours(3)).await;
        assert!(
            !waiter.is_finished(),
            "a visit three hours in resets the clock"
        );
        tokio::time::sleep(Duration::from_hours(1) + Duration::from_millis(1)).await;
        tokio::task::yield_now().await;
        assert!(waiter.is_finished());
    }
}
