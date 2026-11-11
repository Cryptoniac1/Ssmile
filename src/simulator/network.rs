//! ONVIF device simulator (std only, no `main`).
//!
//! Listens for ONVIF SOAP requests over HTTP, accepts valid ones (replying with a
//! canned response) and rejects invalid ones (with a SOAP Fault). Every request is
//! printed to the terminal with a UTC timestamp.
//!
//! Public API (call these from `mod.rs`):
//!
//! * [`spawn`]  - start the simulator on a background thread, returns a [`SimHandle`]
//! * [`serve`]  - run the simulator on the *current* thread (blocks forever)
//! * [`bind`]   - just create the listener (port 80 by default, falls back to 8080)
//! * [`onvif::process`] - validate one request without any networking (handy in tests)
//!
//! ```ignore
//! // mod.rs
//! mod network;
//!
//! let sim = network::spawn("0.0.0.0", None)?;   // None => port 80, else 8080
//! println!("simulator on {}", sim.addr());
//! // ... later ...
//! sim.stop();
//! ```
#![allow(dead_code)]

use std::io::{self, BufReader};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// The ONVIF default HTTP port.
pub const DEFAULT_PORT: u16 = 80;
/// Used when [`DEFAULT_PORT`] cannot be bound (e.g. no root on Linux).
pub const FALLBACK_PORT: u16 = 8080;

// ---------------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------------

/// Bind a listener. With `port = Some(p)` that exact port is used; with `None` port 80
/// is tried first and 8080 is used if 80 can't be bound.
pub fn bind(addr: &str, port: Option<u16>) -> io::Result<TcpListener> {
    match port {
        Some(p) => TcpListener::bind((addr, p)),
        None => TcpListener::bind((addr, DEFAULT_PORT)).or_else(|e| {
            eprintln!(
                "note: could not bind port {DEFAULT_PORT} ({e}); falling back to {FALLBACK_PORT}"
            );
            TcpListener::bind((addr, FALLBACK_PORT))
        }),
    }
}

/// Run the simulator on the calling thread. Blocks forever (until the listener fails).
pub fn serve(listener: TcpListener) -> io::Result<()> {
    print_banner(listener.local_addr()?);
    accept_loop(&listener, &AtomicBool::new(false));
    Ok(())
}

/// Bind and run the simulator on a background thread.
pub fn spawn(addr: &str, port: Option<u16>) -> io::Result<SimHandle> {
    let listener = bind(addr, port)?;
    let local = listener.local_addr()?;
    print_banner(local);
    let stop = Arc::new(AtomicBool::new(false));
    let stop_t = Arc::clone(&stop);
    let thread = thread::Builder::new()
        .name("onvif-sim-accept".into())
        .spawn(move || accept_loop(&listener, &stop_t))?;
    Ok(SimHandle {
        addr: local,
        stop,
        thread: Some(thread),
    })
}

/// Handle to a simulator started with [`spawn`]. Dropping it without calling
/// [`SimHandle::stop`] leaves the simulator running in the background.
pub struct SimHandle {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl SimHandle {
    /// The address actually bound (useful when you asked for port 0 or the default).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// Stop accepting connections and wait for the accept thread to exit.
    /// Requests already being handled finish normally.
    pub fn stop(mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // Wake the blocking accept() with a throw-away connection to ourselves.
        let ip = match self.addr.ip() {
            IpAddr::V4(a) if a.is_unspecified() => IpAddr::V4(Ipv4Addr::LOCALHOST),
            IpAddr::V6(a) if a.is_unspecified() => IpAddr::V6(Ipv6Addr::LOCALHOST),
            other => other,
        };
        let _ = TcpStream::connect_timeout(
            &SocketAddr::new(ip, self.addr.port()),
            Duration::from_secs(1),
        );
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Handle one client connection: read one HTTP request, validate it, log it, respond.
/// Called on its own thread for every accepted connection; public so you can drive it
/// from your own accept loop if you prefer.
pub fn handle_connection(stream: TcpStream) {
    let peer = stream
        .peer_addr()
        .map(|a| a.to_string())
        .unwrap_or_else(|_| "?".into());
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    let mut reader = BufReader::new(stream);

    let req = match http::read_request(&mut reader) {
        Ok(r) => r,
        Err(http::HttpError::Closed) | Err(http::HttpError::Io(_)) => return,
        Err(http::HttpError::Bad(code, msg)) => {
            log_rejected(&peer, code, &msg);
            let _ = http::write_response(&mut writer, code, "text/plain", &msg, &[]);
            let _ = writer.shutdown(Shutdown::Write);
            return;
        }
    };

    if req.method != "POST" {
        let msg = format!("method {} not allowed; ONVIF uses POST", req.method);
        log_rejected(&peer, 405, &msg);
        let _ = http::write_response(&mut writer, 405, "text/plain", &msg, &[("Allow", "POST")]);
        let _ = writer.shutdown(Shutdown::Write);
        return;
    }

    let ct = req
        .header("content-type")
        .unwrap_or("")
        .to_ascii_lowercase();
    if !(ct.contains("application/soap+xml")
        || ct.contains("text/xml")
        || ct.contains("application/xml"))
    {
        let msg = format!("unsupported Content-Type '{ct}'; expected application/soap+xml");
        log_rejected(&peer, 415, &msg);
        let _ = http::write_response(&mut writer, 415, "text/plain", &msg, &[]);
        let _ = writer.shutdown(Shutdown::Write);
        return;
    }

    let host = req.header("host").unwrap_or("localhost");
    match onvif::process(&req.path, host, &req.body) {
        Ok(h) => {
            let params = if h.summary.is_empty() {
                "(no parameters)".to_string()
            } else {
                h.summary.clone()
            };
            println!(
                "[{}] {peer}  {}.{}  {params}",
                clock::now().iso(),
                h.service,
                h.op
            );
            let _ = http::write_response(
                &mut writer,
                200,
                "application/soap+xml; charset=utf-8",
                &h.response,
                &[],
            );
        }
        Err(r) => {
            log_rejected(&peer, r.status, &r.reason);
            let _ = http::write_response(
                &mut writer,
                r.status,
                "application/soap+xml; charset=utf-8",
                &r.body,
                &[],
            );
        }
    }
    let _ = writer.shutdown(Shutdown::Write);
}

// ---------------------------------------------------------------------------------
// Internals
// ---------------------------------------------------------------------------------

fn accept_loop(listener: &TcpListener, stop: &AtomicBool) {
    for conn in listener.incoming() {
        if stop.load(Ordering::SeqCst) {
            break;
        }
        match conn {
            Ok(stream) => {
                thread::spawn(move || handle_connection(stream));
            }
            Err(e) => eprintln!("[{}] accept error: {e}", clock::now().iso()),
        }
    }
}

fn print_banner(addr: SocketAddr) {
    println!(
        "[{}] ONVIF simulator listening on http://{addr}",
        clock::now().iso()
    );
    for s in onvif::SERVICES {
        println!("    http://{addr}{}  ({})", s.path, s.name);
    }
}

fn log_rejected(peer: &str, status: u16, reason: &str) {
    println!(
        "[{}] {peer}  REJECTED ({status}): {reason}",
        clock::now().iso()
    );
}

// ---------------------------------------------------------------------------------
// Sub-modules (kept inline so the whole simulator is one file)
// ---------------------------------------------------------------------------------

mod clock {
    //! UTC clock helpers (std only, no chrono).

    use std::time::{SystemTime, UNIX_EPOCH};

    pub struct Utc {
        pub year: i64,
        pub month: u32,
        pub day: u32,
        pub hour: u32,
        pub min: u32,
        pub sec: u32,
        pub ms: u32,
    }

    impl Utc {
        /// RFC 3339 / ISO 8601 with millisecond precision, e.g. 2026-11-10T20:52:01.123Z
        pub fn iso(&self) -> String {
            format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
                self.year, self.month, self.day, self.hour, self.min, self.sec, self.ms
            )
        }
    }

    pub fn now() -> Utc {
        let dur = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let secs = dur.as_secs() as i64;
        let days = secs.div_euclid(86_400);
        let rem = secs.rem_euclid(86_400);

        // Days since 1970-01-01 -> civil date (Howard Hinnant's algorithm).
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
        let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
        let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };

        Utc {
            year,
            month,
            day,
            hour: (rem / 3600) as u32,
            min: ((rem % 3600) / 60) as u32,
            sec: (rem % 60) as u32,
            ms: dur.subsec_millis(),
        }
    }
}

mod xml {
    //! Minimal, strict XML parser: just enough for SOAP envelopes.
    //!
    //! Supports elements, attributes, namespaces, text, CDATA, comments, processing
    //! instructions and the five predefined entities plus numeric character references.
    //! Rejects DOCTYPE (so there is no entity expansion / XXE), mismatched tags, unbound
    //! prefixes, duplicate attributes, trailing garbage and excessive nesting.

