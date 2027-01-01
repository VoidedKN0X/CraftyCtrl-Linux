// SPDX-License-Identifier: GPL-3.0-only
//! What Crafty sends back (Models.kt, Extras.kt, Management.kt, Panel.kt). Crafty's replies vary between
//! versions (numbers sent as strings, "True"/"False", lists sent as Python reprs), so everything is read
//! leniently from JSON trees.

use serde_json::{Map, Value};

use crate::i18n::{f, plural, t};

pub type Obj = Map<String, Value>;

/// A value as text: strings as they are, numbers and booleans written out; null is None.
pub fn s(o: &Obj, key: &str) -> Option<String> {
    prim(o.get(key)?)
}

pub fn prim(v: &Value) -> Option<String> {
    match v {
        Value::String(x) => Some(x.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

pub fn obj<'a>(o: &'a Obj, key: &str) -> Option<&'a Obj> {
    o.get(key)?.as_object()
}

pub fn b(o: &Obj, key: &str) -> Option<bool> {
    match s(o, key)?.trim().to_lowercase().as_str() {
        "true" | "1" | "yes" => Some(true),
        "false" | "0" | "no" => Some(false),
        _ => None,
    }
}

pub fn num(o: &Obj, key: &str) -> Option<f64> {
    s(o, key)?.replace('%', "").trim().parse::<f64>().ok().filter(|x| x.is_finite())
}

pub fn int(o: &Obj, key: &str) -> Option<i64> {
    num(o, key).map(|x| x as i64)
}

/// `data` as a list of elements, or empty.
pub fn data_array(v: &Value) -> Vec<Value> {
    v.get("data").and_then(|d| d.as_array()).cloned().unwrap_or_default()
}

/// `data` as a list of objects, whether Crafty sent an array or a map keyed by id.
pub fn data_items(v: &Value) -> Vec<Obj> {
    match v.get("data") {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_object().cloned()).collect(),
        Some(Value::Object(d)) => {
            let nested: Vec<Obj> = d.values().filter_map(|x| x.as_object().cloned()).collect();
            if nested.is_empty() && !d.is_empty() { vec![d.clone()] } else { nested }
        }
        _ => vec![],
    }
}

/// Backup configs as objects, whatever wrapper Crafty uses.
pub fn backup_items(v: &Value) -> Vec<Obj> {
    let Some(root) = v.as_object() else { return vec![] };
    let d = if root.contains_key("data") && root.contains_key("status") {
        match root.get("data") {
            Some(x) => x.clone(),
            None => return vec![],
        }
    } else {
        v.clone()
    };
    fn from_array(a: &[Value]) -> Vec<Obj> {
        a.iter()
            .filter_map(|el| match el {
                Value::Object(o) => Some(o.clone()),
                Value::String(n) => {
                    let mut m = Obj::new();
                    m.insert("backup_name".into(), Value::String(n.clone()));
                    Some(m)
                }
                _ => None,
            })
            .collect()
    }
    match &d {
        Value::Array(a) => from_array(a),
        Value::Object(m) => {
            if let Some(list) = m.values().find_map(|x| x.as_array()) {
                return from_array(list);
            }
            let nested: Vec<Obj> = m.values().filter_map(|x| x.as_object().cloned()).collect();
            if !nested.is_empty() {
                nested
            } else if !m.is_empty() {
                vec![m.clone()]
            } else {
                vec![]
            }
        }
        _ => vec![],
    }
}

fn meaningful(v: Option<String>) -> Option<String> {
    let v = v?.trim().to_string();
    (!v.is_empty() && !v.eq_ignore_ascii_case("false") && !v.eq_ignore_ascii_case("none")).then_some(v)
}

fn strip_formatting(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '§' {
            it.next();
        } else {
            out.push(c);
        }
    }
    out
}

fn merge(a: &Obj, b: Option<&Obj>) -> Obj {
    let mut m = a.clone();
    if let Some(b) = b {
        for (k, v) in b {
            m.insert(k.clone(), v.clone());
        }
    }
    m
}

// ---------------------------------------------------------------- servers

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    /// Absolute folder on the Crafty host; the root for the file browser.
    pub path: Option<String>,
    pub executable: Option<String>,
    pub port: Option<i64>,
}

impl ServerSummary {
    pub fn from(o: &Obj) -> Option<Self> {
        let id = s(o, "server_id").or_else(|| s(o, "server_uuid"))?;
        Some(Self {
            id,
            name: meaningful(s(o, "server_name")).unwrap_or_else(|| t("Unnamed server").into()),
            kind: s(o, "type").unwrap_or_default(),
            path: meaningful(s(o, "path")),
            executable: meaningful(s(o, "executable")),
            port: int(o, "server_port"),
        })
    }
    pub fn is_bedrock(&self) -> bool {
        self.kind.to_lowercase().contains("bedrock")
    }
}

