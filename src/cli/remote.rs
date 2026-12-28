//! Remote tokenizer fetching for the CLI.
//!
//! The same wasm runs in browsers, where tokenizer bytes come from `fetch()`
//! on the page. The WASI CLI has no host process to download files for it, so
//! when a tokenizer alias is not found locally it reads the tokenizer directly
//! from the site. wasm32-wasip1 has no socket API of its own; this uses the
//! WASIX socket calls wasmer provides with `--net`, plus rustls for HTTPS.
//! Browser instantiation supplies inert stubs for the wasix_32v1 imports and
//! never reaches this code.

use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};
use serde::Deserialize;
use std::io::{IsTerminal, Read, Write};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use wasix_net::TcpStream;

/// Site that serves `tkoc.wasm` and `tokenizers/<name>.json.gz`.
pub const DEFAULT_SITE: &str = "https://tkoc.pluv27.top";
/// Override the site for a different deployment (for example a local test).
const SITE_ENV: &str = "TKOC_SITE";
const MAX_REDIRECTS: usize = 5;
const TIMEOUT_SECS: u64 = 30;

/// True for an explicit HTTP(S) URL rather than a bare tokenizer alias.
pub fn is_url(spec: &str) -> bool {
    spec.starts_with("http://") || spec.starts_with("https://")
}

/// Site origin used for tokenizers and the catalog.
pub fn site() -> String {
    std::env::var(SITE_ENV)
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| DEFAULT_SITE.to_string())
}

/// URL of the catalog used by `--tokenizer interactive`.
pub fn catalog_url() -> String {
    format!("{}/tokenizers/catalog.json", site())
}

#[derive(Clone, Deserialize)]
pub struct Catalog {
    #[serde(default)]
    pub providers: Vec<CatalogProvider>,
}

#[derive(Clone, Deserialize)]
pub struct CatalogProvider {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub models: Vec<CatalogModel>,
}

#[derive(Clone, Deserialize)]
pub struct CatalogModel {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub path: String,
    #[serde(rename = "defaultChecked", default)]
    pub default_checked: bool,
}

impl Catalog {
    /// Finds the catalog model matching a CLI alias (id or display name,
    /// with or without the `.json`/`.json.gz` suffix).
    pub fn model_for_alias(&self, spec: &str) -> Option<&CatalogModel> {
        let file_name = spec.rsplit('/').next().unwrap_or(spec);
        let wanted = strip_tokenizer_suffix(file_name).trim();
        for provider in &self.providers {
            for model in &provider.models {
                if model.id.trim() == wanted || model.name.trim() == wanted {
                    return Some(model);
                }
            }
        }
        None
    }
}

static CATALOG_CACHE: OnceLock<Mutex<Option<Arc<Catalog>>>> = OnceLock::new();

/// Fetch and cache the site catalog. The cache is used both by interactive
/// selection and by alias resolution for models that share a tokenizer file.
pub fn load_catalog() -> Result<Arc<Catalog>, String> {
    let cache = CATALOG_CACHE.get_or_init(|| Mutex::new(None));
    if let Some(catalog) = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
    {
        return Ok(catalog);
    }
    let url = catalog_url();
    let data = fetch(&url)
        .map_err(|error| format!("cannot fetch catalog from {url}: {error}"))?;
    let catalog: Catalog = serde_json::from_slice(&data)
        .map_err(|error| format!("invalid catalog {url}: {error}"))?;
    let catalog = Arc::new(catalog);
    *cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(catalog.clone());
    Ok(catalog)
}

/// URL for a tokenizer alias, resolving model entries that share a gzip file
/// through the site catalog. Falls back to the conventional file name if the
/// catalog cannot be read.
pub fn resolved_tokenizer_url(spec: &str) -> String {
    if is_url(spec) {
        return spec.to_string();
    }
    if let Ok(catalog) = load_catalog() {
        if let Some(model) = catalog.model_for_alias(spec) {
            let path = model.path.trim_start_matches('/');
            if !path.is_empty() {
                return format!("{}/{path}", site());
            }
        }
    }
    tokenizer_url(spec)
}