    #[derive(Debug, Clone, Default)]
    #[allow(dead_code)] // `prefix` is kept for debugging / completeness
    pub struct Element {
        pub prefix: Option<String>,
        pub local: String,
        /// Resolved namespace URI (None if the element is in no namespace).
        pub ns: Option<String>,
        /// Attributes with their qualified names, e.g. ("x", "0.5") or ("xmlns:tt", "...").
        pub attrs: Vec<(String, String)>,
        pub children: Vec<Element>,
        /// Concatenated character data directly inside this element.
        pub text: String,
    }

    impl Element {
        /// First child element with this local name (namespace ignored).
        pub fn child(&self, local: &str) -> Option<&Element> {
            self.children.iter().find(|c| c.local == local)
        }

        pub fn attr(&self, name: &str) -> Option<&str> {
            self.attrs
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        }

        pub fn text(&self) -> &str {
            self.text.trim()
        }
    }

    const MAX_DEPTH: usize = 64;

    pub fn parse(input: &str) -> Result<Element, String> {
        let mut p = Parser {
            src: input,
            s: input.as_bytes(),
            pos: 0,
            scopes: Vec::new(),
        };
        p.skip_prolog()?;
        let root = p.element(0)?;
        p.skip_misc()?;
        if p.pos < p.s.len() {
            return Err(format!(
                "unexpected content after root element (byte {})",
                p.pos
            ));
        }
        Ok(root)
    }

    struct Parser<'a> {
        src: &'a str,
        s: &'a [u8],
        pos: usize,
        /// (prefix, uri) declarations in scope; "" is the default namespace.
        scopes: Vec<(String, String)>,
    }

    impl<'a> Parser<'a> {
        fn starts_with(&self, t: &str) -> bool {
            self.s[self.pos..].starts_with(t.as_bytes())
        }

        fn skip_ws(&mut self) {
            while self.pos < self.s.len() && self.s[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
        }

        fn skip_until(&mut self, end: &str, what: &str) -> Result<(), String> {
            match find_sub(&self.s[self.pos..], end.as_bytes()) {
                Some(i) => {
                    self.pos += i + end.len();
                    Ok(())
                }
                None => Err(format!("unterminated {what}")),
            }
        }

        /// Whitespace, comments and processing instructions (incl. the XML declaration).
        fn skip_misc(&mut self) -> Result<(), String> {
            loop {
                self.skip_ws();
                if self.starts_with("<!--") {
                    self.pos += 4;
                    self.skip_until("-->", "comment")?;
                } else if self.starts_with("<?") {
                    self.pos += 2;
                    self.skip_until("?>", "processing instruction")?;
                } else {
                    return Ok(());
                }
            }
        }

        fn skip_prolog(&mut self) -> Result<(), String> {
            if self.starts_with("\u{feff}") {
                self.pos += 3;
            }
            self.skip_misc()?;
            if self.starts_with("<!DOCTYPE") {
                return Err("DOCTYPE declarations are not allowed".into());
            }
            Ok(())
        }

        fn name(&mut self) -> Result<&'a str, String> {
            let src: &'a str = self.src;
            let start = self.pos;
            while self.pos < self.s.len() {
                let b = self.s[self.pos];
                if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b':') || b >= 0x80
                {
                    self.pos += 1;
                } else {
                    break;
                }
            }
            if start == self.pos {
                return Err(format!("expected a name at byte {start}"));
            }
            Ok(&src[start..self.pos])
        }

        fn lookup(&self, prefix: Option<&str>) -> Result<Option<String>, String> {
            let key = prefix.unwrap_or("");
            if key == "xml" {
                return Ok(Some("http://www.w3.org/XML/1998/namespace".into()));
            }
            for (p, u) in self.scopes.iter().rev() {
                if p == key {
                    return Ok(if u.is_empty() { None } else { Some(u.clone()) });
                }
            }
            match prefix {
                Some(p) => Err(format!("unbound namespace prefix '{p}'")),
                None => Ok(None),
            }
        }