/// "minecraft-java" -> "Java".
pub fn pretty_type(kind: &str) -> Option<String> {
    match kind {
        "minecraft-java" => Some("Java".into()),
        "minecraft-bedrock" => Some("Bedrock".into()),
        "" => None,
        other => {
            let s = other.replace('-', " ");
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str())
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ServerState {
    Running,
    Starting,
    Updating,
    Stopped,
    Crashed,
}

impl ServerState {
    pub fn label(&self) -> &'static str {
        match self {
            ServerState::Running => t("Running"),
            ServerState::Starting => t("Starting"),
            ServerState::Updating => t("Updating"),
            ServerState::Stopped => t("Stopped"),
            ServerState::Crashed => t("Crashed"),
        }
    }
    /// The CSS class of its dot and text.
    pub fn class(s: Option<ServerState>) -> &'static str {
        match s {
            Some(ServerState::Running) => "state-running",
            Some(ServerState::Starting) | Some(ServerState::Updating) => "state-busy",
            Some(ServerState::Crashed) => "state-crashed",
            _ => "state-stopped",
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerStats {
    pub running: bool,
    pub running_reported: bool,
    pub importing: bool,
    pub crashed: bool,
    pub waiting_start: bool,
    pub updating: bool,
    pub cpu: Option<f64>,
    pub mem: Option<String>,
    pub mem_percent: Option<f64>,
    pub online: Option<i64>,
    pub max: Option<i64>,
    pub players: Vec<String>,
    pub version: Option<String>,
    pub world_name: Option<String>,
    pub world_size: Option<String>,
    pub started: Option<String>,
    pub port: Option<i64>,
    pub description: Option<String>,
    pub ping_ok: Option<bool>,
}

impl ServerStats {
    /// True when the player count is real data rather than a failed ping's default 0.
    pub fn players_known(&self) -> bool {
        self.ping_ok == Some(true) || self.max.unwrap_or(0) > 0 || !self.players.is_empty()
    }

    pub fn state(&self) -> ServerState {
        if self.crashed {
            ServerState::Crashed
        } else if self.updating {
            ServerState::Updating
        } else if self.waiting_start {
            ServerState::Starting
        } else if self.running {
            ServerState::Running
        } else {
            ServerState::Stopped
        }
    }

    pub fn from(root: &Value) -> Self {
        let empty = Obj::new();
        let r = root.as_object().unwrap_or(&empty);
        let o = merge(r, obj(r, "data"));
        Self {
            running: b(&o, "running").unwrap_or(false),
            running_reported: b(&o, "running").is_some(),
            crashed: b(&o, "crashed").unwrap_or(false),
            importing: b(&o, "importing").unwrap_or(false),
            waiting_start: b(&o, "waiting_start").unwrap_or(false),
            updating: b(&o, "updating").unwrap_or(false),
            cpu: num(&o, "cpu"),
            mem: meaningful(s(&o, "mem")).map(|m| pretty_size(&m)),
            mem_percent: num(&o, "mem_percent"),
            online: int(&o, "online"),
            max: int(&o, "max"),
            players: parse_players(o.get("players")),
            version: meaningful(s(&o, "version")),
            world_name: meaningful(s(&o, "world_name")),
            world_size: meaningful(s(&o, "world_size")).map(|m| pretty_size(&m)),
            started: meaningful(s(&o, "started")),
            port: int(&o, "server_port"),
            description: meaningful(s(&o, "desc")).map(|d| strip_formatting(&d)),
            ping_ok: b(&o, "int_ping_results"),
        }
    }

    /// [prev] with the numbers Crafty pushed over its WebSocket filled in.
    pub fn merged(prev: Option<&ServerStats>, live: &Obj) -> ServerStats {
        let fresh = Self::from(&Value::Object(live.clone()));
        let Some(prev) = prev else { return fresh };
        ServerStats {
            running: if fresh.running_reported { fresh.running } else { prev.running },
            running_reported: fresh.running_reported || prev.running_reported,
            crashed: b(live, "crashed").unwrap_or(prev.crashed),
            importing: prev.importing,
            waiting_start: prev.waiting_start && !fresh.running,
            updating: prev.updating,
            cpu: fresh.cpu.or(prev.cpu),
            mem: fresh.mem.clone().or(prev.mem.clone()),
            mem_percent: fresh.mem_percent.or(prev.mem_percent),
            version: fresh.version.clone().or(prev.version.clone()),
            world_name: fresh.world_name.clone().or(prev.world_name.clone()),
            world_size: fresh.world_size.clone().or(prev.world_size.clone()),
            started: fresh.started.clone().or(prev.started.clone()),
            port: fresh.port.or(prev.port),
            description: fresh.description.clone().or(prev.description.clone()),
            ..fresh
        }
    }
}

fn parse_players(e: Option<&Value>) -> Vec<String> {
    match e {
        Some(Value::Array(a)) => a.iter().filter_map(prim).collect(),
        Some(Value::String(raw)) => {
            // Python repr: ['Steve', 'Alex'] or ["a", "b"].
            let mut out = vec![];
            let chars: Vec<char> = raw.chars().collect();
            let mut i = 0;
            while i < chars.len() {
                let q = chars[i];
                if q == '\'' || q == '"' {
                    let start = i + 1;
                    let mut j = start;
                    while j < chars.len() && chars[j] != q {
                        j += 1;
                    }
                    let name: String = chars[start..j.min(chars.len())].iter().collect();
                    if !name.trim().is_empty() {
                        out.push(name);
                    }
                    i = j + 1;
                } else {
                    i += 1;
                }
            }
            out
        }
        _ => vec![],
    }
}

// ---------------------------------------------------------------- backups and schedules

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BackupConfig {
    pub id: Option<String>,
    pub name: String,
    pub is_default: bool,
    pub details: Vec<(String, String)>,
    pub location: Option<String>,
    pub max_backups: Option<i64>,
    pub compress: bool,
    pub shutdown: bool,
    pub before: String,
    pub after: String,
    pub enabled: bool,
    pub status: Option<String>,
    pub status_message: Option<String>,
}

impl BackupConfig {
    pub fn failed(&self) -> bool {
        self.status.as_deref().map(|s| s.to_lowercase().contains("fail")).unwrap_or(false)
    }

    fn status_of(o: &Obj) -> (Option<String>, Option<String>) {
        let Some(el) = o.get("status") else { return (None, None) };
        let parsed: Option<Obj> = match el {
            Value::Object(m) => Some(m.clone()),
            Value::String(raw) => match serde_json::from_str::<Value>(raw) {
                Ok(Value::Object(m)) => Some(m),
                _ => return (meaningful(Some(raw.clone())), None),
            },
            _ => None,
        };
        match parsed {
            Some(m) => (meaningful(s(&m, "status")), meaningful(s(&m, "message"))),
            None => (None, None),
        }
    }

    pub fn from(o: &Obj) -> Self {
        let fields: [(&str, &str); 8] = [
            ("backup_type", t("Type")),
            ("enabled", t("Enabled")),
            ("backup_location", t("Location")),
            ("max_backups", t("Keep")),
            ("compress", t("Compressed")),
            ("shutdown", t("Stops server")),
            ("before", t("Command before")),
            ("after", t("Command after")),
        ];
        let details = fields
            .iter()
            .filter_map(|(key, label)| {
                let v = s(o, key)?.trim().to_string();
                if v.is_empty() {
                    return None;
                }
                let pretty = match v.to_lowercase().as_str() {
                    "true" => t("Yes").to_string(),
                    "false" => t("No").to_string(),
                    _ => v,
                };
                Some((label.to_string(), pretty))
            })
            .collect();
        let (status, status_message) = Self::status_of(o);
        Self {
            id: meaningful(s(o, "backup_id")),
            name: meaningful(s(o, "backup_name")).unwrap_or_else(|| t("Backup").into()),
            is_default: b(o, "default").unwrap_or(false),
            details,
            location: s(o, "backup_location").map(|x| x.trim().to_string()).filter(|x| !x.is_empty()),
            max_backups: int(o, "max_backups"),
            compress: b(o, "compress").unwrap_or(false),
            shutdown: b(o, "shutdown").unwrap_or(false),
            before: s(o, "before").unwrap_or_default(),
            after: s(o, "after").unwrap_or_default(),
            enabled: b(o, "enabled").unwrap_or(true),
            status,
            status_message,
        }
    }
}

/// The kinds of task Crafty can schedule, with the value its API uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskAction {
    Command,
    Backup,
    Restart,
    Start,
    Stop,
}

impl TaskAction {
    pub const ALL: [TaskAction; 5] = [TaskAction::Command, TaskAction::Backup, TaskAction::Restart, TaskAction::Start, TaskAction::Stop];
    pub fn api(&self) -> &'static str {
        match self {
            TaskAction::Command => "command",
            TaskAction::Backup => "backup",
            TaskAction::Restart => "restart",
            TaskAction::Start => "start",
            TaskAction::Stop => "stop",
        }
    }
    pub fn label(&self) -> &'static str {
        match self {
            TaskAction::Command => t("Console command"),
            TaskAction::Backup => t("Backup"),
            TaskAction::Restart => t("Restart server"),
            TaskAction::Start => t("Start server"),
            TaskAction::Stop => t("Stop server"),
        }
    }
    /// What Crafty runs for it: a schedule's "command" alone decides, its "action" is never looked at.
    /// None for a console command, which is its own.
    pub fn runs(&self) -> Option<&'static str> {
        match self {
            TaskAction::Command => None,
            TaskAction::Backup => Some("backup_server"),
            TaskAction::Restart => Some("restart_server"),
            TaskAction::Start => Some("start_server"),
            TaskAction::Stop => Some("stop_server"),
        }
    }
    pub fn of(raw: &str) -> Option<TaskAction> {
        match raw.to_lowercase().as_str() {
            "command" | "custom_command" => Some(TaskAction::Command),
            "backup" | "backup_server" => Some(TaskAction::Backup),
            "restart" | "restart_server" => Some(TaskAction::Restart),
            "start" | "start_server" => Some(TaskAction::Start),
            "stop" | "stop_server" => Some(TaskAction::Stop),
            _ => None,
        }
    }
}

