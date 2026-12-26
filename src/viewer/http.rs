//! As little HTTP as the page needs: `GET`, one request per connection.
//! Anything unusual is refused.

/// Longest head of a request. Other programs of this computer that also use
/// `127.0.0.1` leave their cookies in it.
pub(super) const MAX_HEAD: usize = 32 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Refusal {
    Malformed,
    /// It comes from a page that is not ours.
    OtherHost,
    NotFound,
    NotGet,
    TooLong,
    /// The image is there, but it cannot be read.
    Unreadable,
}

/// Whether two texts are equal, in a time that does not say where they
/// differ.
fn same(a: &str, b: &str) -> bool {
    let differ = |(a, b): (u8, u8)| a ^ b;
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .map(differ)
            .fold(0, |all, one| all | one)
            == 0
}

/// What is asked for, after the secret of the address.
pub(super) fn route(head: &[u8], host: &str, token: &str) -> Result<String, Refusal> {
    let head = String::from_utf8_lossy(head);
    let mut lines = head.split("\r\n");
    let odd = |line: &str| line.chars().any(|ch| ch.is_ascii_control() && ch != '\t');
    let request = lines.next().unwrap_or("");
    let mut parts = request.split(' ');
    let (Some(method), Some(target), Some("HTTP/1.1"), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(Refusal::Malformed);
    };
    if odd(request) || method.is_empty() || !(target.starts_with('/') || target == "*") {
        return Err(Refusal::Malformed);
    }
    let mut hosts = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Err(Refusal::Malformed);
        };
        // A space here would hide a header from others that read it.
        if odd(line) || name.is_empty() || name.contains([' ', '\t']) {
            return Err(Refusal::Malformed);
        }
        match name.to_ascii_lowercase().as_str() {
            "host" => hosts.push(value.trim()),
            "content-length" | "transfer-encoding" => return Err(Refusal::Malformed),
            _ => {}
        }
    }
    if hosts != [host] {
        return Err(Refusal::OtherHost);
    }
    if method != "GET" {
        return Err(Refusal::NotGet);
    }
    target[1..]
        .split_once('/')
        .filter(|(secret, _)| same(secret, token))
        .map(|(_, route)| route.to_string())
        .ok_or(Refusal::NotFound)
}

pub(super) struct Answer<'a> {
    status: &'static str,
    kind: &'static str,
    policy: &'static str,
    body: &'a [u8],
}

/// Nothing but what comes from here, and no page around it.
const PAGE_POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self' data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
/// The report brings its own in the file, with what it needs.
const REPORT_POLICY: &str = "base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const HTML: &str = "text/html; charset=utf-8";

impl<'a> Answer<'a> {
    fn ok(kind: &'static str, body: &'a [u8]) -> Self {
        Self {
            status: "200 OK",
            kind,
            policy: PAGE_POLICY,
            body,
        }
    }

    pub(super) fn page(body: &'a [u8]) -> Self {
        Self::ok(HTML, body)
    }

    pub(super) fn report(body: &'a [u8]) -> Self {
        Self {
            policy: REPORT_POLICY,
            ..Self::ok(HTML, body)
        }
    }

    pub(super) fn script(body: &'a [u8]) -> Self {
        Self::ok("text/javascript; charset=utf-8", body)
    }

    pub(super) fn style(body: &'a [u8]) -> Self {
        Self::ok("text/css; charset=utf-8", body)
    }

    pub(super) fn data(body: &'a [u8]) -> Self {
        Self::ok("application/octet-stream", body)
    }

    pub(super) fn nothing() -> Self {
        Self {
            status: "204 No Content",
            ..Self::ok("", b"")
        }
    }

    pub(super) fn refusal(refusal: Refusal) -> Self {
        Self {
            status: match refusal {
                Refusal::Malformed => "400 Bad Request",
                Refusal::OtherHost => "403 Forbidden",
                Refusal::NotFound => "404 Not Found",
                Refusal::NotGet => "405 Method Not Allowed\r\nAllow: GET",
                Refusal::TooLong => "431 Request Header Fields Too Large",
                Refusal::Unreadable => "500 Internal Server Error",
            },
            ..Self::ok("text/plain; charset=utf-8", b"")
        }
    }

    pub(super) fn head(&self) -> String {
        let content = if self.kind.is_empty() {
            String::new()
        } else {
            format!(
                "Content-Type: {}\r\nContent-Length: {}\r\n",
                self.kind,
                self.body.len()
            )
        };
        format!(
            "HTTP/1.1 {}\r\n{content}Content-Security-Policy: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nX-Content-Type-Options: nosniff\r\nCross-Origin-Resource-Policy: same-origin\r\nConnection: close\r\n\r\n",
            self.status, self.policy
        )
    }

    pub(super) fn body(&self) -> &[u8] {
        self.body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOST: &str = "127.0.0.1:4000";
    const TOKEN: &str = "00112233445566778899aabbccddeeff";

    fn good() -> String {
        format!("GET /{TOKEN}/i/1/0 HTTP/1.1\r\nHost: {HOST}\r\nAccept: */*")
    }

    #[test]
    fn equal_means_equal() {
        assert!(same("abc", "abc") && same("", ""));
        for other in ["abd", "bbc", "ab", "abcd", "", "ABC"] {
            assert!(!same("abc", other), "{other}");
        }
    }

    /// Changing, removing or adding any byte of a request never breaks the
    /// reader, and never opens another door.
    #[test]
    fn any_change_of_a_request_is_read_or_refused() {
        let good = good();
        assert_eq!(route(good.as_bytes(), HOST, TOKEN).unwrap(), "i/1/0");
        let secret = 5..5 + TOKEN.len();
        let host = good.find(HOST).unwrap();
        for at in 0..good.len() {
            for byte in 0..=255u8 {
                let (start, end) = (&good.as_bytes()[..at], &good.as_bytes()[at + 1..]);
                if byte == good.as_bytes()[at] {
                    continue;
                }
                let found = route(&[start, &[byte], end].concat(), HOST, TOKEN);
                if secret.contains(&at) || (host..host + HOST.len()).contains(&at) {
                    assert!(found.is_err(), "{at} {byte}");
                }
                let _ = route(&[start, end].concat(), HOST, TOKEN);
                let _ = route(
                    &[start, &[byte], &good.as_bytes()[at..]].concat(),
                    HOST,
                    TOKEN,
                );
            }
            let _ = route(&good.as_bytes()[..at], HOST, TOKEN);
        }
    }
}