/// URL for a tokenizer alias (or the explicit URL itself).
pub fn tokenizer_url(spec: &str) -> String {
    if is_url(spec) {
        return spec.to_string();
    }
    let site = site();
    let file = if spec.ends_with(".json.gz") {
        spec.to_string()
    } else if spec.ends_with(".json") {
        format!("{spec}.gz")
    } else {
        format!("{spec}.json.gz")
    };
    format!("{site}/tokenizers/{file}")
}

/// Column name for a remotely loaded tokenizer.
pub fn display_name(spec: &str, url: &str) -> String {
    let candidate = if is_url(spec) {
        url.split(['?', '#'])
            .next()
            .unwrap_or(url)
            .rsplit('/')
            .next()
            .unwrap_or("")
    } else {
        spec.rsplit('/').next().unwrap_or(spec)
    };
    let name = strip_tokenizer_suffix(candidate);
    if name.is_empty() {
        spec.to_string()
    } else {
        name.to_string()
    }
}

fn strip_tokenizer_suffix(name: &str) -> &str {
    name.strip_suffix(".json.gz")
        .or_else(|| name.strip_suffix(".json"))
        .unwrap_or(name)
}

struct UrlParts {
    scheme: String,
    host: String,
    port: u16,
    path: String,
}

fn parse_url(raw: &str) -> Result<UrlParts, String> {
    let (scheme, rest) = raw
        .split_once("://")
        .ok_or_else(|| format!("not an HTTP(S) URL: {raw}"))?;
    let scheme = scheme.to_ascii_lowercase();
    let default_port = match scheme.as_str() {
        "http" => 80u16,
        "https" => 443u16,
        _ => return Err(format!("unsupported URL scheme: {scheme}")),
    };
    let (authority, mut path) = match rest.find('/') {
        Some(index) => (&rest[..index], rest[index..].to_string()),
        None => (rest, "/".to_string()),
    };
    if let Some(index) = path.find('#') {
        path.truncate(index);
    }
    let authority_clean = authority.rsplit('@').next().unwrap_or(authority);
    if authority_clean.is_empty() {
        return Err(format!("missing host in URL: {raw}"));
    }
    let (host, port) = if let Some(rest) = authority_clean.strip_prefix('[') {
        let (host, after) = rest
            .split_once(']')
            .ok_or_else(|| format!("bad IPv6 host in URL: {raw}"))?;
        let port = match after.strip_prefix(':') {
            Some(value) => value
                .parse::<u16>()
                .map_err(|_| format!("bad port in URL: {raw}"))?,
            None => default_port,
        };
        (host.to_string(), port)
    } else if let Some((host, value)) = authority_clean.rsplit_once(':') {
        if !value.is_empty() && value.chars().all(|ch| ch.is_ascii_digit()) {
            let port = value
                .parse::<u16>()
                .map_err(|_| format!("bad port in URL: {raw}"))?;
            (host.to_string(), port)
        } else {
            (authority_clean.to_string(), default_port)
        }
    } else {
        (authority_clean.to_string(), default_port)
    };
    if host.is_empty() {
        return Err(format!("missing host in URL: {raw}"));
    }
    Ok(UrlParts {
        scheme,
        host,
        port,
        path,
    })
}

fn authority(parts: &UrlParts) -> String {
    let default_port = if parts.scheme == "https" { 443 } else { 80 };
    let host = if parts.host.contains(':') {
        format!("[{}]", parts.host)
    } else {
        parts.host.clone()
    };
    if parts.port == default_port {
        host
    } else {
        format!("{host}:{}", parts.port)
    }
}

/// Download a tokenizer (or any small JSON file) from an HTTP(S) URL.
pub fn fetch(url: &str) -> Result<Vec<u8>, String> {
    fetch_impl(url, None)
}