/// What became of a schedule that was sent, read back from Crafty.
pub enum Saved {
    Yes,
    /// Crafty has something else now.
    Differs,
    /// Crafty threw it away.
    Gone,
    /// It was gone before anything was sent: someone deleted it elsewhere.
    NotThere,
    /// Stored, but this Crafty can't repeat so seldom: it won't run. With the schedule, when it is a new one.
    TooLong(Option<Box<ScheduledTask>>),
    /// Sent without an error, but it couldn't be read back.
    Unchecked,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScheduledTask {
    pub id: String,
    pub name: String,
    pub action: String,
    pub action_id: Option<String>,
    pub action_label: String,
    pub command: Option<String>,
    pub schedule: String,
    pub enabled: bool,
    pub interval: Option<i64>,
    pub interval_type: Option<String>,
    pub start_time: Option<String>,
    pub cron_string: Option<String>,
    pub one_time: bool,
    pub delay: i64,
    /// The task a "reaction" runs after.
    pub parent: Option<i64>,
}

fn human_action(action: &str) -> String {
    match TaskAction::of(action) {
        Some(a) => a.label().into(),
        None if action.is_empty() => t("Task").into(),
        None => {
            let s = action.replace('_', " ");
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
        }
    }
}

fn every_label(interval: &str, kind: &str) -> String {
    let n = interval.trim().parse::<i64>().ok();
    match (n, kind) {
        (Some(n), "seconds") => plural(n, "Every second", "Every {n} seconds", &[]),
        (Some(n), "minutes") => plural(n, "Every minute", "Every {n} minutes", &[]),
        (Some(n), "hours") => plural(n, "Every hour", "Every {n} hours", &[]),
        (Some(n), "days") => plural(n, "Every day", "Every {n} days", &[]),
        (Some(n), "weeks") => plural(n, "Every week", "Every {n} weeks", &[]),
        _ => f("Every {interval} {unit}", &[("interval", &interval), ("unit", &kind)]),
    }
}

impl ScheduledTask {
    pub fn kind(&self) -> Option<TaskAction> {
        TaskAction::of(&self.action)
    }

    /// The command it lacks to do what it says; CraftyCtrl up to 1.0.39 left it out.
    pub fn lacks(&self) -> Option<&'static str> {
        self.kind().and_then(|k| k.runs()).filter(|r| self.command.as_deref() != Some(*r))
    }

    /// A backup of a profile that isn't there any more, as far as [backups] says: Crafty can't run it.
    pub fn lost_profile(&self, backups: &[BackupConfig]) -> bool {
        self.kind() == Some(TaskAction::Backup) && self.action_id.is_some() && !backups.is_empty() && backups.iter().all(|b| b.id.is_some() && b.id != self.action_id)
    }

    /// Every value as Crafty has it, for a change. Crafty schedules from what it gets and not from what it has: an edit
    /// without "start_time" makes it delete the schedule (4.10.3 and newer), one without "interval_type" takes a reaction's parent.
    pub fn whole(&self) -> Obj {
        let mut m = Obj::new();
        m.insert("name".into(), self.name.clone().into());
        m.insert("enabled".into(), self.enabled.into());
        m.insert("action".into(), self.action.clone().into());
        m.insert("command".into(), self.command.clone().into());
        m.insert("one_time".into(), self.one_time.into());
        m.insert("delay".into(), self.delay.into());
        m.insert("interval".into(), self.interval.unwrap_or(1).into());
        m.insert("interval_type".into(), self.interval_type.clone().unwrap_or_default().into());
        m.insert("start_time".into(), self.start_time.clone().unwrap_or_else(|| "00:00".into()).into());
        m.insert("cron_string".into(), self.cron_string.clone().unwrap_or_default().into());
        m.insert("parent".into(), self.parent.filter(|_| self.interval_type.as_deref() == Some("reaction")).into());
        // Crafty before 4.5 refuses the key; without one it takes the server's default backup.
        if let Some(a) = &self.action_id {
            m.insert("action_id".into(), a.clone().into());
        }
        m
    }

    /// Whether this is what was [sent].
    pub fn is(&self, sent: &Obj) -> bool {
        let here = self.whole();
        sent.iter().all(|(k, v)| here.get(k) == Some(v))
    }

    pub fn from(o: &Obj) -> Option<Self> {
        let id = s(o, "schedule_id").or_else(|| s(o, "id"))?;
        let action = s(o, "action").unwrap_or_default();
        Some(Self {
            id,
            name: meaningful(s(o, "name")).unwrap_or_else(|| human_action(&action)),
            action_id: meaningful(s(o, "action_id")),
            action_label: human_action(&action),
            command: meaningful(s(o, "command")),
            schedule: Self::describe(o),
            enabled: b(o, "enabled").unwrap_or(false),
            interval: int(o, "interval"),
            interval_type: meaningful(s(o, "interval_type")),
            start_time: meaningful(s(o, "start_time")),
            cron_string: meaningful(s(o, "cron_string")),
            one_time: b(o, "one_time").unwrap_or(false),
            delay: int(o, "delay").unwrap_or(0),
            parent: int(o, "parent"),
            action,
        })
    }

    fn describe(o: &Obj) -> String {
        if let Some(cron) = meaningful(s(o, "cron_string")) {
            return f("Cron · {cron}", &[("cron", &cron)]);
        }
        let kind = meaningful(s(o, "interval_type"));
        if kind.as_deref() == Some("reaction") {
            return t("Runs after another task").into();
        }
        let interval = meaningful(s(o, "interval"));
        // Crafty looks at the time for days only; for the others it keeps a "00:00" nobody chose.
        let at = meaningful(s(o, "start_time")).filter(|_| !matches!(kind.as_deref(), Some("hours" | "minutes")));
        let base = match (&interval, &kind) {
            (Some(i), Some(k)) => every_label(i, k),
            (None, Some(k)) => {
                let mut c = k.chars();
                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
            }
            _ => t("Custom schedule").into(),
        };
        let with_time = match at {
            Some(at) => f("{schedule} at {time}", &[("schedule", &base), ("time", &at)]),
            None => base,
        };
        if b(o, "one_time") == Some(true) { f("Once · {schedule}", &[("schedule", &with_time)]) } else { with_time }
    }
}

// ---------------------------------------------------------------- Crafty's server config

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerConfig {
    pub name: String,
    pub auto_start: bool,
    pub auto_start_delay: Option<i64>,
    pub crash_detection: bool,
    pub execution_command: Option<String>,
    pub stop_command: Option<String>,
    pub shutdown_timeout: Option<i64>,
    pub logs_delete_after: Option<i64>,
    pub server_ip: Option<String>,
    pub server_port: Option<i64>,
    pub show_status: Option<bool>,
    pub count_players: Option<bool>,
    pub update_url: Option<String>,
    pub update_available: bool,
    pub updating: bool,
    pub backing_up: Option<bool>,
    pub last_backup: Option<String>,
}

impl ServerConfig {
    pub fn from(root: &Value) -> Option<Self> {
        let r = root.as_object()?;
        let d = obj(r, "data").unwrap_or(r);
        let st = merge(d, obj(d, "status"));
        Some(Self {
            name: s(d, "server_name").unwrap_or_default(),
            auto_start: b(d, "auto_start").unwrap_or(false),
            auto_start_delay: int(d, "auto_start_delay"),
            crash_detection: b(d, "crash_detection").unwrap_or(false),
            execution_command: s(d, "execution_command"),
            stop_command: s(d, "stop_command"),
            shutdown_timeout: int(d, "shutdown_timeout"),
            logs_delete_after: int(d, "logs_delete_after"),
            server_ip: s(d, "server_ip"),
            server_port: int(d, "server_port"),
            show_status: b(d, "show_status"),
            count_players: b(d, "count_players"),
            update_url: s(d, "executable_update_url").map(|x| x.trim().to_string()).filter(|x| !x.is_empty()),
            update_available: b(&st, "update_available").unwrap_or(false),
            updating: b(&st, "updating").unwrap_or(false),
            backing_up: b(&st, "backing_up"),
            last_backup: s(&st, "last_backup").map(|x| x.trim().to_string()).filter(|x| !x.is_empty() && !x.eq_ignore_ascii_case("none")),
        })
    }
}

