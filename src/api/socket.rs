// SPDX-License-Identifier: GPL-3.0-only
//! Crafty 4's live WebSocket (ConsoleSocket.kt): the one its web panel uses. On a server's page it streams
//! console lines ("vterm_new_line"), that server's stats ("update_server_details") and a running backup's
//! percent ("backup_status"); on the dashboard every server's stats ("update_server_status") and the host's
//! ("update_host_stats"). Crafty checks the login from the "token" cookie. Only reads: commands still go
//! through the REST API.

use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::Value;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::protocol::Message;

use crate::rt::TaskGuard;

pub enum SocketEvent {
    Open,
    Line(String),
    Event(String, Value),
    /// Closed or failed; true when Crafty refused the login.
    #[allow(dead_code)]
    Closed(bool),
}

/// Open while this is alive; dropping it closes the socket.
pub struct Socket {
    _task: TaskGuard,
}

/// How long to wait before opening a socket again after [failures] failed tries: 2, 4, 8, 16, 32, then 60 s.
pub fn backoff_ms(failures: u32) -> u64 {
    (2_000u64 << failures.min(5)).min(60_000)
}

/// HTML to plain text: tags removed, entities decoded, colour codes dropped.
pub fn clean(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    let mut chars = html.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if in_tag => {}
            '&' => {
                let mut ent = String::new();
                while let Some(&n) = chars.peek() {
                    if n == ';' || ent.len() > 8 {
                        break;
                    }
                    ent.push(n);
                    chars.next();
                }
                if chars.peek() == Some(&';') {
                    chars.next();
                    let decoded = match ent.as_str() {
                        "lt" => Some('<'),
                        "gt" => Some('>'),
                        "amp" => Some('&'),
                        "quot" => Some('"'),
                        "apos" => Some('\''),
                        "nbsp" => Some(' '),
                        e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16).ok().and_then(char::from_u32),
                        e if e.starts_with('#') => e[1..].parse::<u32>().ok().and_then(char::from_u32),
                        _ => None,
                    };
                    match decoded {
                        Some(d) => out.push(d),
                        None => {
                            out.push('&');
                            out.push_str(&ent);
                            out.push(';');
                        }
                    }
                } else {
                    out.push('&');
                    out.push_str(&ent);
                }
            }
            c => out.push(c),
        }
    }
    let mut res = String::new();
    let mut it = out.chars().peekable();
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
            res.push(c);
        }
    }
    res.trim_end().to_string()
}

fn split_lines(raw: &str) -> Vec<String> {
    // Lines end in <br /> (any spelling) or newlines.
    // ASCII only: the same byte offsets as raw (to_lowercase changes lengths, e.g. "İ", and slicing raw
    // at its offsets would panic).
    let lower = raw.to_ascii_lowercase();
    let mut parts = vec![];
    let mut last = 0;
    let mut i = 0;
    while i < raw.len() {
        if lower[i..].starts_with("<br") {
            if let Some(end) = lower[i..].find('>') {
                parts.push(&raw[last..i]);
                i += end + 1;
                last = i;
                continue;
            }
        }
        let ch = raw[i..].chars().next().map(|c| c.len_utf8()).unwrap_or(1);
        if &raw[i..i + ch] == "\n" {
            parts.push(&raw[last..i]);
            last = i + 1;
        }
        i += ch;
    }
    parts.push(&raw[last..]);
    parts.into_iter().map(|p| clean(p.trim_end_matches('\r'))).filter(|l| !l.trim().is_empty()).collect()
}