        fn element(&mut self, depth: usize) -> Result<Element, String> {
            if depth > MAX_DEPTH {
                return Err("document is nested too deeply".into());
            }
            if self.pos >= self.s.len() || self.s[self.pos] != b'<' {
                return Err(format!("expected '<' at byte {}", self.pos));
            }
            self.pos += 1;
            let qname = self.name()?;

            // ---- start tag: attributes ----
            let mut attrs: Vec<(String, String)> = Vec::new();
            let self_closing;
            loop {
                let before = self.pos;
                self.skip_ws();
                if self.pos >= self.s.len() {
                    return Err(format!("unexpected end of input inside <{qname}>"));
                }
                match self.s[self.pos] {
                    b'>' => {
                        self.pos += 1;
                        self_closing = false;
                        break;
                    }
                    b'/' => {
                        if self.s.get(self.pos + 1) == Some(&b'>') {
                            self.pos += 2;
                            self_closing = true;
                            break;
                        }
                        return Err(format!("malformed start tag <{qname}>"));
                    }
                    _ => {
                        if self.pos == before {
                            return Err(format!("malformed start tag <{qname}>"));
                        }
                        let an = self.name()?.to_string();
                        self.skip_ws();
                        if self.s.get(self.pos) != Some(&b'=') {
                            return Err(format!("attribute '{an}' has no value"));
                        }
                        self.pos += 1;
                        self.skip_ws();
                        let q = match self.s.get(self.pos) {
                            Some(&q) if q == b'"' || q == b'\'' => q,
                            _ => return Err(format!("attribute '{an}' value must be quoted")),
                        };
                        self.pos += 1;
                        let vs = self.pos;
                        while self.pos < self.s.len() && self.s[self.pos] != q {
                            if self.s[self.pos] == b'<' {
                                return Err("'<' is not allowed in an attribute value".into());
                            }
                            self.pos += 1;
                        }
                        if self.pos >= self.s.len() {
                            return Err("unterminated attribute value".into());
                        }
                        let v = decode(&self.src[vs..self.pos])?;
                        self.pos += 1;
                        if attrs.iter().any(|(n, _)| *n == an) {
                            return Err(format!("duplicate attribute '{an}'"));
                        }
                        attrs.push((an, v));
                    }
                }
            }

            // ---- namespaces ----
            let mark = self.scopes.len();
            for (n, v) in &attrs {
                if n == "xmlns" {
                    self.scopes.push((String::new(), v.clone()));
                } else if let Some(p) = n.strip_prefix("xmlns:") {
                    self.scopes.push((p.to_string(), v.clone()));
                }
            }
            let (prefix, local) = split_qname(qname)?;
            let ns = self.lookup(prefix)?;

            let mut el = Element {
                prefix: prefix.map(String::from),
                local: local.to_string(),
                ns,
                attrs,
                children: Vec::new(),
                text: String::new(),
            };

            // ---- content ----
            if !self_closing {
                loop {
                    let ts = self.pos;
                    while self.pos < self.s.len() && self.s[self.pos] != b'<' {
                        self.pos += 1;
                    }
                    if self.pos > ts {
                        el.text.push_str(&decode(&self.src[ts..self.pos])?);
                    }
                    if self.pos >= self.s.len() {
                        return Err(format!("unclosed element <{qname}>"));
                    }
                    if self.starts_with("</") {
                        self.pos += 2;
                        let close = self.name()?;
                        if close != qname {
                            return Err(format!("mismatched tags: <{qname}> closed by </{close}>"));
                        }
                        self.skip_ws();
                        if self.s.get(self.pos) != Some(&b'>') {
                            return Err(format!("malformed end tag </{close}>"));
                        }
                        self.pos += 1;
                        break;
                    } else if self.starts_with("<!--") {
                        self.pos += 4;
                        self.skip_until("-->", "comment")?;
                    } else if self.starts_with("<![CDATA[") {
                        self.pos += 9;
                        let cs = self.pos;
                        self.skip_until("]]>", "CDATA section")?;
                        el.text.push_str(&self.src[cs..self.pos - 3]);
                    } else if self.starts_with("<?") {
                        self.pos += 2;
                        self.skip_until("?>", "processing instruction")?;
                    } else if self.starts_with("<!") {
                        return Err("unsupported markup declaration".into());
                    } else {
                        let child = self.element(depth + 1)?;
                        el.children.push(child);
                    }
                }
            }
            self.scopes.truncate(mark);
            Ok(el)
        }
    }

    fn split_qname(q: &str) -> Result<(Option<&str>, &str), String> {
        match q.split_once(':') {
            None => Ok((None, q)),
            Some((p, l)) if !p.is_empty() && !l.is_empty() && !l.contains(':') => Ok((Some(p), l)),
            _ => Err(format!("invalid qualified name '{q}'")),
        }
    }

    fn find_sub(hay: &[u8], needle: &[u8]) -> Option<usize> {
        hay.windows(needle.len()).position(|w| w == needle)
    }

    fn decode(s: &str) -> Result<String, String> {
        if !s.contains('&') {
            return Ok(s.to_string());
        }
        let mut out = String::with_capacity(s.len());
        let mut rest = s;
        while let Some(i) = rest.find('&') {
            out.push_str(&rest[..i]);
            let after = &rest[i + 1..];
            let j = after
                .find(';')
                .ok_or_else(|| "unterminated entity reference".to_string())?;
            let ent = &after[..j];
            match ent {
                "lt" => out.push('<'),
                "gt" => out.push('>'),
                "amp" => out.push('&'),
                "quot" => out.push('"'),
                "apos" => out.push('\''),
                _ if ent.starts_with('#') => {
                    let n = if let Some(h) = ent.strip_prefix("#x") {
                        u32::from_str_radix(h, 16)
                    } else {
                        ent[1..].parse::<u32>()
                    };
                    let c = n
                        .ok()
                        .and_then(char::from_u32)
                        .ok_or_else(|| format!("bad character reference '&{ent};'"))?;
                    out.push(c);
                }
                _ => return Err(format!("unknown entity '&{ent};'")),
            }
            rest = &after[j + 1..];
        }
        out.push_str(rest);
        Ok(out)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn parses_namespaces_attrs_and_text() {
            let e = parse(
            r#"<?xml version="1.0"?><a:r xmlns:a="urn:a" xmlns="urn:d"><b x="1" y='2'>hi &amp; bye</b><!-- c --><a:c/></a:r>"#,
        )
        .unwrap();
            assert_eq!(e.local, "r");
            assert_eq!(e.ns.as_deref(), Some("urn:a"));
            let b = e.child("b").unwrap();
            assert_eq!(b.ns.as_deref(), Some("urn:d"));
            assert_eq!(b.attr("x"), Some("1"));
            assert_eq!(b.text(), "hi & bye");
            assert_eq!(e.child("c").unwrap().ns.as_deref(), Some("urn:a"));
        }

        #[test]
        fn handles_cdata_and_char_refs() {
            let e = parse("<a><![CDATA[<raw>]]>&#65;&#x42;</a>").unwrap();
            assert_eq!(e.text(), "<raw>AB");
        }

        #[test]
        fn rejects_bad_documents() {
            for bad in [
                "",
                "<a>",
                "<a></b>",
                "<a><b></a></b>",
                "<a x=1/>",
                "<a x='1' x='2'/>",
                "<p:a/>",
                "<a/><b/>",
                "<a>&bogus;</a>",
                "<!DOCTYPE a [<!ENTITY x 'y'>]><a>&x;</a>",
                "not xml",
            ] {
                assert!(parse(bad).is_err(), "should reject: {bad}");
            }
        }
    }
}