/// -Xms / -Xmx in a start command: (min MB, max MB).
fn heap_flag(command: &str, flag: &str) -> Option<(usize, usize, i64)> {
    // Returns (start, end, MB) of the first "-Xms123M"-style flag.
    let bytes = command.as_bytes();
    let mut from = 0;
    while let Some(pos) = command[from..].find(flag) {
        let start = from + pos;
        let mut i = start + flag.len();
        let ds = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i > ds {
            let n: i64 = command[ds..i].parse().unwrap_or(0);
            let mut unit = ' ';
            if i < bytes.len() && (bytes[i] as char).is_ascii_alphabetic() {
                unit = (bytes[i] as char).to_ascii_lowercase();
                i += 1;
            }
            let at_end = i >= bytes.len() || bytes[i] == b' ' || bytes[i] == b'"' || (bytes[i] as char).is_whitespace();
            let mb = match unit {
                'k' => Some(n / 1024),
                'm' => Some(n),
                'g' => Some(n * 1024),
                ' ' => Some(n / (1024 * 1024)),
                _ => None,
            };
            if at_end {
                if let Some(mb) = mb {
                    return Some((start, i, mb));
                }
            }
        }
        from = start + flag.len();
    }
    None
}

fn java_word(command: &str) -> Option<usize> {
    // "\bjava(\.exe)?"?\s" — returns the index right after it.
    let lower = command;
    let mut from = 0;
    while let Some(p) = lower[from..].find("java") {
        let start = from + p;
        let before_ok = start == 0 || !command.as_bytes()[start - 1].is_ascii_alphanumeric() && command.as_bytes()[start - 1] != b'_';
        let mut i = start + 4;
        if command[i..].starts_with(".exe") {
            i += 4;
        }
        if command[i..].starts_with('"') {
            i += 1;
        }
        if before_ok && command[i..].chars().next().map(|c| c.is_whitespace()).unwrap_or(false) {
            return Some(i + 1);
        }
        from = start + 4;
    }
    None
}

/// Whether memory can be set in this start command (it runs java directly).
pub fn can_set_memory(command: Option<&str>) -> bool {
    match command {
        Some(c) => heap_flag(c, "-Xms").is_some() || heap_flag(c, "-Xmx").is_some() || java_word(c).is_some(),
        None => false,
    }
}

pub fn memory_of(command: Option<&str>) -> (Option<i64>, Option<i64>) {
    match command {
        Some(c) => (heap_flag(c, "-Xms").map(|x| x.2), heap_flag(c, "-Xmx").map(|x| x.2)),
        None => (None, None),
    }
}

/// The start command with its heap flags set, adding them after "java" if missing.
pub fn with_memory(command: &str, min_mb: i64, max_mb: i64) -> String {
    let mut c = command.to_string();
    while let Some((s0, e0, _)) = heap_flag(&c, "-Xms").filter(|(_, _, _)| true) {
        let rep = format!("-Xms{min_mb}M");
        if c[s0..e0] == rep {
            break;
        }
        c.replace_range(s0..e0, &rep);
    }
    if heap_flag(&c, "-Xms").is_none() {
        if let Some(i) = java_word(&c) {
            c.insert_str(i, &format!("-Xms{min_mb}M "));
        }
    }
    match heap_flag(&c, "-Xmx") {
        Some((s0, e0, _)) => c.replace_range(s0..e0, &format!("-Xmx{max_mb}M")),
        None => {
            if let Some((_, e0, _)) = heap_flag(&c, "-Xms") {
                c.insert_str(e0, &format!(" -Xmx{max_mb}M"));
            }
        }
    }
    c
}

// ---------------------------------------------------------------- player lists

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayerList {
    Whitelist,
    Ops,
    BannedPlayers,
    BannedIps,
}

impl PlayerList {
    pub fn title(&self, bedrock: bool) -> &'static str {
        match self {
            PlayerList::Whitelist if bedrock => t("Allowlist"),
            PlayerList::Whitelist => t("Whitelist"),
            PlayerList::Ops => t("Operators"),
            PlayerList::BannedPlayers => t("Banned players"),
            PlayerList::BannedIps => t("Banned IPs"),
        }
    }
    /// The list's name inside a sentence.
    pub fn sentence_title(&self, bedrock: bool) -> &'static str {
        match self {
            PlayerList::Whitelist if bedrock => t("allowlist"),
            PlayerList::Whitelist => t("whitelist"),
            PlayerList::Ops => t("operators list"),
            PlayerList::BannedPlayers => t("banned players list"),
            PlayerList::BannedIps => t("banned IPs list"),
        }
    }
    pub fn file_name(&self, bedrock: bool) -> Option<&'static str> {
        match self {
            PlayerList::Whitelist => Some(if bedrock { "allowlist.json" } else { "whitelist.json" }),
            PlayerList::Ops => Some(if bedrock { "permissions.json" } else { "ops.json" }),
            PlayerList::BannedPlayers => (!bedrock).then_some("banned-players.json"),
            PlayerList::BannedIps => (!bedrock).then_some("banned-ips.json"),
        }
    }
    pub fn for_server(bedrock: bool) -> Vec<PlayerList> {
        if bedrock { vec![PlayerList::Whitelist, PlayerList::Ops] } else { vec![PlayerList::Whitelist, PlayerList::Ops, PlayerList::BannedPlayers, PlayerList::BannedIps] }
    }
}

/// One row of a player list file. Unknown fields are kept in [raw] so saving doesn't drop them.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerEntry {
    pub name: Option<String>,
    pub id: Option<String>,
    pub ip: Option<String>,
    pub detail: Option<String>,
    pub raw: Obj,
}

impl PlayerEntry {
    pub fn label(&self) -> String {
        self.name.clone().or(self.ip.clone()).or(self.id.clone()).unwrap_or_else(|| t("Unknown").into())
    }
}

fn nonblank(v: Option<String>) -> Option<String> {
    v.filter(|x| !x.trim().is_empty())
}

/// Null when the file isn't a JSON list, so a broken file is never mistaken for an empty one.
pub fn parse_player_list(text: &str, list: PlayerList, bedrock: bool) -> Option<Vec<PlayerEntry>> {
    let src = if text.trim().is_empty() { "[]" } else { text };
    let arr = serde_json::from_str::<Value>(src.trim_start_matches('\u{feff}')).ok()?;
    let arr = arr.as_array()?;
    Some(
        arr.iter()
            .filter_map(|v| v.as_object())
            .map(|o| {
                let detail = match list {
                    PlayerList::Ops => {
                        if bedrock {
                            s(o, "permission").map(|p| {
                                let mut c = p.chars();
                                c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
                            })
                        } else {
                            s(o, "level").map(|l| f("Level {level}", &[("level", &l)]))
                        }
                    }
                    PlayerList::BannedPlayers | PlayerList::BannedIps => {
                        let parts: Vec<String> = [nonblank(s(o, "reason")), nonblank(s(o, "expires")).filter(|e| !e.eq_ignore_ascii_case("forever")).map(|e| format!("until {e}"))].into_iter().flatten().collect();
                        (!parts.is_empty()).then(|| parts.join(" · "))
                    }
                    PlayerList::Whitelist => None,
                };
                PlayerEntry { name: nonblank(s(o, "name")), id: nonblank(s(o, "uuid").or_else(|| s(o, "xuid"))), ip: nonblank(s(o, "ip")), detail, raw: o.clone() }
            })
            .collect(),
    )
}

/// Pretty-printed JSON array, like the files the server writes.
pub fn render_player_list(entries: &[PlayerEntry]) -> String {
    if entries.is_empty() {
        return "[]\n".into();
    }
    let arr = Value::Array(entries.iter().map(|e| Value::Object(e.raw.clone())).collect());
    serde_json::to_string_pretty(&arr).unwrap_or_else(|_| "[]".into()) + "\n"
}

