// SPDX-License-Identifier: GPL-3.0-only
//! A thin client for Crafty Controller 4's REST API v2 (CraftyApi.kt). HTTPS by default, or the one
//! self-signed certificate the user confirmed by its fingerprint; plain HTTP only for a panel the user
//! accepted after the warning. Redirects are only followed on the same server (and never from HTTPS to
//! HTTP), so the token, the password and request bodies never go anywhere else.

pub mod sent_on;
pub mod dial;
pub mod md5;
pub mod models;
pub mod props;
pub mod socket;
pub mod tls;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use serde_json::{json, Value};

use crate::i18n::{f, t};
use models::*;

#[derive(Clone, Debug)]
pub struct CraftyError {
    /// HTTP status, or 0 for a network failure.
    pub code: u16,
    /// Crafty's error code ("NOT_AUTHORIZED") or ours ("NETWORK", "CERT", "CERT_CHANGED", "LOCKED", ...).
    pub kind: String,
    pub message: String,
}

impl std::fmt::Display for CraftyError {
    fn fmt(&self, fm: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(fm, "{}", self.message)
    }
}

impl CraftyError {
    pub fn new(code: u16, kind: &str, message: impl Into<String>) -> Self {
        Self { code, kind: kind.into(), message: message.into() }
    }
    /// Crafty itself refused the login (a 401 of a proxy or VPN page in between has our own "HTTP_401").
    pub fn login_refused(&self) -> bool {
        self.code == 401 && !self.kind.starts_with("HTTP_")
    }
    /// Crafty's 403 for an expired or invalid token, a disabled account and a failed check of the token alike. (A missing right
    /// is NOT_AUTHORIZED.) It may be over again, so the login stays.
    pub fn access_denied(&self) -> bool {
        self.code == 403 && self.kind == "ACCESS_DENIED"
    }
    /// The login isn't in the keyring any more: only signing in again helps.
    pub fn no_login(&self) -> bool {
        self.kind == "NO_LOGIN"
    }
    pub fn is_cert(&self) -> bool {
        self.kind == "CERT" || self.kind == "CERT_CHANGED"
    }
}

pub type R<T> = Result<T, CraftyError>;

/// Where the token comes from.
#[derive(Clone)]
pub enum Token {
    /// The token on screen: wiped while CraftyCtrl is locked (nothing is sent then).
    Live,
    /// A token given directly (signing in, background checks).
    Fixed(String),
    /// No token (signing in with a password).
    None,
}

#[derive(Clone)]
pub struct Api {
    pub base_url: String,
    token: Token,
}

/// What an answer with an error is, and whether Crafty itself refused the login: a 401 counts only in Crafty's own form.
fn error_of(code: u16, o: Option<&Obj>, detail: Option<&str>) -> CraftyError {
    let own = o.filter(|o| s(o, "status").as_deref() == Some("error")).and_then(|o| s(o, "error")).filter(|e| !e.is_empty());
    if code == 401 && own.is_none() {
        return CraftyError::new(code, "HTTP_401", t("Got a response that isn't from Crafty. Check the panel address."));
    }
    let err = o.and_then(|o| s(o, "error")).unwrap_or_else(|| format!("HTTP_{code}"));
    CraftyError::new(code, &err, describe_error(code, &err, detail))
}

const CERT_CHANGED: &str = "craftyctrl-pinned-certificate-changed";

fn describe_error(code: u16, err: &str, data: Option<&str>) -> String {
    let upper = err.to_uppercase();
    let base: String = if upper.contains("TOTP") || upper.contains("MFA") || upper.contains("2FA") {
        t("A valid 2FA code is required.").into()
    } else if upper.contains("CRED") || upper.contains("PASSWORD") || upper.contains("INCORRECT") {
        t("Wrong username or password.").into()
    } else if code == 401 {
        t("Not signed in, or the session expired.").into()
    } else if code == 403 || upper.contains("NOT_AUTHORIZED") {
        t("Crafty refused this — the key or user lacks permission.").into()
    } else if code == 404 {
        t("Not found. This Crafty version may not support it.").into()
    } else if code == 429 {
        t("Too many attempts. Wait a bit and try again.").into()
    } else if code >= 500 {
        t("Crafty hit an internal error.").into()
    } else {
        let s = err.replace('_', " ").to_lowercase();
        let mut c = s.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    };
    match data {
        Some(d) if !d.trim().is_empty() && d != err => format!("{base} ({d})"),
        _ => base,
    }
}

/// A failed connection as the app's own error.
fn network_error(e: &reqwest::Error) -> CraftyError {
    if let Some(said) = sent_on::message(e) {
        return CraftyError::new(0, "SENT_ON", said);
    }
    let mut text = String::new();
    let mut cur: Option<&dyn std::error::Error> = Some(e);
    while let Some(err) = cur {
        text.push_str(&format!("{err:?} {err} | "));
        cur = err.source();
    }
    if text.contains(tls::PIN_MISMATCH) || text.contains(CERT_CHANGED) {
        CraftyError::new(0, "CERT_CHANGED", t("The panel shows another certificate than the one you confirmed. Sign out and sign in again to check the new one."))
    } else if text.contains("InvalidCertificate") || text.contains("UnknownIssuer") || text.contains("certificate") || text.contains("NotValidForName") {
        CraftyError::new(0, "CERT", t("Secure connection failed — this phone doesn't trust the panel's certificate."))
    } else if text.contains("dns error") || text.contains("failed to lookup") || text.contains("Name or service not known") {
        CraftyError::new(0, "NETWORK", t("Can't find that host. Check the address and your connection."))
    } else if e.is_timeout() {
        CraftyError::new(0, "NETWORK", t("Crafty took too long to respond."))
    } else if e.is_connect() {
        CraftyError::new(0, "NETWORK", t("Couldn't connect. Is Crafty reachable from this network?"))
    } else if text.contains("redirect") {
        CraftyError::new(0, "NETWORK", f("Refused to send this request on to another server ({host}).", &[("host", &e.url().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default())]))
    } else {
        CraftyError::new(0, "NETWORK", t("Network error."))
    }
}

/// A change went out and no answer came: it may have been carried out ([CraftyError::kind]).
pub const NO_ANSWER: &str = "NO_ANSWER";

/// [network_error] for a change: only a connection that couldn't be made, or a redirect that was refused, says
/// that it wasn't carried out.
fn change_error(e: &reqwest::Error) -> CraftyError {
    let e2 = network_error(e);
    if e2.kind == "NETWORK" && !e.is_connect() && !e.is_redirect() && !e.is_builder() { CraftyError::new(0, NO_ANSWER, t("Crafty didn't answer, so it isn't known whether this was carried out. Check first before you do it again.")) } else { e2 }
}

/// An upload that Crafty didn't confirm.
fn upload_unknown() -> CraftyError {
    CraftyError::new(0, NO_ANSWER, t("Crafty didn't confirm that the file arrived, so this isn't known. Look in the folder before you upload it again."))
}

/// Only the same server: same scheme, host and port, or HTTP to HTTPS on the same host.
/// `changes`: for everything that isn't a GET ([sent_on]).
fn redirect_policy(changes: bool) -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(move |attempt| {
        if attempt.previous().len() > 5 {
            return attempt.error("too many redirects");
        }
        let Some(first) = attempt.previous().first() else { return attempt.stop() };
        let to = attempt.url();
        let same_host = to.host_str().map(|h| h.to_lowercase()) == first.host_str().map(|h| h.to_lowercase());
        let ok = same_host && ((to.scheme() == first.scheme() && to.port_or_known_default() == first.port_or_known_default()) || (first.scheme() == "http" && to.scheme() == "https"));
        if !ok {
            return attempt.error("redirect to another server refused");
        }
        match sent_on::refuse(&attempt).filter(|_| changes) {
            Some(e) => attempt.error(e),
            None => attempt.follow(),
        }
    })
}