/// Download a tokenizer and draw its progress on stderr. Progress never goes
/// to stdout, so the generated report stays clean and copyable.
pub fn fetch_with_progress(url: &str, label: &str) -> Result<Vec<u8>, String> {
    let mut progress = DownloadProgress::new(label);
    fetch_impl(url, Some(&mut progress))
}

fn fetch_impl(url: &str, mut progress: Option<&mut DownloadProgress>) -> Result<Vec<u8>, String> {
    let mut current = url.to_string();
    for _ in 0..=MAX_REDIRECTS {
        let parts = parse_url(&current)?;
        let response = fetch_once(&parts, progress.as_deref_mut())?;
        if matches!(response.status, 301 | 302 | 303 | 307 | 308) {
            match response.location {
                Some(location) => {
                    current = redirect_url(&parts, &location)?;
                    continue;
                }
                None => return Err(format!("HTTP {} without Location from {current}", response.status)),
            }
        }
        if response.status != 200 {
            return Err(format!("HTTP {} from {current}", response.status));
        }
        return Ok(response.body);
    }
    Err(format!("too many redirects fetching {url}"))
}

struct Response {
    status: u16,
    location: Option<String>,
    body: Vec<u8>,
}

const PROGRESS_BAR_WIDTH: usize = 14;
const PROGRESS_LABEL_WIDTH: usize = 20;

struct DownloadProgress {
    label: String,
    tty: bool,
    started: bool,
    finished: bool,
    total: Option<usize>,
    last_update: Instant,
}

impl DownloadProgress {
    fn new(label: &str) -> Self {
        Self {
            label: label.to_string(),
            tty: std::io::stderr().is_terminal(),
            started: false,
            finished: false,
            total: None,
            last_update: Instant::now(),
        }
    }

    fn start(&mut self, total: Option<usize>) {
        if self.started {
            return;
        }
        self.started = true;
        self.total = total;
        if self.tty {
            self.render(0);
            self.last_update = Instant::now();
        } else {
            eprintln!("tkoc: downloading tokenizer {} ...", self.label);
            let _ = std::io::stderr().flush();
        }
    }

    fn update(&mut self, loaded: usize) {
        if !self.started || !self.tty || self.finished {
            return;
        }
        let now = Instant::now();
        if now.duration_since(self.last_update) >= Duration::from_millis(80) {
            self.render(loaded);
            self.last_update = now;
        }
    }

    fn finish(&mut self, loaded: usize) {
        if !self.started || self.finished {
            return;
        }
        if self.tty {
            self.render(loaded);
            eprintln!();
        } else {
            eprintln!(
                "tkoc: downloaded tokenizer {} ({:.1} MiB)",
                self.label,
                bytes_to_mib(loaded)
            );
        }
        self.finished = true;
        let _ = std::io::stderr().flush();
    }

    fn render(&self, loaded: usize) {
        let label = shorten_label(&self.label, PROGRESS_LABEL_WIDTH);
        if let Some(total) = self.total.filter(|total| *total > 0) {
            let clamped = loaded.min(total);
            let ratio = clamped as f64 / total as f64;
            let filled = (ratio * PROGRESS_BAR_WIDTH as f64).round() as usize;
            let bar = format!(
                "{}{}",
                "#".repeat(filled.min(PROGRESS_BAR_WIDTH)),
                "-".repeat(PROGRESS_BAR_WIDTH.saturating_sub(filled))
            );
            eprint!(
                "\rtkoc: {label} [{bar}] {:>3.0}% {:>5.1}/{:>5.1} MiB",
                ratio * 100.0,
                bytes_to_mib(clamped),
                bytes_to_mib(total)
            );
        } else {
            eprint!("\rtkoc: {label} {:>5.1} MiB", bytes_to_mib(loaded));
        }
        let _ = std::io::stderr().flush();
    }
}