/// A new file row, shaped like the ones the server writes itself.
pub fn new_player_entry(list: PlayerList, bedrock: bool, name: &str, id: Option<&str>, reason: Option<&str>) -> Result<PlayerEntry, String> {
    let mut raw = Obj::new();
    let id_s = id.unwrap_or("").to_string();
    match list {
        PlayerList::Whitelist => {
            if bedrock {
                raw.insert("ignoresPlayerLimit".into(), Value::Bool(false));
                raw.insert("name".into(), name.into());
            } else {
                raw.insert("uuid".into(), id_s.clone().into());
                raw.insert("name".into(), name.into());
            }
        }
        PlayerList::Ops => {
            if bedrock {
                return Err(t("Bedrock operators can only be added while the server runs.").into());
            }
            raw.insert("uuid".into(), id_s.clone().into());
            raw.insert("name".into(), name.into());
            raw.insert("level".into(), 4.into());
            raw.insert("bypassesPlayerLimit".into(), Value::Bool(false));
        }
        PlayerList::BannedPlayers | PlayerList::BannedIps => {
            if list == PlayerList::BannedIps {
                raw.insert("ip".into(), name.into());
            } else {
                raw.insert("uuid".into(), id_s.clone().into());
                raw.insert("name".into(), name.into());
            }
            let now = gtk::glib::DateTime::now_utc().ok().and_then(|d| d.format("%Y-%m-%d %H:%M:%S +0000").ok()).map(|g| g.to_string()).unwrap_or_default();
            raw.insert("created".into(), now.into());
            raw.insert("source".into(), "CraftyCtrl".into());
            raw.insert("expires".into(), "forever".into());
            raw.insert("reason".into(), reason.filter(|r| !r.trim().is_empty()).unwrap_or("Banned by an operator.").into());
        }
    }
    let is_ip = list == PlayerList::BannedIps;
    Ok(PlayerEntry { name: (!is_ip).then(|| name.to_string()), id: id.map(str::to_string), ip: is_ip.then(|| name.to_string()), detail: None, raw })
}

/// The UUID an offline-mode server gives a player name (UUID v3 of "OfflinePlayer:<name>").
pub fn offline_uuid(name: &str) -> String {
    let mut h = crate::api::md5::digest(format!("OfflinePlayer:{name}").as_bytes());
    h[6] = (h[6] & 0x0f) | 0x30;
    h[8] = (h[8] & 0x3f) | 0x80;
    dashed_uuid(&hex::encode(h))
}

pub fn dashed_uuid(hex: &str) -> String {
    if hex.len() == 32 { format!("{}-{}-{}-{}-{}", &hex[0..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..]) } else { hex.to_string() }
}

fn quote_name(name: &str, bedrock: bool) -> String {
    if bedrock && name.contains(' ') { format!("\"{name}\"") } else { name.to_string() }
}

/// Console commands that change a list on a running server, so it applies without a restart.
pub fn list_command(list: PlayerList, bedrock: bool, add: bool, who: &str, reason: Option<&str>) -> String {
    let r = reason.filter(|r| !r.trim().is_empty()).map(|r| format!(" {r}")).unwrap_or_default();
    match list {
        PlayerList::Whitelist => format!("{} {} {}", if bedrock { "allowlist" } else { "whitelist" }, if add { "add" } else { "remove" }, quote_name(who, bedrock)),
        PlayerList::Ops => format!("{} {}", if add { "op" } else { "deop" }, quote_name(who, bedrock)),
        PlayerList::BannedPlayers => if add { format!("ban {who}{r}") } else { format!("pardon {who}") },
        PlayerList::BannedIps => if add { format!("ban-ip {who}{r}") } else { format!("pardon-ip {who}") },
    }
}

fn looks_like_backup(s: &str) -> bool {
    let l = s.to_lowercase();
    s.len() < 300 && [".zip", ".tar", ".tar.gz", ".tgz", ".7z"].iter().any(|e| l.ends_with(e))
}

/// File names of backups found anywhere in a reply.
pub fn backup_names_in(e: &Value) -> Vec<String> {
    fn last(s: &str) -> String {
        s.rsplit('/').next().unwrap_or(s).to_string()
    }
    fn walk(x: &Value, out: &mut Vec<String>) {
        match x {
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            Value::Object(o) => {
                if let Some(n) = s(o, "filename").or_else(|| s(o, "name")).or_else(|| s(o, "path")) {
                    if looks_like_backup(&n) && !out.contains(&last(&n)) {
                        out.push(last(&n));
                    }
                }
                for (k, v) in o {
                    if !k.to_lowercase().contains("exclu") {
                        walk(v, out);
                    }
                }
            }
            Value::String(st) => {
                if looks_like_backup(st) && !out.contains(&last(st)) {
                    out.push(last(st));
                }
            }
            _ => {}
        }
    }
    let mut out = vec![];
    walk(e, &mut out);
    out
}

pub fn looks_like_backup_name(s: &str) -> bool {
    looks_like_backup(s)
}

// ---------------------------------------------------------------- times, sizes

/// Crafty's timestamps ("2026-10-13 12:00:00", ISO, or epoch seconds) as epoch ms.
pub fn parse_timestamp(raw: Option<&str>) -> Option<i64> {
    let st = raw?.trim();
    if st.is_empty() {
        return None;
    }
    if let Ok(n) = st.parse::<f64>() {
        return Some(if n > 1e11 { n as i64 } else { (n * 1000.0) as i64 });
    }
    use gtk::glib::{DateTime, TimeZone};
    if let Ok(d) = DateTime::from_iso8601(st, Some(&TimeZone::local())) {
        return Some(d.to_unix() * 1000 + (d.microsecond() / 1000) as i64);
    }
    let local = st.replace('T', " ");
    let local = local.split('.').next().unwrap_or("").split('+').next().unwrap_or("").to_string();
    // yyyy-MM-dd HH:mm:ss, MM/dd/yyyy, HH:mm:ss, yyyy/MM/dd HH:mm:ss
    let nums: Vec<i32> = local.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect();
    if nums.len() >= 6 {
        let (y, mo, d) = if nums[0] > 31 { (nums[0], nums[1], nums[2]) } else { (nums[2], nums[0], nums[1]) };
        let dt = DateTime::new(&TimeZone::local(), y, mo, d, nums[3], nums[4], nums[5] as f64).ok()?;
        return Some(dt.to_unix() * 1000);
    }
    None
}

/// Reads "93.4GB", "512 MB" or a raw byte count into bytes.
pub fn parse_size(raw: &str) -> Option<f64> {
    let t0 = raw.trim();
    let split = t0.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(t0.len());
    let (n, unit) = t0.split_at(split);
    if n.is_empty() {
        return None;
    }
    let n: f64 = n.replace(',', ".").parse().ok()?;
    let unit = unit.trim();
    let u = unit.to_uppercase();
    let ok = u.is_empty() || ["B", "K", "KB", "KIB", "M", "MB", "MIB", "G", "GB", "GIB", "T", "TB", "TIB", "P", "PB", "PIB", "KI", "MI", "GI", "TI", "PI"].contains(&u.as_str());
    if !ok {
        return None;
    }
    let exp = match u.chars().next() {
        Some('K') => 1,
        Some('M') => 2,
        Some('G') => 3,
        Some('T') => 4,
        Some('P') => 5,
        _ => 0,
    };
    Some(n * 1024f64.powi(exp))
}