/// Opens the socket for [server_id]'s page (or the dashboard). None when it can't even start (plain HTTP
/// that wasn't accepted, a bad address).
pub fn connect(base: &str, server_id: Option<&str>, token: String) -> Option<(Socket, async_channel::Receiver<SocketEvent>)> {
    let base = super::normalize_url(base);
    let http = reqwest::Url::parse(&base).ok()?;
    if http.scheme() != "https" && !crate::data::trust::cleartext_accepted(&base) {
        return None;
    }
    let mut url = http.clone();
    url.set_scheme(if http.scheme() == "https" { "wss" } else { "ws" }).ok()?;
    url.path_segments_mut().ok()?.pop_if_empty().push("ws");
    url.query_pairs_mut()
        .append_pair("page", if server_id.is_some() { "/panel/server_detail" } else { "/panel/dashboard" })
        .append_pair("page_query_params", &server_id.map(|i| format!("?id={i}")).unwrap_or_default());
    let host = http.host_str()?.to_string();
    let port = http.port_or_known_default()?;
    let origin = match http.port() {
        Some(p) => format!("{}://{}:{p}", http.scheme(), host),
        None => format!("{}://{}", http.scheme(), host),
    };
    let tls = (http.scheme() == "https").then(|| {
        let mut c = super::tls::config(crate::data::trust::pin_for(&base).as_deref());
        c.alpn_protocols = vec![];
        Arc::new(c)
    });
    let (tx, rx) = async_channel::unbounded();
    let handle = crate::rt::rt().spawn(async move {
        let fail = |unauthorized: bool| SocketEvent::Closed(unauthorized);
        let Ok(mut req) = url.as_str().into_client_request() else {
            let _ = tx.send(fail(false)).await;
            return;
        };
        let h = req.headers_mut();
        if let Ok(v) = format!("token={token}").parse() {
            h.insert("Cookie", v);
        }
        if let Ok(v) = format!("Bearer {token}").parse() {
            h.insert("Authorization", v);
        }
        if let Ok(v) = origin.parse() {
            h.insert("Origin", v);
        }
        let tcp = match tokio::time::timeout(Duration::from_secs(10), tokio::net::TcpStream::connect((host.trim_matches(['[', ']']), port))).await {
            Ok(Ok(s)) => s,
            _ => {
                let _ = tx.send(fail(false)).await;
                return;
            }
        };
        let connector = match tls {
            Some(c) => tokio_tungstenite::Connector::Rustls(c),
            None => tokio_tungstenite::Connector::Plain,
        };
        let ws = match tokio::time::timeout(Duration::from_secs(15), tokio_tungstenite::client_async_tls_with_config(req, tcp, None, Some(connector))).await {
            Ok(Ok((ws, _))) => ws,
            Ok(Err(tokio_tungstenite::tungstenite::Error::Http(resp))) => {
                let code = resp.status().as_u16();
                let _ = tx.send(fail(code == 401 || code == 403)).await;
                return;
            }
            _ => {
                let _ = tx.send(fail(false)).await;
                return;
            }
        };
        let _ = tx.send(SocketEvent::Open).await;
        let (mut sink, mut stream) = ws.split();
        let mut ping = tokio::time::interval(Duration::from_secs(25));
        ping.tick().await;
        loop {
            tokio::select! {
                _ = ping.tick() => {
                    if sink.send(Message::Ping(Vec::new().into())).await.is_err() {
                        let _ = tx.send(fail(false)).await;
                        return;
                    }
                }
                msg = stream.next() => {
                    match msg {
                        Some(Ok(Message::Text(text))) => {
                            let Ok(v) = serde_json::from_str::<Value>(text.as_str()) else { continue };
                            let event = v.get("event").and_then(|e| e.as_str()).unwrap_or("").to_string();
                            match event.as_str() {
                                "vterm_new_line" => {
                                    let data = v.get("data");
                                    let raw = data.and_then(|d| d.get("line")).and_then(|l| l.as_str()).or_else(|| data.and_then(|d| d.as_str()));
                                    if let Some(raw) = raw {
                                        for line in split_lines(raw) {
                                            if tx.send(SocketEvent::Line(line)).await.is_err() {
                                                return;
                                            }
                                        }
                                    }
                                }
                                "update_server_details" | "backup_status" | "update_server_status" | "update_host_stats" => {
                                    if let Some(d) = v.get("data") {
                                        if tx.send(SocketEvent::Event(event, d.clone())).await.is_err() {
                                            return;
                                        }
                                    }
                                }
                                _ => {}
                            }
                        }
                        Some(Ok(Message::Close(frame))) => {
                            let code: u16 = frame.map(|f| f.code.into()).unwrap_or(1000);
                            let _ = tx.send(fail(code == 4013 || code == 4001 || code == 1008)).await;
                            return;
                        }
                        Some(Ok(_)) => {}
                        _ => {
                            let _ = tx.send(fail(false)).await;
                            return;
                        }
                    }
                }
            }
        }
    });
    Some((Socket { _task: TaskGuard::from_handle(handle) }, rx))
}

#[cfg(test)]
mod tests {
    use super::split_lines;

    #[test]
    fn lines_with_letters_that_lowercase_longer() {
        // "İ" lowercases to 3 bytes; offsets must still be raw's.
        let l = split_lines("İstanbul joined<BR />Ünïcode ✓<br>\nlast");
        assert_eq!(l, vec!["İstanbul joined", "Ünïcode ✓", "last"]);
        assert!(split_lines("ẞİİİ<br").len() == 1);
    }
}