impl Drop for DownloadProgress {
    fn drop(&mut self) {
        if self.started && !self.finished && self.tty {
            eprintln!();
            let _ = std::io::stderr().flush();
        }
    }
}

fn bytes_to_mib(bytes: usize) -> f64 {
    bytes as f64 / (1024.0 * 1024.0)
}

fn shorten_label(label: &str, width: usize) -> String {
    if label.chars().count() <= width {
        label.to_string()
    } else {
        format!("{}...", label.chars().take(width.saturating_sub(3)).collect::<String>())
    }
}

#[allow(deprecated)] // rustls deprecates ring in favour of PQ suites; ring is what builds for wasm32-wasip1.
fn fetch_once(
    parts: &UrlParts,
    mut progress: Option<&mut DownloadProgress>,
) -> Result<Response, String> {
    // Wasmer's host network can return from connect before a non-blocking TCP
    // handshake completes (wasmerio/wasmer#6897). Windows keeps failing on the
    // first write even when the peer address looks ready. Retry on that
    // specific error, delaying after reconnecting so the handshake can finish.
    let delays = [0u64, 150, 400, 800];
    let mut last_error = String::new();
    for (attempt, delay_ms) in delays.iter().enumerate() {
        match fetch_once_attempt(parts, progress.as_deref_mut(), Duration::from_millis(*delay_ms)) {
            Ok(response) => return Ok(response),
            Err(error) if is_socket_not_connected(&error) && attempt + 1 < delays.len() => {
                last_error = error;
            }
            Err(error) => return Err(error),
        }
    }
    Err(last_error)
}

fn is_socket_not_connected(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    error.contains("socket not connected")
        || error.contains("os error 53")
        || error.contains("wsaenotconn")
}

fn fetch_once_attempt(
    parts: &UrlParts,
    progress: Option<&mut DownloadProgress>,
    connect_delay: Duration,
) -> Result<Response, String> {
    let tcp = TcpStream::connect((parts.host.as_str(), parts.port)).map_err(|error| {
        format!(
            "cannot connect to {}:{}: {error} (network access needs `wasmer run --net`)",
            parts.host, parts.port
        )
    })?;
    wait_until_connected(&tcp, parts)?;
    if !connect_delay.is_zero() {
        std::thread::sleep(connect_delay);
    }
    let timeout = Some(Duration::from_secs(TIMEOUT_SECS));
    let _ = tcp.set_read_timeout(timeout);
    let _ = tcp.set_write_timeout(timeout);

    if parts.scheme == "https" {
        let mut roots = RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        let provider = rustls::crypto::ring::default_provider();
        let config = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_safe_default_protocol_versions()
            .map_err(|error| format!("TLS configuration failed: {error}"))?
            .with_root_certificates(roots)
            .with_no_client_auth();
        let server_name = ServerName::try_from(parts.host.clone())
            .map_err(|error| format!("bad TLS server name {}: {error}", parts.host))?;
        let connection = ClientConnection::new(Arc::new(config), server_name)
            .map_err(|error| format!("TLS connection failed: {error}"))?;
        let mut stream = StreamOwned::new(connection, tcp);
        read_request(&mut stream, parts, progress)
    } else {
        let mut stream = tcp;
        read_request(&mut stream, parts, progress)
    }
}