/// Raw byte counts as "12.3 GB"; already formatted strings stay as they are.
pub fn pretty_size(raw: &str) -> String {
    let Some(n) = parse_size(raw) else { return raw.to_string() };
    if n < 1024.0 {
        return format!("{} B", n as i64);
    }
    let units = ["KB", "MB", "GB", "TB", "PB"];
    let mut v = n / 1024.0;
    let mut i = 0;
    while v >= 1024.0 && i < units.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    decimal(&format!("{v:.1} {}", units[i]))
}

/// A number with the phone's decimal mark ("1,5" in Dutch, French and German).
pub fn decimal(s: &str) -> String {
    if crate::i18n::language() == "en" { s.to_string() } else { s.replace('.', ",") }
}

pub fn size_text(bytes: f64) -> String {
    pretty_size(&(bytes as i64).to_string())
}

fn pretty_freq(raw: &str) -> String {
    match raw.trim().parse::<f64>() {
        Ok(n) if n >= 1000.0 => decimal(&format!("{:.2} GHz", n / 1000.0)),
        Ok(n) => format!("{n:.0} MHz"),
        Err(_) => raw.to_string(),
    }
}

// ---------------------------------------------------------------- stats history

#[derive(Clone, Debug, PartialEq)]
pub struct HistoryPoint {
    pub time: i64,
    pub cpu: Option<f64>,
    pub mem_percent: Option<f64>,
    pub players: Option<i64>,
}

pub fn parse_history(root: &Value) -> Vec<HistoryPoint> {
    let data = root.get("data").unwrap_or(root);
    let rows: Vec<Obj> = match data {
        Value::Array(a) => a.iter().filter_map(|x| x.as_object().cloned()).collect(),
        Value::Object(m) => match m.values().find_map(|x| x.as_array()) {
            Some(list) => list.iter().filter_map(|x| x.as_object().cloned()).collect(),
            None => m.values().filter_map(|x| x.as_object().cloned()).collect(),
        },
        _ => vec![],
    };
    let mut out: Vec<HistoryPoint> = rows
        .iter()
        .filter_map(|o| {
            let ts = s(o, "created").or_else(|| s(o, "time")).or_else(|| s(o, "timestamp")).or_else(|| s(o, "date"));
            let time = parse_timestamp(ts.as_deref())?;
            Some(HistoryPoint { time, cpu: num(o, "cpu").or_else(|| num(o, "cpu_usage")), mem_percent: num(o, "mem_percent").or_else(|| num(o, "mem_usage_percent")), players: int(o, "online").or_else(|| int(o, "players_online")) })
        })
        .collect();
    out.sort_by_key(|p| p.time);
    out
}

pub fn downsample(points: &[HistoryPoint], max: usize) -> Vec<HistoryPoint> {
    if points.len() <= max {
        return points.to_vec();
    }
    let step = points.len() as f64 / max as f64;
    (0..max).map(|i| points[(i as f64 * step) as usize].clone()).collect()
}

// ---------------------------------------------------------------- host stats

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiskUsage {
    pub mount: String,
    pub percent: Option<f64>,
    pub used: Option<String>,
    pub total: Option<String>,
    pub free: Option<String>,
    pub used_bytes: Option<f64>,
    pub total_bytes: Option<f64>,
    pub free_bytes: Option<f64>,
}

pub struct StorageTotal {
    pub used: f64,
    pub total: f64,
    pub free: f64,
    pub disks: usize,
}

impl StorageTotal {
    pub fn percent(&self) -> f64 {
        if self.total > 0.0 { self.used / self.total * 100.0 } else { 0.0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct HostStats {
    pub cpu_percent: Option<f64>,
    pub cpu_cores: Option<i64>,
    pub cpu_freq: Option<String>,
    pub mem_percent: Option<f64>,
    pub mem_used: Option<String>,
    pub mem_total: Option<String>,
    pub disks: Vec<DiskUsage>,
    pub boot_time: Option<String>,
}

impl HostStats {
    pub fn is_empty(&self) -> bool {
        self.cpu_percent.is_none() && self.mem_percent.is_none() && self.disks.is_empty()
    }

    pub fn storage_total(&self) -> Option<StorageTotal> {
        let known: Vec<&DiskUsage> = self.disks.iter().filter(|d| d.total_bytes.is_some() && d.used_bytes.is_some()).collect();
        if known.is_empty() {
            return None;
        }
        let total = known.iter().map(|d| d.total_bytes.unwrap()).sum();
        let used = known.iter().map(|d| d.used_bytes.unwrap()).sum();
        let free = known.iter().map(|d| d.free_bytes.unwrap_or((d.total_bytes.unwrap() - d.used_bytes.unwrap()).max(0.0))).sum();
        Some(StorageTotal { used, total, free, disks: known.len() })
    }

    pub fn from_json(root: &Value) -> Self {
        let empty = Obj::new();
        let r = root.as_object().unwrap_or(&empty);
        let o = merge(r, obj(r, "data"));
        Self {
            cpu_percent: num(&o, "cpu_usage").or_else(|| num(&o, "cpu_percent")).or_else(|| num(&o, "cpu")),
            cpu_cores: int(&o, "cpu_cores").or_else(|| int(&o, "cpu_count")),
            cpu_freq: s(&o, "cpu_cur_freq").map(|x| pretty_freq(&x)),
            mem_percent: num(&o, "mem_percent"),
            mem_used: s(&o, "mem_usage").map(|x| pretty_size(&x)),
            mem_total: s(&o, "mem_total").map(|x| pretty_size(&x)),
            disks: parse_disks(o.get("disk_json").or(o.get("disk_data")).or(o.get("disks"))),
            boot_time: s(&o, "boot_time"),
        }
    }

    pub fn merged(prev: Option<&HostStats>, live: &Obj) -> HostStats {
        let mut l = live.clone();
        l.insert("disk_json".into(), live.get("disk_usage").cloned().unwrap_or(Value::String(String::new())));
        let fresh = Self::from_json(&Value::Object(l));
        let Some(prev) = prev else { return fresh };
        HostStats {
            cpu_percent: fresh.cpu_percent.or(prev.cpu_percent),
            cpu_cores: fresh.cpu_cores.or(prev.cpu_cores),
            cpu_freq: fresh.cpu_freq.clone().or(prev.cpu_freq.clone()),
            mem_percent: fresh.mem_percent.or(prev.mem_percent),
            mem_used: fresh.mem_used.clone().or(prev.mem_used.clone()),
            mem_total: prev.mem_total.clone(),
            disks: if fresh.disks.is_empty() { prev.disks.clone() } else { fresh.disks.clone() },
            boot_time: prev.boot_time.clone(),
        }
    }

    /// Prometheus text from /metrics/host, e.g. "CPU_Usage 1.54".
    pub fn from_metrics(text: &str) -> Self {
        let mut cpu = None;
        let mut mem = None;
        for line in text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')) {
            let parts: Vec<&str> = line.split_whitespace().collect();
            let Some(v) = parts.get(1).and_then(|x| x.parse::<f64>().ok()) else { continue };
            match parts[0].split('{').next().unwrap_or("") {
                "CPU_Usage" => cpu = Some(v),
                "Mem_Usage" => mem = Some(v),
                _ => {}
            }
        }
        HostStats { cpu_percent: cpu, mem_percent: mem, ..Default::default() }
    }
}

/// A Python literal (single quotes, True/False/None) as JSON.
pub fn python_to_json(s: &str) -> String {
    let x = s.replace('\'', "\"");
    let mut out = String::new();
    let mut word = String::new();
    let flush = |w: &mut String, out: &mut String| {
        out.push_str(match w.as_str() {
            "True" => "true",
            "False" => "false",
            "None" => "null",
            other => other,
        });
        w.clear();
    };
    for c in x.chars() {
        if c.is_alphanumeric() || c == '_' {
            word.push(c);
        } else {
            flush(&mut word, &mut out);
            out.push(c);
        }
    }
    flush(&mut word, &mut out);
    out
}

fn parse_disks(e: Option<&Value>) -> Vec<DiskUsage> {
    let list: Vec<Obj> = match e {
        Some(Value::Array(a)) => a.iter().filter_map(|x| x.as_object().cloned()).collect(),
        Some(Value::Object(m)) => m.values().filter_map(|x| x.as_object().cloned()).collect(),
        Some(Value::String(st)) => {
            let parsed = serde_json::from_str::<Value>(st).ok().or_else(|| serde_json::from_str::<Value>(&python_to_json(st)).ok());
            return match parsed {
                Some(p @ (Value::Array(_) | Value::Object(_))) => parse_disks(Some(&p)),
                Some(Value::String(inner)) => parse_disks(Some(&Value::String(inner))),
                _ => vec![],
            };
        }
        _ => vec![],
    };
    let mut disks: Vec<(String, DiskUsage, String)> = list
        .iter()
        .map(|d| {
            let total = s(d, "total");
            let used = s(d, "used");
            let tb = total.as_deref().and_then(parse_size);
            let ub = used.as_deref().and_then(parse_size);
            let percent = num(d, "percent_used").or_else(|| num(d, "percent")).or_else(|| match (tb, ub) {
                (Some(t), Some(u)) if t > 0.0 => Some(u / t * 100.0),
                _ => None,
            });
            (
                s(d, "device").unwrap_or_default(),
                DiskUsage {
                    mount: s(d, "mount").or_else(|| s(d, "device")).unwrap_or_else(|| t("Disk").into()),
                    percent,
                    used: used.as_deref().map(pretty_size),
                    total: total.as_deref().map(pretty_size),
                    free: s(d, "free").as_deref().map(pretty_size),
                    used_bytes: ub,
                    total_bytes: tb,
                    free_bytes: s(d, "free").as_deref().and_then(parse_size),
                },
                format!("{}|{}", total.unwrap_or_default(), used.unwrap_or_default()),
            )
        })
        .filter(|(_, u, _)| !["/snap", "/boot", "/etc/", "/proc", "/sys", "/dev"].iter().any(|p| u.mount.starts_with(p)))
        .collect();
    // The same disk mounted in several places shows once, under its shortest path.
    let mut groups: Vec<(String, DiskUsage)> = vec![];
    disks.sort_by_key(|(_, u, _)| u.mount.len());
    for (dev, u, size) in disks {
        let key = format!("{dev}|{size}");
        if !groups.iter().any(|(k, _)| *k == key) {
            groups.push((key, u));
        }
    }
    let mut out: Vec<DiskUsage> = groups.into_iter().map(|(_, u)| u).collect();
    out.sort_by(|a, b| a.mount.cmp(&b.mount));
    out
}

// ---------------------------------------------------------------- files

#[derive(Clone, Debug, PartialEq)]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub can_open: Option<bool>,
}

#[derive(Clone, Debug)]
pub enum FileResult {
    Folder(Vec<FileEntry>),
    Text(String),
}

/// A single name: no separators, not "." or "..", no control characters.
pub fn is_safe_entry_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.chars().any(|c| c == '/' || c == '\\' || (c as u32) < 32 || c as u32 == 127)
}