mod http {
    //! Tiny blocking HTTP/1.1 request reader and response writer (std only).

    use std::io::{self, BufRead, BufReader, Read, Write};
    use std::net::TcpStream;

    const MAX_LINE: u64 = 8192;
    const MAX_HEADERS: usize = 100;
    pub const MAX_BODY: usize = 1 << 20; // 1 MiB

    #[derive(Debug)]
    pub struct Request {
        pub method: String,
        /// Request path without the query string.
        pub path: String,
        /// Header names are stored lower-case.
        pub headers: Vec<(String, String)>,
        pub body: Vec<u8>,
    }

    impl Request {
        /// Look up a header by its lower-case name.
        pub fn header(&self, name: &str) -> Option<&str> {
            self.headers
                .iter()
                .find(|(n, _)| n == name)
                .map(|(_, v)| v.as_str())
        }
    }

    #[derive(Debug)]
    #[allow(dead_code)] // Io's payload is only used via Debug
    pub enum HttpError {
        /// Peer closed the connection before sending anything.
        Closed,
        Io(io::Error),
        /// Protocol violation: respond with this status and message.
        Bad(u16, String),
    }

    impl From<io::Error> for HttpError {
        fn from(e: io::Error) -> Self {
            HttpError::Io(e)
        }
    }

    fn bad<T>(code: u16, msg: &str) -> Result<T, HttpError> {
        Err(HttpError::Bad(code, msg.to_string()))
    }

    fn read_line(r: &mut BufReader<TcpStream>) -> Result<Option<String>, HttpError> {
        let mut buf = String::new();
        let n = r.by_ref().take(MAX_LINE).read_line(&mut buf)?;
        if n == 0 {
            return Ok(None);
        }
        if !buf.ends_with('\n') {
            return bad(431, "header line too long or truncated");
        }
        Ok(Some(
            buf.trim_end_matches(|c| c == '\r' || c == '\n').to_string(),
        ))
    }

    pub fn read_request(r: &mut BufReader<TcpStream>) -> Result<Request, HttpError> {
        // Request line (tolerate leading blank lines).
        let line = loop {
            match read_line(r)? {
                None => return Err(HttpError::Closed),
                Some(l) if l.is_empty() => continue,
                Some(l) => break l,
            }
        };
        let mut parts = line.split_whitespace();
        let (method, target, version) = match (parts.next(), parts.next(), parts.next()) {
            (Some(m), Some(t), Some(v)) if parts.next().is_none() => (m, t, v),
            _ => return bad(400, "malformed request line"),
        };
        if !version.starts_with("HTTP/1.") {
            return bad(505, "only HTTP/1.x is supported");
        }
        let path = target.split('?').next().unwrap_or("").to_string();

        // Headers.
        let mut headers: Vec<(String, String)> = Vec::new();
        loop {
            let l = read_line(r)?.ok_or(HttpError::Closed)?;
            if l.is_empty() {
                break;
            }
            if headers.len() >= MAX_HEADERS {
                return bad(431, "too many header fields");
            }
            let (n, v) = match l.split_once(':') {
                Some(p) => p,
                None => return bad(400, "malformed header line"),
            };
            headers.push((n.trim().to_ascii_lowercase(), v.trim().to_string()));
        }

        let mut req = Request {
            method: method.to_string(),
            path,
            headers,
            body: Vec::new(),
        };

        if req.header("transfer-encoding").is_some() {
            return bad(
                501,
                "Transfer-Encoding (e.g. chunked) is not supported; send Content-Length",
            );
        }

        let content_length = req.header("content-length").map(|s| s.to_string());
        let expect_continue = req
            .header("expect")
            .map_or(false, |v| v.eq_ignore_ascii_case("100-continue"));

        match content_length {
            Some(cl) => {
                let len: usize = match cl.parse() {
                    Ok(n) => n,
                    Err(_) => return bad(400, "invalid Content-Length"),
                };
                if len > MAX_BODY {
                    return bad(413, "request body too large");
                }
                if expect_continue {
                    r.get_mut().write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
                }
                let mut body = vec![0u8; len];
                r.read_exact(&mut body)?;
                req.body = body;
            }
            None if req.method == "POST" => return bad(411, "Content-Length is required"),
            None => {}
        }
        Ok(req)
    }

    fn reason(status: u16) -> &'static str {
        match status {
            100 => "Continue",
            200 => "OK",
            400 => "Bad Request",
            404 => "Not Found",
            405 => "Method Not Allowed",
            411 => "Length Required",
            413 => "Payload Too Large",
            415 => "Unsupported Media Type",
            431 => "Request Header Fields Too Large",
            500 => "Internal Server Error",
            501 => "Not Implemented",
            505 => "HTTP Version Not Supported",
            _ => "Error",
        }
    }

    pub fn write_response<W: Write>(
        w: &mut W,
        status: u16,
        content_type: &str,
        body: &str,
        extra_headers: &[(&str, &str)],
    ) -> io::Result<()> {
        let mut head = format!(
            "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
            status,
            reason(status),
            content_type,
            body.len()
        );
        for (k, v) in extra_headers {
            head.push_str(&format!("{k}: {v}\r\n"));
        }
        head.push_str("\r\n");
        w.write_all(head.as_bytes())?;
        w.write_all(body.as_bytes())?;
        w.flush()
    }
}

pub mod onvif {
    //! ONVIF layer: validates a SOAP 1.2 request against a table of known services and
    //! operations, and builds either a canned response or a SOAP Fault.

    use super::clock;
    use super::xml::{self, Element};

    pub const SOAP12: &str = "http://www.w3.org/2003/05/soap-envelope";