/// Wasmer's WASIX host network may return from `connect` while a non-blocking
/// TCP handshake is still in progress (wasmerio/wasmer#6897, especially on
/// Windows), so the first TLS write can fail with ENOTCONN. Poll the peer
/// address until the connection is actually established.
fn wait_until_connected(tcp: &TcpStream, parts: &UrlParts) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if tcp.peer_addr().is_ok() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(format!(
                "cannot connect to {}:{}: socket did not become connected (network access needs `wasmer run --net`)",
                parts.host, parts.port
            ));
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn read_request(
    stream: &mut (impl Read + Write),
    parts: &UrlParts,
    mut progress: Option<&mut DownloadProgress>,
) -> Result<Response, String> {
    let path = if parts.path.is_empty() { "/" } else { &parts.path };
    let request = format!(
        "GET {path} HTTP/1.1\r\nHost: {}\r\nUser-Agent: tkoc/{}\r\nAccept: application/json\r\nAccept-Encoding: identity\r\nConnection: close\r\n\r\n",
        authority(parts),
        env!("CARGO_PKG_VERSION")
    );
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("failed to send HTTP request: {error}"))?;
    stream
        .flush()
        .map_err(|error| format!("failed to send HTTP request: {error}"))?;
    let mut raw = Vec::new();
    let split = loop {
        if let Some(index) = raw.windows(4).position(|window| window == b"\r\n\r\n") {
            break index;
        }
        if raw.len() > MAX_HEADER_BYTES {
            return Err("HTTP response headers too large".to_string());
        }
        let mut chunk = [0u8; 4096];
        let read = stream
            .read(&mut chunk)
            .map_err(|error| format!("failed to read HTTP response: {error}"))?;
        if read == 0 {
            return Err("HTTP response ended before the headers were complete".to_string());
        }
        raw.extend_from_slice(&chunk[..read]);
    };
    if split > MAX_HEADER_BYTES {
        return Err("HTTP response headers too large".to_string());
    }
    let head = parse_head(&String::from_utf8_lossy(&raw[..split]))?;
    let mut body = raw[split + 4..].to_vec();
    if let Some(progress) = progress.as_deref_mut() {
        if head.status == 200 {
            progress.start(head.content_length);
            progress.update(body.len());
        }
    }
    if head.chunked || head.content_length.is_none() {
        // Chunked and close-delimited responses end at EOF. Vercel (and other
        // edge proxies) close TLS without close_notify; chunk decoding below
        // and the callers still detect a short body.
        loop {
            let mut chunk = [0u8; 8192];
            match stream.read(&mut chunk) {
                Ok(0) => break,
                Ok(read) => {
                    body.extend_from_slice(&chunk[..read]);
                    if let Some(progress) = progress.as_deref_mut() {
                        progress.update(body.len());
                    }
                }
                Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => break,
                Err(error) => return Err(format!("failed to read HTTP response: {error}")),
            }
        }
    } else if let Some(length) = head.content_length {
        // Trust Content-Length: stop at the end of the body instead of reading
        // until the server closes the TLS connection.
        while body.len() < length {
            let mut chunk = [0u8; 8192];
            let want = (length - body.len()).min(chunk.len());
            let read = stream
                .read(&mut chunk[..want])
                .map_err(|error| format!("failed to read HTTP response: {error}"))?;
            if read == 0 {
                return Err(format!(
                    "truncated HTTP response: expected {length} bytes, got {}",
                    body.len()
                ));
            }
            body.extend_from_slice(&chunk[..read]);
            if let Some(progress) = progress.as_deref_mut() {
                progress.update(body.len().min(length));
            }
        }
        body.truncate(length);
    }
    let body = if head.chunked {
        decode_chunked(&body)?
    } else {
        body
    };
    if let Some(progress) = progress.as_deref_mut() {
        progress.update(body.len());
        progress.finish(body.len());
    }
    Ok(Response {
        status: head.status,
        location: head.location,
        body,
    })
}

const MAX_HEADER_BYTES: usize = 64 * 1024;

struct ResponseHead {
    status: u16,
    location: Option<String>,
    chunked: bool,
    content_length: Option<usize>,
}

fn parse_head(head: &str) -> Result<ResponseHead, String> {
    let mut lines = head.split("\r\n");
    let status_line = lines.next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| format!("invalid HTTP status line: {status_line}"))?;
    let mut location = None;
    let mut chunked = false;
    let mut content_length = None;
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        let value = value.trim();
        match name.as_str() {
            "location" => location = Some(value.to_string()),
            "transfer-encoding" if value.to_ascii_lowercase().contains("chunked") => chunked = true,
            "content-length" => content_length = value.parse::<usize>().ok(),
            _ => {}
        }
    }
    Ok(ResponseHead {
        status,
        location,
        chunked,
        content_length,
    })
}

