// SPDX-License-Identifier: GPL-3.0-or-later
//! The security headers, read from the file nginx uses.
//!
//! `hosting/nginx/veilvoice-headers.conf` is the one place the headers are
//! written down. nginx includes it, `hosting/local/serve.py` reads it, and so
//! does this program, so the three can never send different headers. A page
//! that breaks under the real Content-Security-Policy breaks here first.
//!
//! Over plain HTTP, which is local mode, the two parts that only make sense
//! over HTTPS are left out: the Strict-Transport-Security header and the
//! CSP's `upgrade-insecure-requests`.

use axum::http::{HeaderName, HeaderValue};

/// One header to send with every response.
pub type Header = (HeaderName, HeaderValue);

/// The header that only applies over HTTPS.
const HTTPS_ONLY: &str = "strict-transport-security";

/// Read every `add_header NAME "VALUE" always;` line.
///
/// Comments and other directives are skipped. A line that starts with
/// `add_header` but does not have that exact shape is an error rather than
/// something to skip, because skipping it would silently drop a header.
pub fn parse(text: &str, https: bool) -> Result<Vec<Header>, String> {
    let mut found = Vec::new();
    for (number, line) in text.lines().enumerate() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("add_header") else {
            continue;
        };
        let (name, value) = split_directive(rest)
            .ok_or_else(|| format!("line {}: cannot read {line:?}", number + 1))?;
        if !https && name.eq_ignore_ascii_case(HTTPS_ONLY) {
            continue;
        }
        let value = if !https && name.eq_ignore_ascii_case("content-security-policy") {
            without_upgrade(value)
        } else {
            value.to_owned()
        };
        let name = HeaderName::from_bytes(name.as_bytes())
            .map_err(|_| format!("line {}: bad header name {name:?}", number + 1))?;
        let value = HeaderValue::from_str(&value)
            .map_err(|_| format!("line {}: bad header value", number + 1))?;
        found.push((name, value));
    }
    if found.is_empty() {
        return Err("no add_header lines found".to_owned());
    }
    Ok(found)
}

/// Split ` NAME "VALUE" always;` into the name and value.
fn split_directive(rest: &str) -> Option<(&str, &str)> {
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let rest = rest.trim_start();
    let (name, rest) = rest.split_once(char::is_whitespace)?;
    let rest = rest.trim_start().strip_prefix('"')?;
    let (value, rest) = rest.split_once('"')?;
    let rest = rest.trim();
    (rest == "always;").then_some((name, value))
}

/// The CSP without `upgrade-insecure-requests`.
fn without_upgrade(csp: &str) -> String {
    csp.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty() && *part != "upgrade-insecure-requests")
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
# A comment
add_header Content-Security-Policy "default-src 'none'; upgrade-insecure-requests" always;
add_header Strict-Transport-Security "max-age=63072000; includeSubDomains" always;
add_header X-Content-Type-Options "nosniff" always;
"#;

    fn names(headers: &[Header]) -> Vec<String> {
        headers.iter().map(|(n, _)| n.as_str().to_owned()).collect()
    }

    #[test]
    fn plain_http_drops_the_https_only_parts() {
        let headers = parse(SAMPLE, false).unwrap();
        assert_eq!(
            names(&headers),
            ["content-security-policy", "x-content-type-options"]
        );
        assert_eq!(headers[0].1, "default-src 'none'");
    }

    #[test]
    fn https_keeps_everything() {
        let headers = parse(SAMPLE, true).unwrap();
        assert_eq!(headers.len(), 3);
        assert!(
            headers[0]
                .1
                .to_str()
                .unwrap()
                .contains("upgrade-insecure-requests")
        );
    }

    #[test]
    fn a_malformed_add_header_line_is_an_error_not_a_skip() {
        let err = parse("add_header X-Frame-Options DENY;", false).unwrap_err();
        assert!(err.contains("line 1"), "{err}");
    }

    #[test]
    fn an_empty_file_is_an_error() {
        assert!(parse("# nothing here\n", true).is_err());
    }

    #[test]
    fn the_real_header_file_parses() {
        let text = include_str!("../../nginx/veilvoice-headers.conf");
        let local = parse(text, false).unwrap();
        let vps = parse(text, true).unwrap();
        assert_eq!(vps.len(), local.len() + 1, "only HSTS differs");
        assert!(names(&local).contains(&"content-security-policy".to_owned()));
    }
}