pub fn has_dot_segment(path: &str) -> bool {
    path.split(['/', '\\']).any(|x| x == "." || x == "..")
}

pub fn join(parent: &str, name: &str) -> String {
    if parent.is_empty() { name.to_string() } else { format!("{}/{}", parent.trim_end_matches('/'), name) }
}

pub fn parse_file_result(root: &Value, requested: &str) -> FileResult {
    match parse_file_result_raw(root, requested) {
        FileResult::Folder(e) => FileResult::Folder(e.into_iter().filter(|x| is_safe_entry_name(&x.name) && !has_dot_segment(&x.path)).collect()),
        r => r,
    }
}

fn entry_from(o: &Obj, key: Option<&str>, parent: &str) -> Option<FileEntry> {
    let raw = s(o, "path").filter(|x| !x.trim().is_empty());
    let name = match key.filter(|k| !k.trim().is_empty()) {
        Some(k) => k.to_string(),
        None => raw?.trim_end_matches('/').rsplit('/').next()?.to_string(),
    };
    let path = join(parent, &name);
    let is_dir = b(o, "dir").or_else(|| b(o, "is_dir")).or_else(|| b(o, "directory")).or_else(|| s(o, "type").map(|x| matches!(x.to_lowercase().as_str(), "dir" | "directory" | "folder"))).unwrap_or(false);
    Some(FileEntry { name, path, is_dir, can_open: b(o, "can_open") })
}