fn parse_response(raw: &[u8]) -> Result<Response, String> {
    let split = raw
        .windows(4)
        .position(|window| window == b"\r\n\r\n")
        .ok_or_else(|| "HTTP response has no header terminator".to_string())?;
    let head = parse_head(&String::from_utf8_lossy(&raw[..split]))?;
    let body = &raw[split + 4..];
    let body = if head.chunked {
        decode_chunked(body)?
    } else if let Some(length) = head.content_length {
        if body.len() < length {
            return Err(format!(
                "truncated HTTP response: expected {length} bytes, got {}",
                body.len()
            ));
        }
        body[..length].to_vec()
    } else {
        body.to_vec()
    };
    Ok(Response {
        status: head.status,
        location: head.location,
        body,
    })
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|window| window == b"\r\n")
            .ok_or_else(|| "truncated chunked response".to_string())?;
        let line = std::str::from_utf8(&body[..line_end])
            .map_err(|_| "invalid chunk size line".to_string())?;
        let size_text = line.split(';').next().unwrap_or("").trim();
        let size = usize::from_str_radix(size_text, 16)
            .map_err(|_| format!("invalid chunk size: {size_text}"))?;
        body = &body[line_end + 2..];
        if size == 0 {
            break;
        }
        if body.len() < size + 2 {
            return Err("truncated chunked response".to_string());
        }
        out.extend_from_slice(&body[..size]);
        body = &body[size + 2..];
    }
    Ok(out)
}

