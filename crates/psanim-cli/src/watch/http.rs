//! The part of HTTP/1.1 `psanim watch` needs, for one page on this machine:
//! GET and HEAD, no request bodies, answers of a known length (and the
//! event stream), byte ranges for the sound.
//!
//! **Who may ask.** The server listens on 127.0.0.1 alone, but every page
//! open in the user's browser can reach that address. So each request must
//! name the server's own address as its `Host` (a site whose name is made
//! to point here, DNS rebinding, sends its own), and one a browser says
//! comes from another site is refused, except to open the page itself.
//! Answers carry no CORS header, and headers that keep them out of other
//! sites' pages. A request's path is only ever compared with the few
//! names the server has: nothing of it reaches the file system.

use std::io::{self, BufRead, Read, Write};

/// The longest request head read.
const MAX_HEAD: u64 = 16 << 10;

/// Sent with every answer.
const HEADERS: &str = "Cache-Control: no-store\r\n\
    X-Content-Type-Options: nosniff\r\n\
    X-Frame-Options: DENY\r\n\
    Referrer-Policy: no-referrer\r\n\
    Cross-Origin-Resource-Policy: same-origin\r\n\
    Cross-Origin-Opener-Policy: same-origin\r\n\
    Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; \
    connect-src 'self'; media-src 'self'; img-src data:; base-uri 'none'; \
    form-action 'none'; frame-ancestors 'none'\r\n";

/// A request's head.
#[derive(Debug, Default)]
pub struct Request {
    pub method: String,
    pub path: String,
    query: String,
    /// Names in lower case.
    headers: Vec<(String, String)>,
    /// The client keeps the connection for the next request.
    pub keep: bool,
}

/// An answer that is no picture: a status and why.
#[derive(Debug, PartialEq)]
pub struct Refusal(pub u16, pub &'static str);

impl Request {
    /// The next request on a connection: `None` when the client has closed
    /// it.
    pub fn read(r: &mut impl BufRead) -> io::Result<Option<Result<Request, Refusal>>> {
        let mut head = r.take(MAX_HEAD);
        let mut lines: Vec<String> = Vec::new();
        loop {
            let mut line = Vec::new();
            let n = head.read_until(b'\n', &mut line)?;
            if n == 0 && lines.is_empty() && head.limit() > 0 {
                return Ok(None);
            }
            if line.last() != Some(&b'\n') {
                return Ok(Some(Err(if head.limit() == 0 {
                    Refusal(431, "the request's head is too long")
                } else {
                    Refusal(400, "the request ended early")
                })));
            }
            while matches!(line.last(), Some(b'\n' | b'\r')) {
                line.pop();
            }
            if line.is_empty() {
                // A blank line before a request is allowed.
                if lines.is_empty() {
                    continue;
                }
                break;
            }
            match String::from_utf8(line) {
                Ok(l) => lines.push(l),
                Err(_) => return Ok(Some(Err(Refusal(400, "the request is not text")))),
            }
        }
        Ok(Some(Request::parse(&lines)))
    }

    fn parse(lines: &[String]) -> Result<Request, Refusal> {
        const BAD: Refusal = Refusal(400, "not a request this server reads");
        let mut first = lines.first().ok_or(BAD)?.split(' ');
        let (Some(method), Some(target), Some(version), None) =
            (first.next(), first.next(), first.next(), first.next())
        else {
            return Err(BAD);
        };
        if !matches!(version, "HTTP/1.1" | "HTTP/1.0") || !target.starts_with('/') {
            return Err(BAD);
        }
        let headers = lines[1..]
            .iter()
            .map(|l| {
                let (n, v) = l.split_once(':')?;
                // A space in the name is a folded or a smuggled header.
                (!n.is_empty() && !n.contains([' ', '\t']))
                    .then(|| (n.to_ascii_lowercase(), v.trim().to_string()))
            })
            .collect::<Option<Vec<_>>>()
            .ok_or(BAD)?;
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        let mut q = Request {
            method: method.to_string(),
            path: path.to_string(),
            query: query.to_string(),
            headers,
            keep: false,
        };
        let connection = q.header("connection").unwrap_or("").to_ascii_lowercase();
        q.keep = version == "HTTP/1.1" && !connection.contains("close");
        Ok(q)
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }

    /// A whole number in the query: `?gen=3&k=41`.
    pub fn number(&self, name: &str) -> Option<u64> {
        self.query
            .split('&')
            .filter_map(|p| p.split_once('='))
            .find(|(n, _)| *n == name)
            .filter(|(_, v)| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
            .and_then(|(_, v)| v.parse().ok())
    }

    /// Whether this server, on `port`, answers this request at all (the
    /// module's "Who may ask").
    pub fn admit(&self, port: u16) -> Result<(), Refusal> {
        // A browser leaves out the port that http has by default.
        let end = format!(":{port}");
        let is_ours = |h: &str| {
            let name = match h.strip_suffix(&end) {
                None if port == 80 => h,
                name => name.unwrap_or_default(),
            };
            name == "127.0.0.1" || name.eq_ignore_ascii_case("localhost")
        };
        let mut hosts = self.headers.iter().filter(|(n, _)| n == "host");
        match (hosts.next(), hosts.next()) {
            (Some((_, h)), None) if is_ours(h) => {}
            _ => {
                return Err(Refusal(
                    403,
                    "this server answers only to its own address, http://127.0.0.1",
                ));
            }
        }
        const ELSEWHERE: Refusal = Refusal(403, "another site may not read this page");
        if let Some(o) = self.header("origin")
            && !o.strip_prefix("http://").is_some_and(is_ours)
        {
            return Err(ELSEWHERE);
        }
        // What a browser says of where the request comes from. A link on
        // another site may open the page, as typing its address does.
        let opens = self.path == "/" && self.header("sec-fetch-mode") == Some("navigate");
        if let Some(site) = self.header("sec-fetch-site")
            && !matches!(site, "same-origin" | "none")
            && !opens
        {
            return Err(ELSEWHERE);
        }
        if !matches!(self.method.as_str(), "GET" | "HEAD") {
            return Err(Refusal(405, "only GET and HEAD"));
        }
        if self.header("transfer-encoding").is_some()
            || self.header("content-length").is_some_and(|n| n != "0")
        {
            return Err(Refusal(400, "a request here has no body"));
        }
        Ok(())
    }

    /// The bytes of `len` a `Range` header asks for, `first..end`: `None`
    /// for all of them (no header, or one of several ranges, which may be
    /// answered whole), an error for a range outside them.
    pub fn range(&self, len: u64) -> Result<Option<(u64, u64)>, Refusal> {
        let Some(spec) = self.header("range").and_then(|r| r.strip_prefix("bytes=")) else {
            return Ok(None);
        };
        let Some((a, b)) = spec.split_once('-').filter(|_| !spec.contains(',')) else {
            return Ok(None);
        };
        let (first, end) = match (a.trim().parse::<u64>(), b.trim().parse::<u64>()) {
            (Ok(a), Ok(b)) if a <= b => (a, b.saturating_add(1).min(len)),
            (Ok(a), Err(_)) if b.trim().is_empty() => (a, len),
            (Err(_), Ok(n)) if a.trim().is_empty() => (len.saturating_sub(n), len),
            _ => return Ok(None),
        };
        if first >= end {
            return Err(Refusal(416, "past the end"));
        }
        Ok(Some((first, end)))
    }
}

fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        410 => "Gone",
        416 => "Range Not Satisfiable",
        431 => "Request Header Fields Too Large",
        _ => "Service Unavailable",
    }
}