    pub struct Op {
        pub name: &'static str,
        /// Child elements that must be present (and non-empty) in the request.
        pub required: &'static [&'static str],
    }

    pub struct Service {
        pub name: &'static str,
        pub path: &'static str,
        pub ns: &'static str,
        pub prefix: &'static str,
        pub ops: &'static [Op],
    }

    const fn op(name: &'static str, required: &'static [&'static str]) -> Op {
        Op { name, required }
    }

    const DEVICE_OPS: &[Op] = &[
        op("GetDeviceInformation", &[]),
        op("GetSystemDateAndTime", &[]),
        op("SetSystemDateAndTime", &["DateTimeType"]),
        op("GetCapabilities", &[]),
        op("GetServices", &[]),
        op("GetServiceCapabilities", &[]),
        op("GetHostname", &[]),
        op("GetScopes", &[]),
        op("GetNetworkInterfaces", &[]),
        op("GetNetworkProtocols", &[]),
        op("GetDNS", &[]),
        op("GetNTP", &[]),
        op("GetUsers", &[]),
        op("GetDiscoveryMode", &[]),
        op("SystemReboot", &[]),
    ];

    const MEDIA_OPS: &[Op] = &[
        op("GetServiceCapabilities", &[]),
        op("GetProfiles", &[]),
        op("GetProfile", &["ProfileToken"]),
        op("GetStreamUri", &["StreamSetup", "ProfileToken"]),
        op("GetSnapshotUri", &["ProfileToken"]),
        op("GetVideoSources", &[]),
        op("GetVideoEncoderConfigurations", &[]),
        // On-screen display overlays (e.g. the date/time stamp burned into the video).
        op("GetOSDs", &[]),
        op("GetOSD", &["OSDToken"]),
        op("GetOSDOptions", &["ConfigurationToken"]),
        op("CreateOSD", &["OSD"]),
        op("SetOSD", &["OSD"]),
        op("DeleteOSD", &["OSDToken"]),
    ];

    const MEDIA2_OPS: &[Op] = &[
        op("GetServiceCapabilities", &[]),
        op("GetProfiles", &[]),
        op("GetStreamUri", &["Protocol", "ProfileToken"]),
        op("GetSnapshotUri", &["ProfileToken"]),
    ];

    const PTZ_OPS: &[Op] = &[
        op("GetServiceCapabilities", &[]),
        op("GetNodes", &[]),
        op("GetConfigurations", &[]),
        op("GetStatus", &["ProfileToken"]),
        op("ContinuousMove", &["ProfileToken", "Velocity"]),
        op("AbsoluteMove", &["ProfileToken", "Position"]),
        op("RelativeMove", &["ProfileToken", "Translation"]),
        op("Stop", &["ProfileToken"]),
        op("GotoHomePosition", &["ProfileToken"]),
        op("SetHomePosition", &["ProfileToken"]),
        op("GetPresets", &["ProfileToken"]),
        op("SetPreset", &["ProfileToken"]),
        op("GotoPreset", &["ProfileToken", "PresetToken"]),
        op("RemovePreset", &["ProfileToken", "PresetToken"]),
    ];

    const IMAGING_OPS: &[Op] = &[
        op("GetServiceCapabilities", &[]),
        op("GetImagingSettings", &["VideoSourceToken"]),
        op(
            "SetImagingSettings",
            &["VideoSourceToken", "ImagingSettings"],
        ),
        op("GetOptions", &["VideoSourceToken"]),
        op("GetStatus", &["VideoSourceToken"]),
        op("Move", &["VideoSourceToken", "Focus"]),
        op("Stop", &["VideoSourceToken"]),
    ];

    const EVENTS_OPS: &[Op] = &[
        op("GetServiceCapabilities", &[]),
        op("GetEventProperties", &[]),
    ];

    pub static SERVICES: &[Service] = &[
        Service {
            name: "device",
            path: "/onvif/device_service",
            ns: "http://www.onvif.org/ver10/device/wsdl",
            prefix: "tds",
            ops: DEVICE_OPS,
        },
        Service {
            name: "media",
            path: "/onvif/media_service",
            ns: "http://www.onvif.org/ver10/media/wsdl",
            prefix: "trt",
            ops: MEDIA_OPS,
        },
        Service {
            name: "media2",
            path: "/onvif/media2_service",
            ns: "http://www.onvif.org/ver20/media/wsdl",
            prefix: "tr2",
            ops: MEDIA2_OPS,
        },
        Service {
            name: "ptz",
            path: "/onvif/ptz_service",
            ns: "http://www.onvif.org/ver20/ptz/wsdl",
            prefix: "tptz",
            ops: PTZ_OPS,
        },
        Service {
            name: "imaging",
            path: "/onvif/imaging_service",
            ns: "http://www.onvif.org/ver20/imaging/wsdl",
            prefix: "timg",
            ops: IMAGING_OPS,
        },
        Service {
            name: "events",
            path: "/onvif/events_service",
            ns: "http://www.onvif.org/ver10/events/wsdl",
            prefix: "tev",
            ops: EVENTS_OPS,
        },
    ];

    /// A request that passed validation.
    #[derive(Debug)]
    pub struct Handled {
        pub service: &'static str,
        pub op: &'static str,
        /// Flattened parameters, e.g. "ProfileToken=Profile_1 Velocity/PanTilt@x=0.5".
        pub summary: String,
        /// Complete SOAP response envelope.
        pub response: String,
    }

    /// A request that was refused.
    #[derive(Debug)]
    pub struct Rejected {
        pub status: u16,
        /// Human-readable reason (also placed in the SOAP Fault).
        pub reason: String,
        /// Complete SOAP Fault envelope.
        pub body: String,
    }

    /// Validate and "execute" one request. `path` is the HTTP request path, `host` the
    /// Host header (used to build XAddr / stream URLs in canned responses).
    pub fn process(path: &str, host: &str, body: &[u8]) -> Result<Handled, Rejected> {
        let svc = SERVICES.iter().find(|s| s.path == path).ok_or_else(|| {
            reject(
                404,
                "s:Sender",
                &[],
                format!("no ONVIF service at '{path}'"),
            )
        })?;

        let text = std::str::from_utf8(body)
            .map_err(|_| reject(400, "s:Sender", &[], "request body is not valid UTF-8"))?;
        let root = xml::parse(text)
            .map_err(|e| reject(400, "s:Sender", &[], format!("malformed XML: {e}")))?;

        if root.local != "Envelope" {
            return Err(reject(
                400,
                "s:Sender",
                &[],
                format!(
                    "root element is <{}>, expected a SOAP <Envelope>",
                    root.local
                ),
            ));
        }
        if root.ns.as_deref() != Some(SOAP12) {
            return Err(reject(
                500,
                "s:VersionMismatch",
                &[],
                format!("only SOAP 1.2 ({SOAP12}) is supported"),
            ));
        }
        for c in &root.children {
            if c.ns.as_deref() != Some(SOAP12) || (c.local != "Header" && c.local != "Body") {
                return Err(reject(
                    400,
                    "s:Sender",
                    &[],
                    format!("unexpected element <{}> inside Envelope", c.local),
                ));
            }
        }
        let bodies: Vec<&Element> = root.children.iter().filter(|c| c.local == "Body").collect();
        if bodies.len() != 1 {
            return Err(reject(
                400,
                "s:Sender",
                &[],
                "Envelope must contain exactly one Body",
            ));
        }
        let body_el = bodies[0];
        if body_el.children.len() != 1 {
            return Err(reject(
                400,
                "s:Sender",
                &[],
                "Body must contain exactly one operation element",
            ));
        }
        let op_el = &body_el.children[0];

        // The operation's namespace must be the one served at this endpoint.
        let op_ns = op_el.ns.as_deref().unwrap_or("");
        if op_ns != svc.ns {
            let msg = match SERVICES.iter().find(|s| s.ns == op_ns) {
                Some(other) => format!(
                    "action '{}' belongs to the {} service; send it to {}",
                    op_el.local, other.name, other.path
                ),
                None => format!(
                    "action '{}' has unknown or missing namespace '{}'",
                    op_el.local, op_ns
                ),
            };
            return Err(reject(400, "s:Sender", &["ter:ActionNotSupported"], msg));
        }

        let spec = svc
            .ops
            .iter()
            .find(|o| o.name == op_el.local)
            .ok_or_else(|| {
                reject(
                    400,
                    "s:Sender",
                    &["ter:ActionNotSupported"],
                    format!(
                        "action '{}' is not supported by the {} service",
                        op_el.local, svc.name
                    ),
                )
            })?;

        for req in spec.required {
            let Some(c) = op_el.child(req) else {
                return Err(reject(
                    400,
                    "s:Sender",
                    &["ter:InvalidArgVal", "ter:MissingAttr"],
                    format!("{} is missing required element <{}>", spec.name, req),
                ));
            };
            let has_attrs = c
                .attrs
                .iter()
                .any(|(n, _)| n != "xmlns" && !n.starts_with("xmlns:"));
            if c.children.is_empty() && c.text().is_empty() && !has_attrs {
                return Err(reject(
                    400,
                    "s:Sender",
                    &["ter:InvalidArgVal"],
                    format!("{}: element <{}> must not be empty", spec.name, req),
                ));
            }
        }

        if svc.name == "ptz" {
            match spec.name {
                "ContinuousMove" => check_vector(op_el, "Velocity")?,
                "AbsoluteMove" => check_vector(op_el, "Position")?,
                "RelativeMove" => check_vector(op_el, "Translation")?,
                _ => {}
            }
        }

        if svc.name == "media" && matches!(spec.name, "CreateOSD" | "SetOSD") {
            check_osd(op_el, spec.name)?;
        }

        let mut parts = Vec::new();
        for c in &op_el.children {
            flatten(c, &c.local, &mut parts);
        }

        Ok(Handled {
            service: svc.name,
            op: spec.name,
            summary: parts.join(" "),
            response: envelope(&response_for(svc, spec.name, host)),
        })
    }

    /// PTZ vectors: PanTilt@x/@y and Zoom@x must be present and within the generic space
    /// range (-1..1, or 0..1 for an absolute zoom position).
    fn check_vector(op: &Element, label: &str) -> Result<(), Rejected> {
        let Some(v) = op.child(label) else {
            return Ok(());
        };
        let invalid = |m: String| reject(400, "s:Sender", &["ter:InvalidArgVal"], m);
        let missing = |m: String| {
            reject(
                400,
                "s:Sender",
                &["ter:InvalidArgVal", "ter:MissingAttr"],
                m,
            )
        };
        let pt = v.child("PanTilt");
        let zm = v.child("Zoom");
        if pt.is_none() && zm.is_none() {
            return Err(invalid(format!(
                "{label} needs a PanTilt and/or Zoom element"
            )));
        }
        let checks: [(&str, Option<&Element>, &[&str]); 2] =
            [("PanTilt", pt, &["x", "y"]), ("Zoom", zm, &["x"])];
        for (name, el, attrs) in checks {
            let Some(el) = el else { continue };
            for a in attrs {
                let raw = match el.attr(a) {
                    Some(r) => r,
                    None => {
                        return Err(missing(format!(
                            "{label}/{name} is missing attribute '{a}'"
                        )))
                    }
                };
                let lo = if label == "Position" && name == "Zoom" {
                    0.0
                } else {
                    -1.0
                };
                match raw.trim().parse::<f64>() {
                    Ok(x) if x.is_finite() && x >= lo && x <= 1.0 => {}
                    _ => {
                        return Err(invalid(format!(
                            "{label}/{name}@{a} must be a number in [{lo}, 1] (got '{raw}')"
                        )))
                    }
                }
            }
        }
        Ok(())
    }

    fn missing_arg(m: impl Into<String>) -> Rejected {
        reject(
            400,
            "s:Sender",
            &["ter:InvalidArgVal", "ter:MissingAttr"],
            m,
        )
    }

    /// Child element `name` of `parent` must exist and hold one of the `allowed` values.
    fn enum_child(
        parent: &Element,
        path: &str,
        name: &str,
        allowed: &[&str],
    ) -> Result<String, Rejected> {
        let Some(c) = parent.child(name) else {
            return Err(missing_arg(format!(
                "{path} is missing required element <{name}>"
            )));
        };
        let v = c.text();
        if allowed.contains(&v) {
            Ok(v.to_string())
        } else {
            Err(reject(
                400,
                "s:Sender",
                &["ter:InvalidArgVal"],
                format!(
                    "{path}/{name} must be one of {} (got '{v}')",
                    allowed.join("|")
                ),
            ))
        }
    }

    /// OSD overlays for CreateOSD / SetOSD, e.g. a date-and-time stamp:
    /// Type=Text, Position/Type, and a TextString whose Type is Plain|Date|Time|DateAndTime.
    fn check_osd(op: &Element, action: &str) -> Result<(), Rejected> {
        let Some(osd) = op.child("OSD") else {
            return Ok(());
        };
        if action == "SetOSD" && osd.attr("token").map_or(true, |t| t.trim().is_empty()) {
            return Err(missing_arg("SetOSD: OSD is missing its 'token' attribute"));
        }
        if osd
            .child("VideoSourceConfigurationToken")
            .map_or(true, |c| c.text().is_empty())
        {
            return Err(missing_arg(
                "OSD is missing required element <VideoSourceConfigurationToken>",
            ));
        }
        let kind = enum_child(osd, "OSD", "Type", &["Text", "Image", "Extended"])?;
        let Some(pos) = osd.child("Position") else {
            return Err(missing_arg("OSD is missing required element <Position>"));
        };
        enum_child(
            pos,
            "OSD/Position",
            "Type",
            &[
                "UpperLeft",
                "UpperRight",
                "LowerLeft",
                "LowerRight",
                "Custom",
            ],
        )?;
        if kind == "Text" {
            let Some(ts) = osd.child("TextString") else {
                return Err(missing_arg("OSD of Type Text needs a <TextString> element"));
            };
            let t = enum_child(
                ts,
                "OSD/TextString",
                "Type",
                &["Plain", "Date", "Time", "DateAndTime"],
            )?;
            if t == "Plain" && ts.child("PlainText").map_or(true, |c| c.text().is_empty()) {
                return Err(missing_arg("TextString of Type Plain needs <PlainText>"));
            }
        }
        Ok(())
    }

    /// Turn an element subtree into "Path/To/Leaf=text" and "Path@attr=value" strings.
    fn flatten(el: &Element, path: &str, out: &mut Vec<String>) {
        let start = out.len();
        for (n, v) in &el.attrs {
            if n == "xmlns" || n.starts_with("xmlns:") {
                continue;
            }
            out.push(format!("{path}@{n}={v}"));
        }
        if el.children.is_empty() {
            let t = el.text();
            if !t.is_empty() {
                out.push(format!("{path}={t}"));
            }
            if out.len() == start {
                out.push(path.to_string());
            }
        }
        for c in &el.children {
            flatten(c, &format!("{path}/{}", c.local), out);
        }
    }

    // ---------------------------------------------------------------------------------
    // Response building
    // ---------------------------------------------------------------------------------

    fn esc(s: &str) -> String {
        s.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('>', "&gt;")
            .replace('"', "&quot;")
    }

    fn envelope(body: &str) -> String {
        format!(
            concat!(
                r#"<?xml version="1.0" encoding="UTF-8"?>"#,
                r#"<s:Envelope xmlns:s="http://www.w3.org/2003/05/soap-envelope" "#,
                r#"xmlns:ter="http://www.onvif.org/ver10/error" "#,
                r#"xmlns:tt="http://www.onvif.org/ver10/schema">"#,
                "<s:Body>{}</s:Body></s:Envelope>"
            ),
            body
        )
    }

    fn fault(code: &str, subs: &[&str], reason: &str) -> String {
        let mut sub = String::new();
        for s in subs.iter().rev() {
            sub = format!("<s:Subcode><s:Value>{s}</s:Value>{sub}</s:Subcode>");
        }
        format!(
            "<s:Fault><s:Code><s:Value>{code}</s:Value>{sub}</s:Code>\
         <s:Reason><s:Text xml:lang=\"en\">{}</s:Text></s:Reason></s:Fault>",
            esc(reason)
        )
    }

    fn reject(status: u16, code: &str, subs: &[&str], reason: impl Into<String>) -> Rejected {
        let reason = reason.into();
        Rejected {
            status,
            body: envelope(&fault(code, subs, &reason)),
            reason,
        }
    }

    /// Strip the port from a Host header value ("cam:8080" -> "cam", "[::1]:80" -> "[::1]").
    fn hostname(host: &str) -> &str {
        match host.rsplit_once(':') {
            Some((h, port)) if !port.is_empty() && port.bytes().all(|b| b.is_ascii_digit()) => h,
            _ => host,
        }
    }

    fn response_for(svc: &Service, op: &str, host: &str) -> String {
        let (p, ns) = (svc.prefix, svc.ns);
        let h = esc(host);
        let inner = match (svc.name, op) {
            ("device", "GetSystemDateAndTime") => {
                let t = clock::now();
                format!(
                    "<tds:SystemDateAndTime><tt:DateTimeType>NTP</tt:DateTimeType>\
                 <tt:DaylightSavings>false</tt:DaylightSavings>\
                 <tt:TimeZone><tt:TZ>UTC0</tt:TZ></tt:TimeZone>\
                 <tt:UTCDateTime><tt:Time><tt:Hour>{}</tt:Hour><tt:Minute>{}</tt:Minute>\
                 <tt:Second>{}</tt:Second></tt:Time><tt:Date><tt:Year>{}</tt:Year>\
                 <tt:Month>{}</tt:Month><tt:Day>{}</tt:Day></tt:Date></tt:UTCDateTime>\
                 </tds:SystemDateAndTime>",
                    t.hour, t.min, t.sec, t.year, t.month, t.day
                )
            }
            ("device", "GetDeviceInformation") => "<tds:Manufacturer>ONVIF-SIM</tds:Manufacturer>\
             <tds:Model>Simulated Camera</tds:Model>\
             <tds:FirmwareVersion>0.1.0</tds:FirmwareVersion>\
             <tds:SerialNumber>SIM-0001</tds:SerialNumber>\
             <tds:HardwareId>sim-hw-1</tds:HardwareId>"
                .to_string(),
            ("device", "GetCapabilities") => format!(
                "<tds:Capabilities>\
             <tt:Device><tt:XAddr>http://{h}/onvif/device_service</tt:XAddr></tt:Device>\
             <tt:Events><tt:XAddr>http://{h}/onvif/events_service</tt:XAddr></tt:Events>\
             <tt:Imaging><tt:XAddr>http://{h}/onvif/imaging_service</tt:XAddr></tt:Imaging>\
             <tt:Media><tt:XAddr>http://{h}/onvif/media_service</tt:XAddr></tt:Media>\
             <tt:PTZ><tt:XAddr>http://{h}/onvif/ptz_service</tt:XAddr></tt:PTZ>\
             </tds:Capabilities>"
            ),
            ("media", "CreateOSD") => "<trt:OSDToken>OSD_1</trt:OSDToken>".to_string(),
            ("media", "GetProfiles") => "<trt:Profiles fixed=\"true\" token=\"Profile_1\">\
             <tt:Name>Profile_1</tt:Name></trt:Profiles>"
                .to_string(),
            ("media", "GetStreamUri") | ("media2", "GetStreamUri") => {
                let uri = format!("rtsp://{}:554/stream1", esc(hostname(host)));
                if svc.name == "media" {
                    format!(
                        "<trt:MediaUri><tt:Uri>{uri}</tt:Uri>\
                     <tt:InvalidAfterConnect>false</tt:InvalidAfterConnect>\
                     <tt:InvalidAfterReboot>false</tt:InvalidAfterReboot>\
                     <tt:Timeout>PT0S</tt:Timeout></trt:MediaUri>"
                    )
                } else {
                    format!("<tr2:Uri>{uri}</tr2:Uri>")
                }
            }
            _ => String::new(),
        };
        format!("<{p}:{op}Response xmlns:{p}=\"{ns}\">{inner}</{p}:{op}Response>")
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        const DEV: &str = "http://www.onvif.org/ver10/device/wsdl";
        const PTZ: &str = "http://www.onvif.org/ver20/ptz/wsdl";

        fn env(body: &str) -> String {
            format!(
                r#"<?xml version="1.0"?><s:Envelope xmlns:s="{SOAP12}"><s:Header/><s:Body>{body}</s:Body></s:Envelope>"#
            )
        }

        fn run(path: &str, body: &str) -> Result<Handled, Rejected> {
            process(path, "cam:8080", body.as_bytes())
        }

        fn ptz_move(velocity: &str) -> String {
            env(&format!(
                r#"<tptz:ContinuousMove xmlns:tptz="{PTZ}" xmlns:tt="http://www.onvif.org/ver10/schema"><tptz:ProfileToken>Profile_1</tptz:ProfileToken>
               <tptz:Velocity>{velocity}</tptz:Velocity></tptz:ContinuousMove>"#
            ))
        }

        #[test]
        fn accepts_get_device_information() {
            let r = run(
                "/onvif/device_service",
                &env(&format!(r#"<tds:GetDeviceInformation xmlns:tds="{DEV}"/>"#)),
            )
            .unwrap();
            assert_eq!((r.service, r.op), ("device", "GetDeviceInformation"));
            assert!(r.response.contains("<tds:Manufacturer>"));
        }

        #[test]
        fn accepts_ptz_and_summarises_parameters() {
            let r = run(
                "/onvif/ptz_service",
                &ptz_move(r#"<tt:PanTilt x="0.5" y="-0.25"/><tt:Zoom x="0"/>"#),
            )
            .unwrap();
            assert_eq!(r.op, "ContinuousMove");
            assert!(
                r.summary.contains("ProfileToken=Profile_1"),
                "{}",
                r.summary
            );
            assert!(
                r.summary.contains("Velocity/PanTilt@x=0.5"),
                "{}",
                r.summary
            );
            assert!(
                r.summary.contains("Velocity/PanTilt@y=-0.25"),
                "{}",
                r.summary
            );
        }

        #[test]
        fn rejects_missing_required_element() {
            let e = run(
                "/onvif/ptz_service",
                &env(&format!(r#"<tptz:Stop xmlns:tptz="{PTZ}"/>"#)),
            )
            .unwrap_err();
            assert_eq!(e.status, 400);
            assert!(e.body.contains("ter:MissingAttr"));
        }

        #[test]
        fn rejects_out_of_range_velocity() {
            let e = run(
                "/onvif/ptz_service",
                &ptz_move(r#"<tt:PanTilt x="2" y="0"/>"#),
            )
            .unwrap_err();
            assert!(e.reason.contains("PanTilt@x"), "{}", e.reason);
            let e = run(
                "/onvif/ptz_service",
                &ptz_move(r#"<tt:PanTilt x="abc" y="0"/>"#),
            )
            .unwrap_err();
            assert!(e.reason.contains("abc"), "{}", e.reason);
            let e = run("/onvif/ptz_service", &ptz_move(r#"<tt:PanTilt x="0"/>"#)).unwrap_err();
            assert!(e.body.contains("ter:MissingAttr"));
        }

        const MEDIA: &str = "http://www.onvif.org/ver10/media/wsdl";

        fn create_osd(inner: &str) -> String {
            env(&format!(
                r#"<trt:CreateOSD xmlns:trt="{MEDIA}" xmlns:tt="http://www.onvif.org/ver10/schema"><trt:OSD>{inner}</trt:OSD></trt:CreateOSD>"#
            ))
        }

        const TS_OSD: &str = r#"<tt:VideoSourceConfigurationToken>VideoSourceConfig_1</tt:VideoSourceConfigurationToken>
        <tt:Type>Text</tt:Type><tt:Position><tt:Type>UpperLeft</tt:Type></tt:Position>
        <tt:TextString><tt:Type>DateAndTime</tt:Type><tt:DateFormat>yyyy-MM-dd</tt:DateFormat>
        <tt:TimeFormat>HH:mm:ss</tt:TimeFormat></tt:TextString>"#;

        #[test]
        fn timestamp_osd_on_and_off() {
            let on = run("/onvif/media_service", &create_osd(TS_OSD)).unwrap();
            assert_eq!(on.op, "CreateOSD");
            assert!(
                on.summary.contains("OSD/TextString/Type=DateAndTime"),
                "{}",
                on.summary
            );
            assert!(on.response.contains("<trt:OSDToken>"));

            let off = run(
            "/onvif/media_service",
            &env(&format!(
                r#"<trt:DeleteOSD xmlns:trt="{MEDIA}"><trt:OSDToken>OSD_1</trt:OSDToken></trt:DeleteOSD>"#
            )),
        )
        .unwrap();
            assert_eq!(off.op, "DeleteOSD");
            assert!(off.summary.contains("OSDToken=OSD_1"));
        }

        #[test]
        fn rejects_bad_osd() {
            // wrong enum value
            let e = run(
                "/onvif/media_service",
                &create_osd(&TS_OSD.replace("DateAndTime", "Sometime")),
            )
            .unwrap_err();
            assert!(e.reason.contains("DateAndTime"), "{}", e.reason);
            // Text OSD without TextString
            let e = run(
            "/onvif/media_service",
            &create_osd(
                r#"<tt:VideoSourceConfigurationToken>v</tt:VideoSourceConfigurationToken><tt:Type>Text</tt:Type><tt:Position><tt:Type>UpperLeft</tt:Type></tt:Position>"#,
            ),
        )
        .unwrap_err();
            assert!(e.body.contains("ter:MissingAttr"));
            // DeleteOSD without a token
            let e = run(
                "/onvif/media_service",
                &env(&format!(r#"<trt:DeleteOSD xmlns:trt="{MEDIA}"/>"#)),
            )
            .unwrap_err();
            assert!(e.body.contains("ter:MissingAttr"));
        }

        #[test]
        fn rejects_unknown_action() {
            let e = run(
                "/onvif/device_service",
                &env(&format!(r#"<tds:SelfDestruct xmlns:tds="{DEV}"/>"#)),
            )
            .unwrap_err();
            assert!(e.body.contains("ter:ActionNotSupported"));
        }

        #[test]
        fn rejects_action_sent_to_wrong_service() {
            let e = run(
            "/onvif/device_service",
            &env(&format!(r#"<tptz:Stop xmlns:tptz="{PTZ}"><tptz:ProfileToken>p</tptz:ProfileToken></tptz:Stop>"#)),
        )
        .unwrap_err();
            assert!(e.reason.contains("ptz service"), "{}", e.reason);
        }

        #[test]
        fn rejects_soap11_malformed_and_unknown_path() {
            let soap11 = r#"<s:Envelope xmlns:s="http://schemas.xmlsoap.org/soap/envelope/"><s:Body/></s:Envelope>"#;
            let e = run("/onvif/device_service", soap11).unwrap_err();
            assert_eq!(e.status, 500);
            assert!(e.body.contains("s:VersionMismatch"));

            assert_eq!(
                run("/onvif/device_service", "<a><b></a>")
                    .unwrap_err()
                    .status,
                400
            );
            assert_eq!(run("/nope", &env("<x/>")).unwrap_err().status, 404);
            assert!(run("/onvif/device_service", &env("")).is_err()); // empty Body
        }
    }
}