fn redirect_url(parts: &UrlParts, location: &str) -> Result<String, String> {
    let location = location.trim();
    if location.starts_with("http://") || location.starts_with("https://") {
        return Ok(location.to_string());
    }
    if let Some(rest) = location.strip_prefix("//") {
        return Ok(format!("{}://{rest}", parts.scheme));
    }
    let host = authority(parts);
    if let Some(rest) = location.strip_prefix('/') {
        return Ok(format!("{}://{host}/{rest}", parts.scheme));
    }
    let base = parts.path.rsplit('/').next().unwrap_or("");
    let path = parts.path.strip_suffix(base).unwrap_or(&parts.path);
    Ok(format!("{}://{host}{path}{location}", parts.scheme))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_site_urls_for_aliases_and_keeps_explicit_urls() {
        assert_eq!(
            tokenizer_url("deepseek-v4.1-flash"),
            format!("{DEFAULT_SITE}/tokenizers/deepseek-v4.1-flash.json.gz")
        );
        assert_eq!(
            tokenizer_url("deepseek-v4.1-flash.json"),
            format!("{DEFAULT_SITE}/tokenizers/deepseek-v4.1-flash.json.gz")
        );
        assert_eq!(
            tokenizer_url("deepseek-v4.1-flash.json.gz"),
            format!("{DEFAULT_SITE}/tokenizers/deepseek-v4.1-flash.json.gz")
        );
        assert_eq!(
            tokenizer_url("http://127.0.0.1:8788/tokenizers/a.json"),
            "http://127.0.0.1:8788/tokenizers/a.json"
        );
    }

    #[test]
    fn names_remote_tokenizers_from_the_url() {
        assert_eq!(
            display_name("deepseek-v4.1-flash", &format!("{DEFAULT_SITE}/tokenizers/deepseek-v4.1-flash.json.gz")),
            "deepseek-v4.1-flash"
        );
        assert_eq!(
            display_name("https://example.test/x/with.ext.json?raw=1", "https://example.test/x/with.ext.json?raw=1"),
            "with.ext"
        );
        assert_eq!(
            display_name("https://example.test/x/with.ext.json.gz?raw=1", "https://example.test/x/with.ext.json.gz?raw=1"),
            "with.ext"
        );
    }

    #[test]
    fn resolves_model_aliases_to_shared_catalog_paths() {
        let catalog: Catalog = serde_json::from_str(
            r#"{"providers":[{"name":"Qwen","models":[{"id":"qwen3.5-9b","name":"qwen3.5-9b","path":"tokenizers/qwen3.5+qwen3.6.json.gz"},{"id":"qwen3.5-4b","name":"qwen3.5-4b","path":"tokenizers/qwen3.5+qwen3.6.json.gz"}]}]}"#,
        )
        .expect("parse catalog");
        assert_eq!(
            catalog.model_for_alias("qwen3.5-9b").map(|model| model.path.as_str()),
            Some("tokenizers/qwen3.5+qwen3.6.json.gz")
        );
        assert_eq!(
            catalog.model_for_alias("qwen3.5-4b.json.gz").map(|model| model.path.as_str()),
            Some("tokenizers/qwen3.5+qwen3.6.json.gz")
        );
        assert!(catalog.model_for_alias("unknown").is_none());
    }

    #[test]
    fn parses_urls_and_redirects() {
        let parts = parse_url("https://example.com:8443/a/b.json?x=1#frag").expect("url");
        assert_eq!(parts.scheme, "https");
        assert_eq!(parts.host, "example.com");
        assert_eq!(parts.port, 8443);
        assert_eq!(parts.path, "/a/b.json?x=1");
        assert_eq!(authority(&parts), "example.com:8443");
        assert_eq!(
            redirect_url(&parts, "/tokenizers/other.json").expect("redirect"),
            "https://example.com:8443/tokenizers/other.json"
        );
        assert_eq!(
            redirect_url(&parts, "other.json").expect("relative redirect"),
            "https://example.com:8443/a/other.json"
        );
    }

    #[test]
    fn decodes_chunked_and_length_bodies() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n2\r\nef\r\n0\r\n\r\n";
        assert_eq!(parse_response(raw).expect("response").body, b"abcdef");
        let raw = b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\nabcdef";
        assert_eq!(parse_response(raw).expect("response").body, b"abc");
        let raw = b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
        assert_eq!(parse_response(raw).expect("response").status, 404);
        let truncated = b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nabc";
        assert!(parse_response(truncated).is_err());
    }

    struct MockStream {
        response: Vec<u8>,
        offset: usize,
        written: Vec<u8>,
    }

    impl Read for MockStream {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            if self.offset >= self.response.len() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    "peer closed TLS without close_notify",
                ));
            }
            let n = (self.response.len() - self.offset).min(buf.len()).min(7);
            buf[..n].copy_from_slice(&self.response[self.offset..self.offset + n]);
            self.offset += n;
            Ok(n)
        }
    }

    impl Write for MockStream {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.written.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    fn mock(response: &[u8]) -> MockStream {
        MockStream {
            response: response.to_vec(),
            offset: 0,
            written: Vec::new(),
        }
    }

    #[test]
    fn fixed_length_response_does_not_wait_for_tls_eof() {
        let mut stream = mock(b"HTTP/1.1 200 OK\r\nContent-Length: 5\r\n\r\nhello");
        let parts = parse_url("http://example.test/tokenizer.json").expect("url");
        let response = read_request(&mut stream, &parts, None).expect("response");
        assert_eq!(response.status, 200);
        assert_eq!(response.body, b"hello");
        assert!(String::from_utf8_lossy(&stream.written)
            .starts_with("GET /tokenizer.json HTTP/1.1\r\n"));
    }

    #[test]
    fn chunked_response_tolerates_a_missing_close_notify() {
        let raw = b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\nabcd\r\n2\r\nef\r\n0\r\n\r\n";
        let mut stream = mock(raw);
        let parts = parse_url("http://example.test/x").expect("url");
        let response = read_request(&mut stream, &parts, None).expect("response");
        assert_eq!(response.body, b"abcdef");
    }
}