fn sorted(mut v: Vec<FileEntry>) -> Vec<FileEntry> {
    v.sort_by(|a, b| b.is_dir.cmp(&a.is_dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    v
}

fn parse_file_result_raw(root: &Value, requested: &str) -> FileResult {
    match root.get("data") {
        Some(Value::String(x)) => FileResult::Text(x.clone()),
        Some(Value::Number(n)) => FileResult::Text(n.to_string()),
        Some(Value::Array(a)) => FileResult::Folder(sorted(
            a.iter()
                .filter_map(|el| match el {
                    Value::Object(o) => entry_from(o, s(o, "name").as_deref(), requested),
                    Value::String(n) => Some(FileEntry { name: n.trim_end_matches('/').to_string(), path: join(requested, n.trim_end_matches('/')), is_dir: n.ends_with('/'), can_open: None }),
                    _ => None,
                })
                .collect(),
        )),
        Some(Value::Object(d)) => {
            if let Some(c) = s(d, "contents").or_else(|| s(d, "content")) {
                return FileResult::Text(c);
            }
            FileResult::Folder(sorted(
                d.iter()
                    .filter_map(|(k, v)| {
                        let o = v.as_object()?;
                        if k == "root_path" || b(o, "top") == Some(true) {
                            return None;
                        }
                        entry_from(o, Some(k), requested)
                    })
                    .collect(),
            ))
        }
        _ => FileResult::Folder(vec![]),
    }
}

// ---------------------------------------------------------------- panel: audit log, users, roles

#[derive(Clone, Debug, PartialEq)]
pub struct AuditEntry {
    pub time: String,
    pub user: String,
    pub message: String,
    pub server_id: Option<String>,
    pub source_ip: Option<String>,
}

fn real(v: Option<String>) -> Option<String> {
    v.filter(|x| !x.trim().is_empty() && !x.eq_ignore_ascii_case("none") && !x.eq_ignore_ascii_case("null"))
}

impl AuditEntry {
    pub fn from(o: &Obj) -> Self {
        Self {
            time: s(o, "time").unwrap_or_default(),
            user: s(o, "user_name").or_else(|| s(o, "user_id")).unwrap_or_default(),
            message: s(o, "log_msg").unwrap_or_default(),
            server_id: real(s(o, "server_id")),
            source_ip: real(s(o, "source_ip")),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelUser {
    pub id: String,
    pub username: String,
    pub enabled: bool,
    pub superuser: bool,
    pub roles: Vec<String>,
}

impl PanelUser {
    /// The answer has the user's roles, each with its id. (The editor writes them back as a whole.)
    pub fn roles_said(o: &Obj) -> bool {
        o.get("roles").and_then(|r| r.as_array()).is_some_and(|a| a.iter().all(|r| r.as_object().and_then(|x| s(x, "role_id")).or_else(|| prim(r)).is_some()))
    }
    pub fn from(o: &Obj) -> Option<Self> {
        let id = s(o, "user_id")?;
        let roles = o.get("roles").and_then(|r| r.as_array()).map(|a| a.iter().filter_map(|r| r.as_object().and_then(|x| s(x, "role_id")).or_else(|| prim(r))).collect()).unwrap_or_default();
        Some(Self { id, username: s(o, "username").unwrap_or_default(), enabled: b(o, "enabled").unwrap_or(true), superuser: b(o, "superuser").unwrap_or(false), roles })
    }
}

/// The three panel-wide permissions, in the order of Crafty's permission mask.
pub const CRAFTY_PERMISSIONS: [&str; 3] = ["SERVER_CREATION", "USER_CONFIG", "ROLES_CONFIG"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct UserPermissions {
    pub enabled: Vec<&'static str>,
    /// How many servers, users or roles they may make (-1 = no limit).
    pub limits: Vec<(&'static str, i64)>,
}

impl UserPermissions {
    /// The answer has the mask and all three limits: without them, "none" and "no limit" would be shown and saved.
    pub fn said(root: &Value) -> bool {
        root.get("data").and_then(|d| d.as_object()).is_some_and(|o| {
            s(o, "permissions").is_some_and(|m| m.len() >= CRAFTY_PERMISSIONS.len()) && obj(o, "limits").is_some_and(|l| CRAFTY_PERMISSIONS.iter().all(|p| int(l, p).is_some()))
        })
    }
    pub fn from(root: &Value) -> Self {
        let empty = Obj::new();
        let o = root.get("data").and_then(|d| d.as_object()).unwrap_or(&empty);
        let mask: Vec<char> = s(o, "permissions").unwrap_or_default().chars().collect();
        let limits = obj(o, "limits");
        Self {
            enabled: CRAFTY_PERMISSIONS.iter().enumerate().filter(|(i, _)| mask.get(*i) == Some(&'1')).map(|(_, p)| *p).collect(),
            limits: CRAFTY_PERMISSIONS.iter().map(|p| (*p, limits.and_then(|l| int(l, p)).unwrap_or(-1))).collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct PanelRole {
    pub id: String,
    pub name: String,
    pub mfa_required: bool,
}

impl PanelRole {
    pub fn from(o: &Obj) -> Option<Self> {
        Some(Self { id: s(o, "role_id")?, name: s(o, "role_name").unwrap_or_default(), mfa_required: b(o, "mfa_required").unwrap_or(false) })
    }
}

/// What a role may do on one server, in the order of Crafty's 8-character permission mask.
pub const SERVER_PERMISSIONS: [&str; 8] = ["COMMANDS", "TERMINAL", "LOGS", "SCHEDULE", "BACKUP", "FILES", "CONFIG", "PLAYERS"];

#[derive(Clone, Debug, PartialEq)]
pub struct RoleServer {
    pub server_id: String,
    pub permissions: Vec<&'static str>,
}

impl RoleServer {
    /// Every server of a role with its mask, or None: the editor writes them back as a whole, so nothing may be missing.
    pub fn all(root: &Value) -> Option<Vec<Self>> {
        root.get("data")?.as_array()?.iter().map(|v| v.as_object().filter(|o| s(o, "permissions").is_some()).and_then(Self::from)).collect()
    }
    pub fn mask_of(perms: &[&str]) -> String {
        SERVER_PERMISSIONS.iter().map(|p| if perms.contains(p) { '1' } else { '0' }).collect()
    }
    pub fn parse_mask(mask: &str) -> Vec<&'static str> {
        let m: Vec<char> = mask.chars().collect();
        SERVER_PERMISSIONS.iter().enumerate().filter(|(i, _)| m.get(*i) == Some(&'1')).map(|(_, p)| *p).collect()
    }
    pub fn from(o: &Obj) -> Option<Self> {
        Some(Self { server_id: s(o, "server_id")?, permissions: Self::parse_mask(&s(o, "permissions").unwrap_or_default()) })
    }
}

/// "paper-1.21.1.jar" -> "Paper 1.21.1"; "server.jar" -> None.
pub fn version_from_jar(executable: Option<&str>) -> Option<String> {
    let name = executable?.rsplit('/').next()?.trim_end_matches(".jar");
    let chars: Vec<char> = name.chars().collect();
    let mut i = 0;
    while i < chars.len() && chars[i].is_ascii_alphabetic() {
        i += 1;
    }
    let brand: String = chars[..i].iter().collect();
    while i < chars.len() && matches!(chars[i], '-' | '_' | ' ') {
        i += 1;
    }
    let rest: String = chars[i..].iter().collect();
    // \d+\.\d+(\.\d+)?([-.][\w.]+)?
    let mut j = 0;
    let rc: Vec<char> = rest.chars().collect();
    let digits = |j: &mut usize| {
        let s0 = *j;
        while *j < rc.len() && rc[*j].is_ascii_digit() {
            *j += 1;
        }
        *j > s0
    };
    if !digits(&mut j) || j >= rc.len() || rc[j] != '.' {
        return None;
    }
    j += 1;
    if !digits(&mut j) {
        return None;
    }
    if j < rc.len() && rc[j] == '.' {
        let save = j;
        j += 1;
        if !digits(&mut j) {
            j = save;
        }
    }
    if j < rc.len() && (rc[j] == '-' || rc[j] == '.') {
        let save = j;
        j += 1;
        let s0 = j;
        while j < rc.len() && (rc[j].is_alphanumeric() || rc[j] == '_' || rc[j] == '.') {
            j += 1;
        }
        if j == s0 {
            j = save;
        }
    }
    let ver: String = rc[..j].iter().collect();
    let ver = ver.split("-build").next().unwrap_or("").split("-R").next().unwrap_or("").to_string();
    let brand = (!brand.is_empty() && !brand.eq_ignore_ascii_case("server") && !brand.eq_ignore_ascii_case("minecraft")).then(|| {
        let mut c = brand.chars();
        c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
    });
    Some([brand, Some(ver)].into_iter().flatten().collect::<Vec<_>>().join(" "))
}

#[cfg(test)]
mod rights_tests {
    use super::*;

    #[test]
    fn rights_that_were_not_sent_are_not_none() {
        let v = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        assert_eq!(RoleServer::all(&v(r#"{"status":"ok","data":[]}"#)), Some(vec![]));
        assert_eq!(RoleServer::all(&v(r#"{"status":"ok","data":[{"server_id":"a","permissions":"10000000"}]}"#)).unwrap().len(), 1);
        for bad in [r#"{"status":"ok"}"#, r#"{"data":null}"#, r#"{"data":{}}"#, r#"{"data":[{"server_id":"a"}]}"#, r#"{"data":[{"permissions":"10000000"}]}"#, r#"{"data":[3]}"#] {
            assert_eq!(RoleServer::all(&v(bad)), None, "{bad}");
        }
        assert!(UserPermissions::said(&v(r#"{"data":{"permissions":"000","limits":{"SERVER_CREATION":-1,"USER_CONFIG":0,"ROLES_CONFIG":2}}}"#)));
        for bad in [
            r#"{"status":"ok"}"#,
            r#"{"data":{"permissions":"000"}}"#,
            r#"{"data":{"permissions":"000","limits":{"SERVER_CREATION":-1,"USER_CONFIG":0}}}"#,
            r#"{"data":{"permissions":"000","limits":{"SERVER_CREATION":-1,"USER_CONFIG":0,"ROLES_CONFIG":null}}}"#,
            r#"{"data":{"permissions":"","limits":{"SERVER_CREATION":-1,"USER_CONFIG":0,"ROLES_CONFIG":2}}}"#,
        ] {
            assert!(!UserPermissions::said(&v(bad)), "{bad}");
        }
        let roles = |s: &str| PanelUser::roles_said(v(s).as_object().unwrap());
        assert!(roles(r#"{"roles":[]}"#) && roles(r#"{"roles":[1,"2",{"role_id":3}]}"#));
        assert!(!roles("{}") && !roles(r#"{"roles":null}"#) && !roles(r#"{"roles":[{}]}"#));
    }
}