/// The shared clients, per panel address and pinned certificate: (normal, downloads).
fn http_for(base: &str, download: bool, changes: bool) -> reqwest::Client {
    static CACHE: OnceLock<Mutex<HashMap<(String, String, bool, bool), reqwest::Client>>> = OnceLock::new();
    let pin = crate::data::trust::pin_for(base).unwrap_or_default();
    let key = (base.to_string(), pin.clone(), download, changes);
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(c) = cache.lock().unwrap().get(&key) {
        return c.clone();
    }
    let mut b = reqwest::Client::builder().referer(false)
        .user_agent(concat!("CraftyCtrl/", env!("CARGO_PKG_VERSION"), " (Linux)"))
        .redirect(redirect_policy(changes))
        .connect_timeout(Duration::from_secs(10));
    // Crafty puts an uploaded file together before it answers the last piece: with a large one that takes minutes. (A
    // connection that is gone shows by the keep-alive.)
    b = if download && changes { b.read_timeout(Duration::from_secs(600)).tcp_keepalive(Duration::from_secs(30)) } else if download { b.read_timeout(Duration::from_secs(60)) } else { b.read_timeout(Duration::from_secs(20)).timeout(Duration::from_secs(30)) };
    b = b.use_preconfigured_tls(tls::config(Some(&pin)));
    let c = b.build().expect("HTTP client");
    cache.lock().unwrap().insert(key, c.clone());
    c
}

/// Mojang and Crafty's download catalog are third parties: HTTPS only, no redirects.
pub fn third_party() -> reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder().referer(false)
            .user_agent(concat!("CraftyCtrl/", env!("CARGO_PKG_VERSION"), " (Linux)"))
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .use_preconfigured_tls(tls::config(None))
            .build()
            .expect("HTTP client")
    })
    .clone()
}

/// Accepts "crafty.example.com", "https://host/panel/dashboard", etc.
pub fn normalize_url(input: &str) -> String {
    let mut u = input.trim().to_string();
    let lower = u.to_lowercase();
    if !lower.starts_with("http://") && !lower.starts_with("https://") {
        u = format!("https://{u}");
    }
    let (scheme, rest) = u.split_once("://").unwrap_or(("https", &u));
    let scheme = scheme.to_lowercase();
    let host = rest.split('/').next().unwrap_or("");
    let path = &rest[host.len()..];
    let path = path.split("/panel/").next().unwrap_or("").split("/login").next().unwrap_or("");
    format!("{scheme}://{host}{path}").trim_end_matches('/').to_string()
}