/// Write an answer, its body in `parts`; `extra` is whole header lines.
pub fn answer(
    w: &mut impl Write,
    q: &Request,
    status: u16,
    kind: &str,
    extra: &str,
    parts: &[&[u8]],
) -> io::Result<()> {
    let len: usize = parts.iter().map(|p| p.len()).sum();
    let connection = if q.keep { "keep-alive" } else { "close" };
    let head = format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {kind}\r\nContent-Length: {len}\r\n\
         Connection: {connection}\r\n{extra}{HEADERS}\r\n",
        reason(status)
    );
    w.write_all(head.as_bytes())?;
    if q.method != "HEAD" {
        for p in parts {
            w.write_all(p)?;
        }
    }
    w.flush()
}

pub fn refuse(w: &mut impl Write, q: &Request, r: &Refusal) -> io::Result<()> {
    let extra = if r.0 == 405 {
        "Allow: GET, HEAD\r\n"
    } else {
        ""
    };
    let body = format!("{}\n", r.1);
    answer(
        w,
        q,
        r.0,
        "text/plain; charset=utf-8",
        extra,
        &[body.as_bytes()],
    )
}

/// The head of an event stream: it has no length, and ends with the
/// connection.
pub fn stream_head(w: &mut impl Write) -> io::Result<()> {
    write!(
        w,
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n{HEADERS}\r\n"
    )?;
    w.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> Result<Request, Refusal> {
        Request::read(&mut text.as_bytes()).unwrap().unwrap()
    }

    /// The status a GET of `path` with `headers` gets at the door, 200 for
    /// one let in.
    fn door(path: &str, headers: &str) -> u16 {
        read(&format!("GET {path} HTTP/1.1\r\n{headers}\r\n"))
            .and_then(|q| q.admit(7726))
            .map_or_else(|r| r.0, |()| 200)
    }

    #[test]
    fn only_its_own_address_is_answered() {
        for host in ["127.0.0.1:7726", "localhost:7726", "LocalHost:7726"] {
            assert_eq!(door("/events", &format!("Host: {host}\r\n")), 200, "{host}");
        }
        for host in [
            "evil.example",
            "evil.example:7726",
            "127.0.0.1",
            "127.0.0.1:7727",
            "127.0.0.1:7726.evil.example",
            "localhost.evil.example:7726",
            "0.0.0.0:7726",
            "",
        ] {
            assert_eq!(door("/", &format!("Host: {host}\r\n")), 403, "{host}");
        }
        assert_eq!(door("/", ""), 403, "no Host");
        let two = "Host: 127.0.0.1:7726\r\nHost: evil.example\r\n";
        assert_eq!(door("/", two), 403, "two Hosts");
        // A browser says no port when it is the one http has by default.
        for (host, ours) in [("127.0.0.1", true), ("localhost:80", true), ("evil", false)] {
            let text = format!("GET / HTTP/1.1\r\nHost: {host}\r\n\r\n");
            assert_eq!(read(&text).unwrap().admit(80).is_ok(), ours, "{host}");
        }
    }

    #[test]
    fn another_site_is_refused() {
        let with = |path: &str, more: &str| door(path, &format!("Host: 127.0.0.1:7726\r\n{more}"));
        assert_eq!(with("/frame", "Origin: http://127.0.0.1:7726\r\n"), 200);
        assert_eq!(with("/frame", "Origin: http://localhost:7726\r\n"), 200);
        for o in [
            "http://evil.example",
            "null",
            "https://127.0.0.1:7726",
            "http://127.0.0.1:80",
        ] {
            assert_eq!(with("/", &format!("Origin: {o}\r\n")), 403, "{o}");
        }
        assert_eq!(with("/sound", "Sec-Fetch-Site: same-origin\r\n"), 200);
        assert_eq!(with("/", "Sec-Fetch-Site: none\r\n"), 200);
        assert_eq!(with("/sound", "Sec-Fetch-Site: cross-site\r\n"), 403);
        assert_eq!(with("/sound", "Sec-Fetch-Site: same-site\r\n"), 403);
        assert_eq!(with("/", "Sec-Fetch-Site: cross-site\r\n"), 403);
        // A link on another site opens the page, and only the page.
        let link = "Sec-Fetch-Site: cross-site\r\nSec-Fetch-Mode: navigate\r\n";
        assert_eq!(with("/", link), 200);
        assert_eq!(with("/frame", link), 403);
    }

    #[test]
    fn what_is_no_plain_get_is_refused() {
        let post = "POST / HTTP/1.1\r\nHost: 127.0.0.1:7726\r\n\r\n";
        assert_eq!(read(post).unwrap().admit(7726).unwrap_err().0, 405);
        assert_eq!(
            door("/", "Host: 127.0.0.1:7726\r\nContent-Length: 4\r\n"),
            400
        );
        for bad in [
            "GET /\r\n\r\n",
            "GET http://127.0.0.1:7726/ HTTP/1.1\r\n\r\n",
            "GET / HTTP/2\r\n\r\n",
            "GET / HTTP/1.1\r\nHost : a\r\n\r\n",
            "GET / HTTP/1.1\r\nno colon\r\n\r\n",
            "GET / HTTP/1.1\r\nHost: a",
        ] {
            assert_eq!(read(bad).unwrap_err().0, 400, "{bad:?}");
        }
        let long = format!("GET /{} HTTP/1.1\r\n\r\n", "a".repeat(20_000));
        assert_eq!(read(&long).unwrap_err().0, 431);
        assert!(Request::read(&mut &b""[..]).unwrap().is_none());
    }

    #[test]
    fn numbers_and_ranges_are_read() {
        let q = read("GET /frame?gen=3&k=041&x=-1&y=1e3&z= HTTP/1.1\r\n\r\n").unwrap();
        assert_eq!((q.path.as_str(), q.keep), ("/frame", true));
        assert_eq!((q.number("gen"), q.number("k")), (Some(3), Some(41)));
        for n in ["x", "y", "z", "none"] {
            assert_eq!(q.number(n), None, "{n}");
        }
        let range = |r: &str| {
            read(&format!("GET /sound HTTP/1.1\r\nRange: {r}\r\n\r\n"))
                .unwrap()
                .range(100)
                .map_err(|e| e.0)
        };
        assert_eq!(range("bytes=0-"), Ok(Some((0, 100))));
        assert_eq!(range("bytes=10-19"), Ok(Some((10, 20))));
        assert_eq!(range("bytes=90-500"), Ok(Some((90, 100))));
        assert_eq!(range("bytes=-10"), Ok(Some((90, 100))));
        assert_eq!(range("bytes=100-"), Err(416));
        assert_eq!(range("bytes=-0"), Err(416));
        assert_eq!(range("bytes=0-1,5-6"), Ok(None));
        assert_eq!(range("bytes=9-3"), Ok(None));
        assert_eq!(range("lines=1-2"), Ok(None));
    }

    #[test]
    fn a_head_answer_has_no_body() {
        let mut q = read("HEAD / HTTP/1.1\r\n\r\n").unwrap();
        let mut out = Vec::new();
        answer(&mut out, &q, 200, "text/plain", "", &[b"hello"]).unwrap();
        let text = String::from_utf8(out).unwrap();
        assert!(text.contains("Content-Length: 5\r\n") && text.ends_with("\r\n\r\n"));
        assert!(!text.to_ascii_lowercase().contains("access-control"));
        q.method = "GET".into();
        let mut out = Vec::new();
        answer(&mut out, &q, 200, "text/plain", "", &[b"hel", b"lo"]).unwrap();
        assert!(out.ends_with(b"\r\n\r\nhello"));
    }
}