fn strip_ansi(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' && it.peek() == Some(&'[') {
            it.next();
            while let Some(&n) = it.peek() {
                it.next();
                if n.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// One line, no control characters: a player name or message from the server can't add a second command.
pub fn one_line(command: &str) -> String {
    command.chars().map(|c| if c.is_control() || matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}') { ' ' } else { c }).collect()
}

/// The last part of [raw], without control characters; "upload.bin" if nothing usable is left.
pub fn safe_file_name(raw: &str) -> String {
    let last = raw.rsplit(['/', '\\']).next().unwrap_or("");
    let name: String = last
        .chars()
        .filter(|c| (*c as u32) >= 32 && *c as u32 != 127 && !matches!(c, '\u{85}' | '\u{2028}' | '\u{2029}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}'))
        .map(|c| if c == ':' { '_' } else { c })
        .collect();
    let name = name.trim_end_matches(['.', ' ']).trim().chars().take(200).collect::<String>();
    if name.is_empty() || name.chars().all(|c| c == '.' || c == ' ') { "upload.bin".into() } else { name }
}

impl Api {
    pub fn new(base_url: &str, token: Token) -> Self {
        Self { base_url: normalize_url(base_url), token }
    }

    /// The token for the next request. While CraftyCtrl is locked, requests from the screens wait until
    /// it's unlocked; nothing is sent meanwhile.
    async fn token(&self) -> R<Option<String>> {
        loop {
            match self.token_now() {
                // (Also when it was locked again this very moment.)
                Err(e) if e.kind == "LOCKED" => tokio::time::sleep(Duration::from_millis(250)).await,
                token => return token,
            }
        }
    }

    fn token_now(&self) -> R<Option<String>> {
        // Plain HTTP only for a panel the user accepted after the warning.
        if self.base_url.starts_with("http://") && !crate::data::trust::cleartext_accepted(&self.base_url) {
            let host = reqwest::Url::parse(&self.base_url).ok().and_then(|u| u.host_str().map(str::to_string)).unwrap_or_default();
            return Err(CraftyError::new(0, "CLEARTEXT", f("Blocked an unencrypted (HTTP) connection to {host}.", &[("host", &host)])));
        }
        match &self.token {
            Token::None => Ok(None),
            Token::Fixed(t0) => Ok(Some(t0.clone())),
            Token::Live => live_login(crate::data::lock::is_locked, crate::data::session::live_token),
        }
    }

    /// The token the next request would use, or None while locked (for the WebSocket).
    pub fn current_token(&self) -> Option<String> {
        self.token_now().ok().flatten()
    }

    fn http(&self, changes: bool) -> reqwest::Client {
        http_for(&self.base_url, false, changes)
    }

    fn url(&self, path: &str) -> R<reqwest::Url> {
        reqwest::Url::parse(&format!("{}/api/v2{path}", self.base_url)).map_err(|_| CraftyError::new(0, "BAD_URL", t("That panel address isn't a valid URL.")))
    }

    /// The window signs out when Crafty itself refused the login it uses.
    fn noted(&self, e: CraftyError) -> CraftyError {
        if e.login_refused() && matches!(self.token, Token::Live) {
            crate::data::session::report_unauthorized();
        }
        e
    }

    async fn send(&self, req: reqwest::RequestBuilder, change: bool) -> R<Value> {
        let failed = if change { change_error } else { network_error };
        let token = self.token().await?;
        let mut req = req.header("Accept", "application/json");
        if let Some(t0) = token {
            req = req.bearer_auth(t0);
        }
        let resp = req.send().await.map_err(|e| failed(&e))?;
        let code = resp.status().as_u16();
        let text = resp.text().await.map_err(|e| failed(&e))?;
        let root: Option<Value> = serde_json::from_str(&text).ok();
        let status_error = root.as_ref().and_then(|r| r.get("status")).and_then(|s| s.as_str()) == Some("error");
        if !(200..300).contains(&code) || status_error {
            let o = root.as_ref().and_then(|r| r.as_object());
            let data = o.and_then(|o| s(o, "error_data"));
            return Err(self.noted(error_of(code, o, data.as_deref())));
        }
        root.ok_or_else(|| CraftyError::new(code, "BAD_RESPONSE", t("Got a response that isn't from Crafty. Check the panel address.")))
    }

    async fn call(&self, method: reqwest::Method, path: &str, body: Option<Value>) -> R<Value> {
        let change = method != reqwest::Method::GET && path != "/auth/login";
        self.call_as(method, path, body, change).await
    }

    /// `change`: it does something in Crafty, so no answer means that this isn't known.
    async fn call_as(&self, method: reqwest::Method, path: &str, body: Option<Value>, change: bool) -> R<Value> {
        let url = self.url(path)?;
        let mut req = self.http(method != reqwest::Method::GET).request(method.clone(), url);
        match body {
            Some(b) => req = req.header("Content-Type", "application/json; charset=utf-8").body(serde_json::to_vec(&b).unwrap_or_default()),
            None if method != reqwest::Method::GET && method != reqwest::Method::DELETE => req = req.body(Vec::new()),
            None => {}
        }
        self.send(req, change).await
    }

    async fn get(&self, path: &str) -> R<Value> {
        self.call(reqwest::Method::GET, path, None).await
    }
    async fn post(&self, path: &str, body: Option<Value>) -> R<Value> {
        self.call(reqwest::Method::POST, path, body).await
    }
    async fn patch(&self, path: &str, body: Value) -> R<Value> {
        self.call(reqwest::Method::PATCH, path, Some(body)).await
    }
    async fn put(&self, path: &str, body: Value) -> R<Value> {
        self.call(reqwest::Method::PUT, path, Some(body)).await
    }
    async fn delete(&self, path: &str, body: Option<Value>) -> R<Value> {
        self.call(reqwest::Method::DELETE, path, body).await
    }

    /// Status code and body of an authenticated GET; code 0 means a network failure.
    async fn get_raw(&self, path: &str, api_prefix: bool) -> R<(u16, String)> {
        let token = self.token().await?;
        let prefix = if api_prefix { "/api/v2" } else { "" };
        let Ok(url) = reqwest::Url::parse(&format!("{}{prefix}{path}", self.base_url)) else { return Ok((0, t("Invalid URL").into())) };
        let mut req = self.http(false).get(url).header("Accept", "application/json");
        if let Some(t0) = token {
            req = req.bearer_auth(t0);
        }
        match req.send().await {
            Ok(r) => {
                let code = r.status().as_u16();
                Ok((code, r.text().await.unwrap_or_default()))
            }
            Err(e) => Ok((0, network_error(&e).message)),
        }
    }

    // ------------------------------------------------------------ servers

    pub async fn servers(&self) -> R<Vec<ServerSummary>> {
        Ok(data_array(&self.get("/servers").await?).iter().filter_map(|v| v.as_object().and_then(ServerSummary::from)).collect())
    }

    pub async fn server_info(&self, id: &str) -> R<Option<ServerSummary>> {
        let v = self.get(&format!("/servers/{id}")).await?;
        Ok(v.get("data").and_then(|d| d.as_object()).and_then(ServerSummary::from))
    }

    pub async fn create_server(&self, body: Value) -> R<String> {
        let v = self.post("/servers", Some(body)).await?;
        let d = v.get("data").and_then(|d| d.as_object());
        d.and_then(|d| s(d, "new_server_id").or_else(|| s(d, "new_server_uuid"))).ok_or_else(|| CraftyError::new(0, "NO_ID", t("Crafty created the server but didn't say which one it is. Pull to refresh the list.")))
    }

    pub async fn delete_server(&self, id: &str, delete_files: bool) -> R<()> {
        self.delete(&format!("/servers/{id}{}", if delete_files { "?files=true" } else { "" }), None).await.map(|_| ())
    }

    /// Version when the stats ping reports none: Prometheus metrics, the console's startup line, the jar name.
    pub async fn version_fallback(&self, id: &str, executable: Option<&str>) -> Option<String> {
        if let Ok((200, body)) = self.get_raw(&format!("/metrics/servers/{id}"), false).await {
            if let Some(p) = body.find("Minecraft_Version_info{") {
                let rest = &body[p..];
                if let Some(v) = rest.split("version=\"").nth(1).and_then(|x| x.split('"').next()) {
                    let v = v.trim();
                    if !v.is_empty() && !v.eq_ignore_ascii_case("false") && !v.eq_ignore_ascii_case("none") {
                        return Some(v.to_string());
                    }
                }
            }
        }
        if let Ok(lines) = self.logs(id).await {
            for line in lines.iter().rev() {
                let lower = line.to_ascii_lowercase(); // same byte offsets as line
                if let Some(p) = lower.find("version") {
                    let after = line[p + 7..].trim_start_matches(':').trim_start();
                    let after = after.strip_prefix('v').unwrap_or(after);
                    let ver: String = after.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
                    let ver = ver.trim_end_matches('.');
                    if ver.contains('.') && ver.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
                        return Some(ver.to_string());
                    }
                }
            }
        }
        version_from_jar(executable)
    }

    pub async fn history(&self, id: &str) -> R<Vec<HistoryPoint>> {
        Ok(parse_history(&self.get(&format!("/servers/{id}/history")).await?))
    }

    /// Host CPU/RAM/disk: /crafty/stats, else the Prometheus endpoint.
    pub async fn host_stats(&self) -> R<HostStats> {
        let mut trouble = None;
        let first = match self.get("/crafty/stats").await {
            Ok(v) => Some(HostStats::from_json(&v)),
            Err(e) if e.code == 401 || e.no_login() => return Err(e),
            Err(e) => {
                // A server that is restarting or can't be reached has not refused anything.
                trouble = Some(e).filter(|e| e.code == 0 || e.code >= 500);
                None
            }
        };
        if let Some(h) = first.filter(|h| !h.is_empty()) {
            return Ok(h);
        }
        let (code, body) = self.get_raw("/metrics/host", false).await?;
        if code == 200 {
            let m = HostStats::from_metrics(&body);
            if !m.is_empty() {
                return Ok(m);
            }
        }
        Err(trouble.unwrap_or_else(|| CraftyError::new(code, "HOST_STATS", t("Host stats need an account with full panel access."))))
    }

    /// Lists a folder or reads a file.
    pub async fn browse(&self, id: &str, path: &str) -> R<FileResult> {
        let at = format!("/servers/{id}/files");
        let ask = |body| self.call_as(reqwest::Method::POST, &at, Some(body), false);
        let root = match ask(json!({"page": "files", "path": path})).await {
            Err(e) if e.code == 400 => ask(json!({"path": path})).await?,
            other => other?,
        };
        Ok(parse_file_result(&root, path))
    }

    pub async fn save_file(&self, id: &str, path: &str, contents: &str) -> R<()> {
        self.patch(&format!("/servers/{id}/files"), json!({"path": path, "contents": contents, "overwrite": true})).await.map(|_| ())
    }

    pub async fn rename_entry(&self, id: &str, path: &str, new_name: &str) -> R<()> {
        self.patch(&format!("/servers/{id}/files/create"), json!({"path": path, "new_name": new_name})).await.map(|_| ())
    }

    pub async fn delete_entry(&self, id: &str, path: &str) -> R<()> {
        match self.delete(&format!("/servers/{id}/files"), Some(json!({"file_system_objects": [{"filename": path}]}))).await {
            Err(e) if e.code == 400 => self.delete(&format!("/servers/{id}/files"), Some(json!({"filename": path}))).await.map(|_| ()),
            other => other.map(|_| ()),
        }
    }

    /// Whether a Java server's eula.txt says eula=true; None when it can't be told.
    pub async fn eula_accepted(&self, id: &str, server_path: &str) -> Option<bool> {
        match self.browse(id, &join(server_path, "eula.txt")).await {
            Ok(FileResult::Text(c)) => Some(c.lines().next().map(|l| l.trim().to_lowercase() == "eula=true").unwrap_or(false)),
            Ok(FileResult::Folder(_)) => None,
            Err(e) if e.code == 401 || e.code == 403 || e.no_login() => None,
            Err(_) => Some(false),
        }
    }

    pub async fn accept_eula(&self, id: &str, server_path: &str) -> R<()> {
        let _ = self.create_entry(id, server_path, "eula.txt", false).await;
        self.save_file(id, &join(server_path, "eula.txt"), "eula=true").await
    }

    pub async fn create_entry(&self, id: &str, parent: &str, name: &str, directory: bool) -> R<()> {
        self.put(&format!("/servers/{id}/files/create"), json!({"parent": parent, "name": name, "directory": directory})).await.map(|_| ())
    }

    /// Uploads a local file into [folder] with Crafty's chunked upload (4 MB chunks, each with its SHA-256).
    pub async fn upload(&self, id: &str, folder: &str, local: std::path::PathBuf, progress: impl Fn(f64) + Send + 'static) -> R<String> {
        use sha2::Digest;
        use tokio::io::AsyncReadExt;
        const CHUNK: usize = 4 * 1024 * 1024;
        let token = self.token().await?;
        let name = safe_file_name(&local.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
        let mut file = tokio::fs::File::open(&local).await.map_err(|_| CraftyError::new(0, "FILE", t("Couldn't open that file.")))?;
        let size = file.metadata().await.map(|m| m.len()).map_err(|_| CraftyError::new(0, "FILE", t("Couldn't read the file size.")))?;
        let total = ((size as usize).div_ceil(CHUNK)).max(1);
        let url = reqwest::Url::parse(&format!("{}/api/v2/servers/{id}/files/upload/", self.base_url)).map_err(|_| CraftyError::new(0, "BAD_URL", t("That panel address isn't a valid URL.")))?;
        let file_id = crate::data::session::random_uuid();
        let mut buf = vec![0u8; CHUNK];
        for i in 0..total {
            let mut filled = 0;
            while filled < CHUNK {
                let n = file.read(&mut buf[filled..]).await.map_err(|_| CraftyError::new(0, "FILE", t("Couldn't open that file.")))?;
                if n == 0 {
                    break;
                }
                filled += n;
            }
            let chunk = buf[..filled].to_vec();
            let hash = hex::encode(sha2::Sha256::digest(&chunk));
            let mut req = http_for(&self.base_url, true, true)
                .post(url.clone())
                .header("Accept", "application/json")
                .header("chunked", "true")
                .header("type", "server_upload")
                .header("fileName", &name)
                .header("fileSize", size.to_string())
                .header("chunkSize", CHUNK.to_string())
                .header("totalChunks", total.to_string())
                .header("location", folder)
                .header("chunkId", i.to_string())
                .header("chunkHash", hash)
                .header("fileId", &file_id)
                .header("Content-Type", "application/octet-stream")
                .body(chunk);
            if let Some(t0) = &token {
                req = req.bearer_auth(t0);
            }
            // Until the last piece the file isn't there; after it, no answer says nothing about it.
            let last = i + 1 == total;
            let failed = |e: reqwest::Error| if last && change_error(&e).kind == NO_ANSWER { upload_unknown() } else { network_error(&e) };
            let resp = req.send().await.map_err(failed)?;
            let code = resp.status().as_u16();
            let text = match resp.text().await {
                Err(e) if (200..300).contains(&code) => return Err(failed(e)),
                r => r.unwrap_or_default(),
            };
            let o: Option<Value> = serde_json::from_str(&text).ok();
            let o = o.as_ref().and_then(|v| v.as_object());
            if !(200..300).contains(&code) || o.and_then(|o| s(o, "status")).as_deref() == Some("error") {
                let detail = o.and_then(|o| s(o, "error_data")).or_else(|| text.lines().map(str::trim).filter(|l| !l.is_empty()).last().map(|l| l.chars().take(160).collect()));
                return Err(self.noted(error_of(code, o, detail.as_deref())));
            }
            // Crafty says "partial" for each piece, and "completed" once it has put the file together. Anything else (a
            // web page of something in between, for example) doesn't say that it's there.
            if o.and_then(|o| s(o, "status")).as_deref() != Some(if last { "completed" } else { "partial" }) {
                return Err(upload_unknown());
            }
            progress((i + 1) as f64 / total as f64);
        }
        Ok(name)
    }

    pub async fn stats(&self, id: &str) -> R<ServerStats> {
        Ok(ServerStats::from(&self.get(&format!("/servers/{id}/stats")).await?))
    }

    pub async fn logs(&self, id: &str) -> R<Vec<String>> {
        Ok(data_array(&self.get(&format!("/servers/{id}/logs")).await?).iter().filter_map(prim).map(|l| strip_ansi(&l)).collect())
    }

    /// Console command, without the leading slash, as one line of plain text.
    pub async fn send_command(&self, id: &str, command: &str) -> R<()> {
        let url = self.url(&format!("/servers/{id}/stdin"))?;
        let req = self.http(true).post(url).header("Content-Type", "text/plain; charset=utf-8").body(one_line(command));
        self.send(req, true).await.map(|_| ())
    }

    /// start_server, stop_server, restart_server, kill_server, backup_server, ...
    pub async fn action(&self, id: &str, action: &str, action_id: Option<&str>) -> R<Value> {
        let suffix = action_id.map(|a| format!("/{a}")).unwrap_or_default();
        self.post(&format!("/servers/{id}/action/{action}{suffix}"), None).await
    }

    pub async fn backups(&self, id: &str) -> R<Vec<BackupConfig>> {
        Ok(backup_items(&self.get(&format!("/servers/{id}/backups")).await?).iter().map(BackupConfig::from).collect())
    }

    /// Schedules; some Crafty versions can't list them, so task ids are then looked up one by one.
    pub async fn tasks(&self, id: &str) -> R<Vec<ScheduledTask>> {
        match self.get(&format!("/servers/{id}/tasks")).await {
            Ok(v) => Ok(data_items(&v).iter().filter_map(ScheduledTask::from).collect()),
            Err(e) if e.code == 401 || e.code == 403 || e.code == 0 => Err(e),
            Err(e) => match self.probe_tasks(id).await? {
                Some(list) => Ok(list),
                None => Err(CraftyError::new(e.code, &e.kind, f("This Crafty version can't list schedules through its API ({error})", &[("error", &e.message)]))),
            },
        }
    }

    async fn probe_tasks(&self, id: &str) -> R<Option<Vec<ScheduledTask>>> {
        const MAX: usize = 300;
        const BATCH: usize = 20;
        const GAP: usize = 60;
        let mut found = vec![];
        let mut works = false;
        let mut refused = false;
        let mut start = 1;
        let mut highest = 0;
        while start <= MAX && start <= highest + GAP {
            let futs: Vec<_> = (start..start + BATCH).map(|n| async move { (n, self.get_raw(&format!("/servers/{id}/tasks/{n}"), true).await) }).collect();
            for (n, r) in futures_util::future::join_all(futs).await {
                let (code, body) = r?;
                // (No answer: the list would be short of this one without a word.)
                if code == 0 {
                    return Err(CraftyError::new(0, "NETWORK", body));
                }
                if code == 200 {
                    let Ok(root) = serde_json::from_str::<Value>(&body) else { continue };
                    let Some(ro) = root.as_object() else { continue };
                    let mut data = obj(ro, "data").unwrap_or(ro).clone();
                    works = true;
                    highest = highest.max(n);
                    let owner = s(&data, "server_id");
                    if owner.is_none() || owner.as_deref() == Some(id) {
                        if s(&data, "schedule_id").is_none() && s(&data, "id").is_none() {
                            data.insert("schedule_id".into(), Value::String(n.to_string()));
                        }
                        if let Some(task) = ScheduledTask::from(&data) {
                            found.push(task);
                        }
                    }
                } else if body.contains("DoesNotExist") {
                    works = true;
                } else if code == 401 || code == 403 {
                    let o: Option<Value> = serde_json::from_str(&body).ok();
                    let e = error_of(code, o.as_ref().and_then(|v| v.as_object()), None);
                    // (NOT_AUTHORIZED: no right to see schedules, and since 4.11 also "there is none with this number".)
                    if code == 401 || e.access_denied() {
                        return Err(self.noted(e));
                    }
                    refused = true;
                }
            }
            start += BATCH;
        }
        found.sort_by_key(|t0| t0.id.parse::<i64>().unwrap_or(i64::MAX));
        if !works && refused {
            if !self.sees_all().await {
                return Err(CraftyError::new(403, "NO_SCHEDULES", t("Crafty shows no schedules: there are none, or this sign-in may not see them.")));
            }
            works = true;
        }
        Ok(works.then_some(found))
    }

    /// A superuser signed in with a password: nothing is kept from them. (An API key can have fewer rights than its user.)
    async fn sees_all(&self) -> bool {
        use base64::Engine;
        let payload = self.current_token().and_then(|k| k.split('.').nth(1).and_then(|p| base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(p).ok()));
        let Some(Ok(Value::Object(payload))) = payload.map(|p| serde_json::from_slice(&p)) else { return false };
        if payload.contains_key("token_id") {
            return false;
        }
        let Ok(me) = self.get("/users/@me").await else { return false };
        me.get("data").and_then(|d| d.as_object()).and_then(|d| b(d, "superuser")) == Some(true)
    }

    /// One schedule; None when Crafty doesn't have it. Only the list can tell: a 403 may also be a session that ended.
    async fn task(&self, id: &str, task: &str) -> R<Option<ScheduledTask>> {
        let (code, body) = self.get_raw(&format!("/servers/{id}/tasks/{task}"), true).await?;
        if code == 0 {
            return Err(CraftyError::new(0, "NETWORK", body));
        }
        if code == 403 || code == 404 || body.contains("DoesNotExist") {
            return Ok(self.tasks(id).await?.into_iter().find(|x| x.id == task));
        }
        let root: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
        let ro = root.as_object().filter(|_| code == 200);
        let t0 = ro.and_then(|ro| ScheduledTask::from(obj(ro, "data").unwrap_or(ro)));
        t0.map(Some).ok_or_else(|| self.noted(error_of(code, root.as_object(), None)))
    }

    /// The newest schedule that is what was [sent].
    async fn made(&self, id: &str, sent: &Obj) -> R<Option<ScheduledTask>> {
        Ok(self.tasks(id).await?.into_iter().rev().find(|x| x.is(sent)))
    }

    /// Makes or changes a schedule and reads it back: Crafty answers "ok" too when it threw the schedule away.
    pub async fn save_task(&self, id: &str, existing: Option<&str>, fields: Obj) -> R<Saved> {
        if let Some(x) = existing {
            if self.task(id, x).await?.is_none() {
                return Ok(Saved::NotThere);
            }
        }
        self.send_task(id, existing, fields).await
    }

    async fn send_task(&self, id: &str, existing: Option<&str>, fields: Obj) -> R<Saved> {
        // Crafty up to 4.10.2 fails on these after it stored them; newer ones take them.
        let long = match s(&fields, "interval_type").as_deref() {
            Some("hours") => int(&fields, "interval") > Some(23),
            Some("minutes") => int(&fields, "interval") > Some(59),
            _ => false,
        };
        let there = match existing {
            Some(x) => {
                match self.patch(&format!("/servers/{id}/tasks/{x}"), Value::Object(fields.clone())).await {
                    Err(e) if long && e.code == 500 => return Ok(Saved::TooLong(None)),
                    r => r?,
                };
                self.task(id, x).await
            }
            None => {
                let v = match self.post(&format!("/servers/{id}/tasks"), Some(Value::Object(fields.clone()))).await {
                    Err(e) if long && e.code == 500 => return Ok(Saved::TooLong(self.made(id, &fields).await.ok().flatten().map(Box::new))),
                    r => r?,
                };
                let data = v.get("data").and_then(|d| d.as_object());
                match data.and_then(|d| s(d, "schedule_id")) {
                    Some(x) => self.task(id, &x).await,
                    // It gives no number for one it threw away, nor for one that is off.
                    None if data.is_some_and(|d| d.contains_key("schedule_id")) && b(&fields, "enabled") == Some(true) && s(&fields, "interval_type").as_deref() != Some("reaction") => Ok(None),
                    None => self.made(id, &fields).await,
                }
            }
        };
        Ok(match there {
            Ok(Some(t0)) if t0.is(&fields) => Saved::Yes,
            Ok(Some(_)) => Saved::Differs,
            Ok(None) => Saved::Gone,
            Err(_) => Saved::Unchecked,
        })
    }

    /// Changes [what] of a schedule and sends the rest as Crafty has it now.
    pub async fn change_task(&self, id: &str, task: &ScheduledTask, what: impl Fn(&mut ScheduledTask)) -> R<Saved> {
        let Some(mut now) = self.task(id, &task.id).await? else { return Ok(Saved::NotThere) };
        what(&mut now);
        let saved = self.send_task(id, Some(&task.id), now.whole()).await?;
        // Crafty 4.10.3 to 4.10.5 delete a reaction when it is turned on, whatever is sent; a new one they take.
        if matches!(saved, Saved::Gone) && now.interval_type.as_deref() == Some("reaction") {
            return self.send_task(id, None, now.whole()).await;
        }
        Ok(saved)
    }

    pub async fn delete_task(&self, id: &str, task: &str) -> R<()> {
        self.delete(&format!("/servers/{id}/tasks/{task}"), None).await.map(|_| ())
    }
    pub async fn run_task(&self, id: &str, task: &str) -> R<()> {
        self.post(&format!("/servers/{id}/tasks/{task}/run"), None).await.map(|_| ())
    }

    pub async fn update_backup(&self, id: &str, backup: Option<&str>, fields: Value) -> R<()> {
        if let Some(b0) = backup {
            match self.patch(&format!("/servers/{id}/backups/backup/{b0}"), fields.clone()).await {
                Ok(_) => return Ok(()),
                Err(e) if e.code != 404 && e.code != 405 => return Err(e),
                Err(_) => {}
            }
        }
        self.patch(&format!("/servers/{id}/backups/config"), fields).await.map(|_| ())
    }

    // ------------------------------------------------------------ server management

    pub async fn server_config(&self, id: &str) -> R<ServerConfig> {
        ServerConfig::from(&self.get(&format!("/servers/{id}")).await?).ok_or_else(|| CraftyError::new(0, "BAD_RESPONSE", t("Crafty didn't send this server's settings.")))
    }

    pub async fn update_server(&self, id: &str, fields: Value) -> R<()> {
        self.patch(&format!("/servers/{id}"), fields).await.map(|_| ())
    }

    pub async fn unzip(&self, id: &str, path: &str) -> R<()> {
        self.post(&format!("/servers/{id}/files/zip"), Some(json!({"folder": path}))).await.map(|_| ())
    }

    /// A text file in the server folder, or None if it doesn't exist.
    pub async fn read_text(&self, id: &str, path: &str) -> R<Option<String>> {
        match self.browse(id, path).await {
            Ok(FileResult::Text(c)) => Ok(Some(c)),
            Ok(FileResult::Folder(_)) => Ok(None),
            Err(e) if e.code == 0 || e.code == 401 || e.code == 403 => Err(e),
            Err(_) => Ok(None),
        }
    }

    pub async fn write_text(&self, id: &str, folder: &str, name: &str, contents: &str, exists: bool) -> R<()> {
        if !exists {
            let _ = self.create_entry(id, folder, name, false).await;
        }
        self.save_file(id, &join(folder, name), contents).await
    }

    /// Archives of a backup profile; None when Crafty can't list them.
    pub async fn backup_files(&self, id: &str, backup: Option<&str>, location: Option<&str>) -> R<Option<Vec<String>>> {
        if let Some(b0) = backup {
            for p in [format!("/servers/{id}/backups/backup/{b0}/files"), format!("/servers/{id}/backups/backup/{b0}")] {
                let (code, body) = self.get_raw(&p, true).await?;
                if code != 200 {
                    continue;
                }
                let names = serde_json::from_str::<Value>(&body).map(|v| backup_names_in(&v)).unwrap_or_default();
                if !names.is_empty() {
                    let mut n = names;
                    n.sort_by(|a, b| b.cmp(a));
                    return Ok(Some(n));
                }
            }
        }
        if let (Some(loc), Some(b0)) = (location, backup) {
            for folder in [join(loc, b0), loc.to_string()] {
                let Ok(FileResult::Folder(entries)) = self.browse(id, &folder).await else { continue };
                let mut names: Vec<String> = entries.iter().filter(|e| !e.is_dir && looks_like_backup_name(&e.name)).map(|e| e.name.clone()).collect();
                if !names.is_empty() {
                    names.sort_by(|a, b| b.cmp(a));
                    return Ok(Some(names));
                }
            }
        }
        Ok(None)
    }

    pub async fn restore_backup(&self, id: &str, backup: Option<&str>, file: &str, in_place: bool) -> R<()> {
        let body = json!({"filename": file, "inPlace": in_place});
        let base = match backup {
            Some(b0) => format!("/servers/{id}/backups/backup/{b0}"),
            None => format!("/servers/{id}/backups/backup"),
        };
        match self.post(&format!("{base}/restore"), Some(body.clone())).await {
            Err(e) if e.code == 404 || e.code == 405 => self.post(&base, Some(body)).await.map(|_| ()),
            other => other.map(|_| ()),
        }
    }

    // ------------------------------------------------------------ webhooks (Crafty 4.4+)

    pub async fn webhooks(&self, id: &str) -> R<Vec<(Option<String>, Obj)>> {
        let v = self.get(&format!("/servers/{id}/webhook")).await?;
        Ok(match v.get("data") {
            Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_object()).map(|o| (s(o, "id").or_else(|| s(o, "webhook_id")), o.clone())).collect(),
            Some(Value::Object(m)) => m.iter().filter_map(|(k, v)| v.as_object().map(|o| (Some(s(o, "id").or_else(|| s(o, "webhook_id")).unwrap_or_else(|| k.clone())), o.clone()))).collect(),
            _ => vec![],
        })
    }
    pub async fn create_webhook(&self, id: &str, fields: Value) -> R<()> {
        self.post(&format!("/servers/{id}/webhook"), Some(fields)).await.map(|_| ())
    }
    pub async fn update_webhook(&self, id: &str, hook: &str, fields: Value) -> R<()> {
        match self.patch(&format!("/servers/{id}/webhook/{hook}"), fields.clone()).await {
            Err(e) if e.code == 404 || e.code == 405 => self.patch(&format!("/server/{id}/webhook/{hook}"), fields).await.map(|_| ()),
            other => other.map(|_| ()),
        }
    }

    // ------------------------------------------------------------ panel: audit log, users, roles

    pub async fn audit_log(&self) -> R<Vec<AuditEntry>> {
        Ok(data_array(&self.get("/crafty/logs/audit").await?).iter().filter_map(|v| v.as_object().map(AuditEntry::from)).collect())
    }
    pub async fn users(&self) -> R<Vec<PanelUser>> {
        Ok(data_array(&self.get("/users").await?).iter().filter_map(|v| v.as_object().and_then(PanelUser::from)).collect())
    }
    pub async fn user(&self, uid: &str) -> R<PanelUser> {
        let v = self.get(&format!("/users/{uid}")).await?;
        v.get("data").and_then(|d| d.as_object()).filter(|d| PanelUser::roles_said(d)).and_then(PanelUser::from).ok_or_else(|| CraftyError::new(0, "BAD_RESPONSE", t("Got a response that isn't from Crafty. Check the panel address.")))
    }
    pub async fn user_permissions(&self, uid: &str) -> R<UserPermissions> {
        let v = self.get(&format!("/users/{uid}/permissions")).await?;
        if !UserPermissions::said(&v) {
            return Err(CraftyError::new(0, "BAD_RESPONSE", t("Got a response that isn't from Crafty. Check the panel address.")));
        }
        Ok(UserPermissions::from(&v))
    }
    pub async fn create_user(&self, fields: Value) -> R<Option<String>> {
        let v = self.post("/users", Some(fields)).await?;
        Ok(v.get("data").and_then(|d| d.as_object()).and_then(|d| s(d, "user_id")))
    }
    pub async fn update_user(&self, uid: &str, fields: Value) -> R<()> {
        self.patch(&format!("/users/{uid}"), fields).await.map(|_| ())
    }
    pub async fn delete_user(&self, uid: &str) -> R<()> {
        self.delete(&format!("/users/{uid}"), None).await.map(|_| ())
    }
    pub async fn roles(&self) -> R<Vec<PanelRole>> {
        Ok(data_array(&self.get("/roles").await?).iter().filter_map(|v| v.as_object().and_then(PanelRole::from)).collect())
    }
    pub async fn role_servers(&self, rid: &str) -> R<Vec<RoleServer>> {
        RoleServer::all(&self.get(&format!("/roles/{rid}/servers")).await?).ok_or_else(|| CraftyError::new(0, "BAD_RESPONSE", t("Got a response that isn't from Crafty. Check the panel address.")))
    }
    pub async fn create_role(&self, fields: Value) -> R<()> {
        self.post("/roles", Some(fields)).await.map(|_| ())
    }
    pub async fn update_role(&self, rid: &str, fields: Value) -> R<()> {
        self.patch(&format!("/roles/{rid}"), fields).await.map(|_| ())
    }
    pub async fn delete_role(&self, rid: &str) -> R<()> {
        self.delete(&format!("/roles/{rid}"), None).await.map(|_| ())
    }

    // ------------------------------------------------------------ downloads

    /// Downloads a file (a folder comes as a zip) from the server's folder into [dest].
    pub async fn download_file(&self, id: &str, path: &str, dest: std::path::PathBuf, progress: impl Fn(u64) + Send + 'static) -> R<()> {
        let mut url = self.url(&format!("/servers/{id}/files"))?;
        url.path_segments_mut().map_err(|_| CraftyError::new(0, "BAD_URL", ""))?.push(path).push("download");
        self.download(url, dest, progress).await
    }

    /// Downloads one archive of a backup profile (Crafty 4.4+).
    pub async fn download_backup(&self, id: &str, backup: &str, file: &str, dest: std::path::PathBuf, progress: impl Fn(u64) + Send + 'static) -> R<()> {
        let mut url = self.url(&format!("/servers/{id}/backups/backup/{backup}/download"))?;
        url.path_segments_mut().map_err(|_| CraftyError::new(0, "BAD_URL", ""))?.push(file);
        self.download(url, dest, progress).await
    }

    async fn download(&self, url: reqwest::Url, dest: std::path::PathBuf, progress: impl Fn(u64) + Send + 'static) -> R<()> {
        use futures_util::StreamExt;
        use tokio::io::AsyncWriteExt;
        let token = self.token().await?;
        let mut req = http_for(&self.base_url, true, false).get(url).header("Accept", "application/octet-stream, application/json");
        if let Some(t0) = token {
            req = req.bearer_auth(t0);
        }
        let resp = req.send().await.map_err(|e| network_error(&e))?;
        let code = resp.status().as_u16();
        let ctype = resp.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
        if !(200..300).contains(&code) || ctype.starts_with("application/json") {
            let text = resp.text().await.unwrap_or_default();
            let o: Option<Value> = serde_json::from_str(&text).ok();
            let o = o.as_ref().and_then(|v| v.as_object());
            return Err(self.noted(error_of(code, o, o.and_then(|o| s(o, "error_data")).as_deref())));
        }
        let tmp = dest.with_extension("part-craftyctrl");
        let result: R<()> = async {
            let mut out = tokio::fs::File::create(&tmp).await.map_err(|_| CraftyError::new(0, "FILE", t("Couldn't write the file on the phone.")))?;
            let mut stream = resp.bytes_stream();
            let mut total = 0u64;
            let mut shown = 0u64;
            while let Some(chunk) = stream.next().await {
                let chunk = chunk.map_err(|e| network_error(&e))?;
                out.write_all(&chunk).await.map_err(|_| CraftyError::new(0, "FILE", t("Couldn't write the file on the phone.")))?;
                total += chunk.len() as u64;
                if total - shown >= 512 * 1024 {
                    shown = total;
                    progress(total);
                }
            }
            out.flush().await.map_err(|_| CraftyError::new(0, "FILE", t("Couldn't write the file on the phone.")))?;
            Ok(())
        }
        .await;
        match result {
            Ok(()) => tokio::fs::rename(&tmp, &dest).await.map_err(|_| CraftyError::new(0, "FILE", t("Couldn't write the file on the phone."))),
            Err(e) => {
                let _ = tokio::fs::remove_file(&tmp).await;
                Err(e)
            }
        }
    }
}

/// A Java account's UUID from Mojang, dashed. None when no account has that name.
pub async fn mojang_uuid(name: &str) -> R<Option<String>> {
    let mut url = reqwest::Url::parse("https://api.mojang.com/users/profiles/minecraft/").unwrap();
    url.path_segments_mut().unwrap().pop_if_empty().push(name);
    let resp = third_party().get(url).header("Accept", "application/json").send().await.map_err(|e| CraftyError::new(0, "NETWORK", f("Couldn't reach Mojang to look the player up: {error}", &[("error", &network_error(&e).message)])))?;
    match resp.status().as_u16() {
        200 => {
            let v: Value = resp.json().await.unwrap_or(Value::Null);
            Ok(v.get("id").and_then(|x| x.as_str()).map(dashed_uuid))
        }
        204 | 404 => Ok(None),
        c => Err(CraftyError::new(c, "MOJANG", f("Mojang's name lookup failed (HTTP {code}).", &[("code", &c)]))),
    }
}

/// Username/password (+ optional 2FA) sign-in. Returns a bearer token.
pub async fn login(base: &str, username: &str, password: &str, totp: &str) -> R<String> {
    let mut body = json!({"username": username, "password": password});
    if !totp.trim().is_empty() {
        body["totp"] = Value::String(totp.trim().to_string());
    }
    let v = Api::new(base, Token::None).post("/auth/login", Some(body)).await?;
    v.get("data").and_then(|d| d.get("token")).and_then(|x| x.as_str()).map(str::to_string).ok_or_else(|| CraftyError::new(0, "NO_TOKEN", t("Crafty didn't return a token.")))
}

/// Three different answers: locked, the login, or unlocked and none.
fn live_login(locked: impl Fn() -> bool, live: impl Fn() -> Option<String>) -> R<Option<String>> {
    let is_locked = || CraftyError::new(0, "LOCKED", t("CraftyCtrl is locked."));
    if locked() {
        return Err(is_locked());
    }
    match live() {
        Some(t0) => Ok(Some(t0)),
        // (Asked again: it may have been locked this very moment.)
        None if locked() => Err(is_locked()),
        // The keyring no longer has it, or another key sealed it.
        None => Err(CraftyError::new(0, "NO_LOGIN", t("The saved login for that panel can't be read any more. Sign in again."))),
    }
}

#[cfg(test)]
mod live_login_tests {
    use super::*;

    #[test]
    fn locked_and_no_login_are_two_things() {
        let kind = |r: R<Option<String>>| r.unwrap_err().kind;
        assert_eq!(live_login(|| false, || Some("a".into())).unwrap().as_deref(), Some("a"));
        assert_eq!(kind(live_login(|| true, || None)), "LOCKED");
        assert_eq!(kind(live_login(|| true, || Some("a".into()))), "LOCKED");
        let e = live_login(|| false, || None).unwrap_err();
        assert!(e.no_login() && !e.message.contains("locked"), "{}", e.message);
        // Locked between the two questions: the login had just left memory.
        let asked = std::cell::Cell::new(0);
        let now = || { asked.set(asked.get() + 1); asked.get() > 1 };
        assert_eq!(kind(live_login(now, || None)), "LOCKED");
    }
}

#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn only_craftys_own_no_counts() {
        let refused = |code: u16, body: &str| {
            let root: Option<Value> = serde_json::from_str(body).ok();
            error_of(code, root.as_ref().and_then(|v| v.as_object()), None).login_refused()
        };
        assert!(refused(401, r#"{"status":"error","error":"NOT_AUTHENTICATED"}"#));
        // A web page of a proxy or VPN, nothing, another program's JSON, a refusal of something else.
        for (code, body) in [(401, "<html>Sign in</html>"), (401, ""), (401, r#"{"error":"login_required"}"#), (401, r#"{"status":"error"}"#), (403, r#"{"status":"error","error":"NOT_AUTHORIZED"}"#), (500, "")] {
            assert!(!refused(code, body), "{code} {body}");
        }
        assert_eq!(error_of(401, None, None).kind, "HTTP_401");
        // Crafty 4.2 to today say an expired token like this; a missing right is something else.
        let of = |body: &str| error_of(403, serde_json::from_str::<Value>(body).ok().as_ref().and_then(|v| v.as_object()), None);
        assert!(of(r#"{"status":"error","error":"ACCESS_DENIED","info":"You were denied access to the requested resource"}"#).access_denied());
        assert!(!of(r#"{"status":"error","error":"NOT_AUTHORIZED"}"#).access_denied() && !of("<html></html>").access_denied());
    }
}

#[cfg(test)]
mod redirect_tests {
    use super::*;

    async fn send(base: &str, m: reqwest::Method) -> std::result::Result<(), String> {
        crate::data::trust::accept_for_test(base);
        Api::new(base, Token::None).call(m, "/old", None).await.map(|_| ()).map_err(|e| e.message)
    }

    #[tokio::test]
    async fn a_change_that_would_go_on_as_a_get_isnt_done() {
        use reqwest::Method;
        for status in [301, 302, 303] {
            for m in [Method::DELETE, Method::POST, Method::PUT, Method::PATCH] {
                let (base, seen) = sent_on::server(status, "/new", "{}");
                let e = send(&base, m.clone()).await.unwrap_err();
                assert!(e.contains("(127.0.0.1), so it wasn't carried out"), "{status} {m}: {e}");
                // Sent once, and nothing went on.
                let seen = seen.lock().unwrap();
                assert!(seen.len() == 1 && seen[0].ends_with("/old"), "{seen:?}");
            }
        }
        // With 307 and 308 the change itself goes on, and what is only read may always go on.
        for (status, m) in [(307, Method::DELETE), (308, Method::POST), (302, Method::GET)] {
            let (base, seen) = sent_on::server(status, "/new", "{}");
            send(&base, m.clone()).await.unwrap();
            let seen = seen.lock().unwrap();
            assert!(seen.len() == 2 && seen[1] == format!("{m} /new"), "{seen:?}");
        }
        // To another server never, whatever the status.
        for status in [301, 302, 303, 307, 308] {
            let (other, there) = sent_on::server(200, "", "{}");
            let (base, seen) = sent_on::server(status, &format!("{other}/new"), "{}");
            assert!(send(&base, Method::POST).await.is_err());
            assert!(seen.lock().unwrap().len() == 1 && there.lock().unwrap().is_empty());
        }
    }
}

#[cfg(test)]
mod no_answer_tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};

    #[tokio::test]
    async fn a_change_without_an_answer_is_unknown_and_goes_out_once() {
        use std::io::{Read, Write};
        // (Nothing at all, and an answer that breaks off.)
        for answer in ["", "HTTP/1.1 200 OK\r\nContent-Length: 90\r\n\r\n{\"status\""] {
            let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let (base, n) = (format!("http://{}", l.local_addr().unwrap()), Arc::new(AtomicU32::new(0)));
            let n2 = n.clone();
            std::thread::spawn(move || {
                for mut c in l.incoming().flatten() {
                    let (mut all, mut b) = (Vec::<u8>::new(), [0u8; 4096]);
                    while !all.windows(4).any(|w| w == b"\r\n\r\n") {
                        match c.read(&mut b) {
                            Ok(k @ 1..) => all.extend(&b[..k]),
                            _ => break,
                        }
                    }
                    n2.fetch_add(1, Ordering::SeqCst);
                    let _ = c.write_all(answer.as_bytes());
                }
            });
            crate::data::trust::accept_for_test(&base);
            let api = Api::new(&base, Token::None);
            assert_eq!(api.action("1", "stop_server", None).await.unwrap_err().kind, NO_ANSWER, "{answer}");
            assert_eq!(api.send_command("1", "say hello").await.unwrap_err().kind, NO_ANSWER);
            assert_eq!(n.load(Ordering::SeqCst), 2);
            // What only reads, and signing in, is simply not reached.
            assert_eq!(api.browse("1", "/").await.err().unwrap().kind, "NETWORK");
            assert_eq!(api.servers().await.err().unwrap().kind, "NETWORK");
            assert_eq!(api.post("/auth/login", None).await.unwrap_err().kind, "NETWORK");
        }
        // Nobody there: it never went out.
        let base = format!("http://{}", std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap());
        crate::data::trust::accept_for_test(&base);
        assert_eq!(Api::new(&base, Token::None).action("1", "stop_server", None).await.unwrap_err().kind, "NETWORK");
    }

    /// A stand-in that answers the pieces of an upload one after the other; the last answer again and again.
    async fn upload(answers: &'static [&'static str]) -> (R<String>, u32) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (base, n) = (format!("http://{}", l.local_addr().unwrap()), Arc::new(AtomicU32::new(0)));
        let n2 = n.clone();
        std::thread::spawn(move || {
            for mut c in l.incoming().flatten() {
                let (mut all, mut b) = (Vec::<u8>::new(), vec![0u8; 65536]);
                let end = loop {
                    if let Some(i) = all.windows(4).position(|w| w == b"\r\n\r\n") {
                        break i + 4;
                    }
                    match c.read(&mut b) {
                        Ok(k @ 1..) => all.extend(&b[..k]),
                        _ => break 0,
                    }
                };
                let head = String::from_utf8_lossy(&all[..end]).to_lowercase();
                let len: usize = head.lines().find_map(|l| l.strip_prefix("content-length: ")).and_then(|v| v.trim().parse().ok()).unwrap_or(0);
                let mut got = all.len() - end;
                while got < len {
                    match c.read(&mut b) {
                        Ok(k @ 1..) => got += k,
                        _ => break,
                    }
                }
                let i = n2.fetch_add(1, Ordering::SeqCst) as usize;
                let _ = c.write_all(answers[i.min(answers.len() - 1)].as_bytes());
            }
        });
        crate::data::trust::accept_for_test(&base);
        let f = std::env::temp_dir().join(format!("craftyctrl-upload-{}-{}", std::process::id(), base.rsplit(':').next().unwrap()));
        // (Two pieces.)
        std::fs::write(&f, vec![7u8; 4 * 1024 * 1024 + 5]).unwrap();
        let r = Api::new(&base, Token::None).upload("1", "/srv", f.clone(), |_| {}).await;
        let _ = std::fs::remove_file(f);
        (r, n.load(Ordering::SeqCst))
    }

    const PARTIAL: &str = "HTTP/1.1 200 OK\r\nContent-Length: 58\r\nConnection: close\r\n\r\n{\"status\":\"partial\",\"data\":{\"message\":\"Chunk 0 received\"}}";
    const PAGE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 20\r\nConnection: close\r\n\r\n<html>Sign in</html>";

    #[tokio::test]
    async fn an_upload_is_there_only_when_crafty_says_so() {
        const DONE: &str = "HTTP/1.1 200 OK\r\nContent-Length: 22\r\nConnection: close\r\n\r\n{\"status\":\"completed\"}";
        let (r, n) = upload(&[PARTIAL, DONE]).await;
        assert!(r.is_ok(), "{:?}", r.err().map(|e| e.message));
        assert_eq!(n, 2);
        // The last piece: a web page, an answer that breaks off, none at all, and a piece that is still missing there.
        for bad in [PAGE, "HTTP/1.1 200 OK\r\nContent-Length: 22\r\nConnection: close\r\n\r\n{\"status\":\"comp", "", PARTIAL] {
            let (r, n) = upload(Box::leak(Box::new([PARTIAL, bad]))).await;
            assert_eq!((r.unwrap_err().kind.as_str(), n), (NO_ANSWER, 2), "{bad}");
        }
        // The first piece: nothing more is sent.
        let (r, n) = upload(&[PAGE]).await;
        assert_eq!((r.unwrap_err().kind.as_str(), n), (NO_ANSWER, 1));
        let (r, n) = upload(&[""]).await;
        assert_eq!((r.unwrap_err().kind.as_str(), n), ("NETWORK", 1));
        // Crafty's own refusal keeps its reason.
        let (r, _) = upload(&["HTTP/1.1 403 Forbidden\r\nContent-Length: 45\r\nConnection: close\r\n\r\n{\"status\":\"error\",\"error\":\"NOT_AUTHORIZED\"} "]).await;
        assert_eq!(r.unwrap_err().code, 403);
    }
}
