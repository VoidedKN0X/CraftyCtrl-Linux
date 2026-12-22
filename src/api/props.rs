// SPDX-License-Identifier: GPL-3.0-only
//! server.properties (ServerProperties.kt): every known setting for Java and Bedrock, plus a
//! line-preserving editor. Keys found in the file but not listed here still show up (under "Other").

use crate::i18n::t;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum K {
    Bool,
    Int,
    Text,
    Secret,
    Choice,
}

#[derive(Clone, Debug)]
pub struct P {
    pub key: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub kind: K,
    pub default: &'static str,
    pub help: Option<&'static str>,
    pub choices: &'static [&'static str],
    pub min: Option<i64>,
    pub max: Option<i64>,
}

/// The groups in the order they're shown, with their titles.
pub fn groups() -> Vec<(&'static str, &'static str)> {
    vec![
        ("gameplay", t("Gameplay")),
        ("players", t("Players & access")),
        ("world", t("World")),
        ("performance", t("Performance")),
        ("network", t("Network")),
        ("packs", t("Resource packs")),
        ("rcon", t("RCON, query & management")),
        ("advanced", t("Advanced")),
        ("other", t("Other")),
    ]
}

/// Vanilla Java Edition server.properties keys (including ones newer or older versions use).
pub fn java() -> Vec<P> {
    vec![
        // Gameplay
        P { key: "gamemode", label: t("Default game mode"), group: "gameplay", kind: K::Choice, default: "survival", help: None, choices: &["survival", "creative", "adventure", "spectator"], min: None, max: None },
        P { key: "force-gamemode", label: t("Force game mode on join"), group: "gameplay", kind: K::Bool, default: "false", help: Some(t("Players are put back in the default game mode whenever they join.")), choices: &[], min: None, max: None },
        P { key: "difficulty", label: t("Difficulty"), group: "gameplay", kind: K::Choice, default: "easy", help: None, choices: &["peaceful", "easy", "normal", "hard"], min: None, max: None },
        P { key: "hardcore", label: t("Hardcore"), group: "gameplay", kind: K::Bool, default: "false", help: Some(t("Players are banned when they die.")), choices: &[], min: None, max: None },
        P { key: "pvp", label: "PvP", group: "gameplay", kind: K::Bool, default: "true", help: Some(t("Older versions; newer ones use the pvp game rule.")), choices: &[], min: None, max: None },
        P { key: "allow-flight", label: t("Allow flight"), group: "gameplay", kind: K::Bool, default: "false", help: Some(t("Stops survival players with fly mods from being kicked.")), choices: &[], min: None, max: None },
        P { key: "allow-nether", label: t("Allow the Nether"), group: "gameplay", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "enable-command-block", label: t("Command blocks"), group: "gameplay", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "spawn-monsters", label: t("Spawn monsters"), group: "gameplay", kind: K::Bool, default: "true", help: Some(t("Older versions only.")), choices: &[], min: None, max: None },
        P { key: "spawn-animals", label: t("Spawn animals"), group: "gameplay", kind: K::Bool, default: "true", help: Some(t("Older versions only.")), choices: &[], min: None, max: None },
        P { key: "spawn-npcs", label: t("Spawn villagers"), group: "gameplay", kind: K::Bool, default: "true", help: Some(t("Older versions only.")), choices: &[], min: None, max: None },
        P { key: "spawn-protection", label: t("Spawn protection radius"), group: "gameplay", kind: K::Int, default: "16", help: Some(t("Blocks around spawn only operators can change. 0 turns it off.")), choices: &[], min: Some(0), max: None },
        // Players & access
        P { key: "max-players", label: t("Max players"), group: "players", kind: K::Int, default: "20", help: None, choices: &[], min: Some(0), max: Some(2147483647) },
        P { key: "motd", label: t("Message of the day"), group: "players", kind: K::Text, default: "A Minecraft Server", help: Some(t("Shown in the multiplayer server list.")), choices: &[], min: None, max: None },
        P { key: "white-list", label: t("Whitelist"), group: "players", kind: K::Bool, default: "false", help: Some(t("Only whitelisted players can join.")), choices: &[], min: None, max: None },
        P { key: "enforce-whitelist", label: t("Enforce whitelist"), group: "players", kind: K::Bool, default: "false", help: Some(t("Kick players who aren't whitelisted when the whitelist is reloaded.")), choices: &[], min: None, max: None },
        P { key: "online-mode", label: t("Online mode"), group: "players", kind: K::Bool, default: "true", help: Some(t("Check accounts with Mojang. Turning this off allows cracked clients and is unsafe.")), choices: &[], min: None, max: None },
        P { key: "enforce-secure-profile", label: t("Require signed chat"), group: "players", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "prevent-proxy-connections", label: t("Block VPN/proxy connections"), group: "players", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "hide-online-players", label: t("Hide online players"), group: "players", kind: K::Bool, default: "false", help: Some(t("Don't show the player list in server pings.")), choices: &[], min: None, max: None },
        P { key: "player-idle-timeout", label: t("Idle kick (minutes)"), group: "players", kind: K::Int, default: "0", help: Some(t("0 never kicks idle players.")), choices: &[], min: Some(0), max: None },
        P { key: "op-permission-level", label: t("Operator permission level"), group: "players", kind: K::Int, default: "4", help: None, choices: &[], min: Some(0), max: Some(4) },
        P { key: "function-permission-level", label: t("Function permission level"), group: "players", kind: K::Int, default: "2", help: None, choices: &[], min: Some(0), max: Some(4) },
        P { key: "broadcast-console-to-ops", label: t("Show console commands to ops"), group: "players", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "log-ips", label: t("Log player IPs"), group: "players", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "accepts-transfers", label: t("Accept transfers"), group: "players", kind: K::Bool, default: "false", help: Some(t("Allow players to be transferred here from another server.")), choices: &[], min: None, max: None },
        P { key: "bug-report-link", label: t("Bug report link"), group: "players", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        // World
        P { key: "level-name", label: t("World folder name"), group: "world", kind: K::Text, default: "world", help: None, choices: &[], min: None, max: None },
        P { key: "level-seed", label: t("World seed"), group: "world", kind: K::Text, default: "", help: Some(t("Only used when a new world is generated.")), choices: &[], min: None, max: None },
        P { key: "level-type", label: t("World type"), group: "world", kind: K::Choice, default: "minecraft:normal", help: None, choices: &["minecraft:normal", "minecraft:flat", "minecraft:large_biomes", "minecraft:amplified", "minecraft:single_biome_surface"], min: None, max: None },
        P { key: "generator-settings", label: t("Generator settings (JSON)"), group: "world", kind: K::Text, default: "{}", help: None, choices: &[], min: None, max: None },
        P { key: "generate-structures", label: t("Generate structures"), group: "world", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "max-world-size", label: t("Max world radius"), group: "world", kind: K::Int, default: "29999984", help: None, choices: &[], min: Some(1), max: Some(29999984) },
        P { key: "initial-enabled-packs", label: t("Initially enabled data packs"), group: "world", kind: K::Text, default: "vanilla", help: None, choices: &[], min: None, max: None },
        P { key: "initial-disabled-packs", label: t("Initially disabled data packs"), group: "world", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "region-file-compression", label: t("Region file compression"), group: "world", kind: K::Choice, default: "deflate", help: None, choices: &["deflate", "lz4", "none"], min: None, max: None },
        // Performance
        P { key: "view-distance", label: t("View distance (chunks)"), group: "performance", kind: K::Int, default: "10", help: None, choices: &[], min: Some(3), max: Some(32) },
        P { key: "simulation-distance", label: t("Simulation distance (chunks)"), group: "performance", kind: K::Int, default: "10", help: None, choices: &[], min: Some(3), max: Some(32) },
        P { key: "entity-broadcast-range-percentage", label: t("Entity visibility range (%)"), group: "performance", kind: K::Int, default: "100", help: None, choices: &[], min: Some(10), max: Some(1000) },
        P { key: "max-tick-time", label: t("Watchdog max tick time (ms)"), group: "performance", kind: K::Int, default: "60000", help: Some(t("-1 disables the watchdog.")), choices: &[], min: Some(-1), max: None },
        P { key: "max-chained-neighbor-updates", label: t("Max chained neighbour updates"), group: "performance", kind: K::Int, default: "1000000", help: None, choices: &[], min: None, max: None },
        P { key: "pause-when-empty-seconds", label: t("Pause when empty (seconds)"), group: "performance", kind: K::Int, default: "60", help: Some(t("0 or less never pauses.")), choices: &[], min: None, max: None },
        P { key: "sync-chunk-writes", label: t("Synchronous chunk writes"), group: "performance", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "use-native-transport", label: t("Native transport (Linux)"), group: "performance", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        // Network
        P { key: "server-port", label: t("Server port"), group: "network", kind: K::Int, default: "25565", help: Some(t("Keep this the same as the port in Crafty's server config.")), choices: &[], min: Some(1), max: Some(65535) },
        P { key: "server-ip", label: t("Bind address"), group: "network", kind: K::Text, default: "", help: Some(t("Leave empty to listen on all addresses.")), choices: &[], min: None, max: None },
        P { key: "network-compression-threshold", label: t("Network compression threshold"), group: "network", kind: K::Int, default: "256", help: None, choices: &[], min: Some(-1), max: None },
        P { key: "rate-limit", label: t("Packet rate limit"), group: "network", kind: K::Int, default: "0", help: Some(t("0 disables it.")), choices: &[], min: Some(0), max: None },
        P { key: "enable-status", label: t("Show in server list"), group: "network", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "status-heartbeat-interval", label: t("Status heartbeat interval"), group: "network", kind: K::Int, default: "0", help: None, choices: &[], min: Some(0), max: None },
        // Resource packs
        P { key: "resource-pack", label: t("Resource pack URL"), group: "packs", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "resource-pack-sha1", label: t("Resource pack SHA-1"), group: "packs", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "resource-pack-id", label: t("Resource pack UUID"), group: "packs", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "resource-pack-prompt", label: t("Resource pack prompt"), group: "packs", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "require-resource-pack", label: t("Require resource pack"), group: "packs", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        // RCON, query & management
        P { key: "enable-rcon", label: "RCON", group: "rcon", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "rcon.port", label: t("RCON port"), group: "rcon", kind: K::Int, default: "25575", help: None, choices: &[], min: Some(1), max: Some(65535) },
        P { key: "rcon.password", label: t("RCON password"), group: "rcon", kind: K::Secret, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "broadcast-rcon-to-ops", label: t("Show RCON commands to ops"), group: "rcon", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "enable-query", label: t("Query (GameSpy4)"), group: "rcon", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "query.port", label: t("Query port"), group: "rcon", kind: K::Int, default: "25565", help: None, choices: &[], min: Some(1), max: Some(65535) },
        P { key: "management-server-enabled", label: t("Management server"), group: "rcon", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "management-server-host", label: t("Management server host"), group: "rcon", kind: K::Text, default: "localhost", help: None, choices: &[], min: None, max: None },
        P { key: "management-server-port", label: t("Management server port"), group: "rcon", kind: K::Int, default: "0", help: None, choices: &[], min: Some(0), max: Some(65535) },
        P { key: "management-server-secret", label: t("Management server secret"), group: "rcon", kind: K::Secret, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "management-server-tls-enabled", label: t("Management server TLS"), group: "rcon", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "management-server-tls-keystore", label: t("TLS keystore path"), group: "rcon", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "management-server-tls-keystore-password", label: t("TLS keystore password"), group: "rcon", kind: K::Secret, default: "", help: None, choices: &[], min: None, max: None },
        // Advanced
        P { key: "enable-jmx-monitoring", label: t("JMX monitoring"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "text-filtering-config", label: t("Text filtering config"), group: "advanced", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        P { key: "text-filtering-version", label: t("Text filtering version"), group: "advanced", kind: K::Int, default: "0", help: None, choices: &[], min: Some(0), max: None },
    ]
}

/// Bedrock Dedicated Server server.properties keys.
pub fn bedrock() -> Vec<P> {
    vec![
        // Gameplay
        P { key: "gamemode", label: t("Default game mode"), group: "gameplay", kind: K::Choice, default: "survival", help: None, choices: &["survival", "creative", "adventure"], min: None, max: None },
        P { key: "force-gamemode", label: t("Force game mode"), group: "gameplay", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "difficulty", label: t("Difficulty"), group: "gameplay", kind: K::Choice, default: "easy", help: None, choices: &["peaceful", "easy", "normal", "hard"], min: None, max: None },
        P { key: "allow-cheats", label: t("Allow cheats"), group: "gameplay", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "default-player-permission-level", label: t("New player permission"), group: "gameplay", kind: K::Choice, default: "member", help: None, choices: &["visitor", "member", "operator"], min: None, max: None },
        P { key: "disable-player-interaction", label: t("Disable player interaction"), group: "gameplay", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        // Players & access
        P { key: "server-name", label: t("Server name"), group: "players", kind: K::Text, default: "Dedicated Server", help: None, choices: &[], min: None, max: None },
        P { key: "max-players", label: t("Max players"), group: "players", kind: K::Int, default: "10", help: None, choices: &[], min: Some(1), max: None },
        P { key: "online-mode", label: t("Require Xbox sign-in"), group: "players", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "allow-list", label: t("Allowlist"), group: "players", kind: K::Bool, default: "false", help: Some(t("Only players on the allowlist can join.")), choices: &[], min: None, max: None },
        P { key: "player-idle-timeout", label: t("Idle kick (minutes)"), group: "players", kind: K::Int, default: "30", help: None, choices: &[], min: Some(0), max: None },
        P { key: "chat-restriction", label: t("Chat restriction"), group: "players", kind: K::Choice, default: "None", help: None, choices: &["None", "Dropped", "Disabled"], min: None, max: None },
        P { key: "disable-persona", label: t("Disable persona skins"), group: "players", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "disable-custom-skins", label: t("Disable custom skins"), group: "players", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "texturepack-required", label: t("Require the world's resource packs"), group: "packs", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        // World
        P { key: "level-name", label: t("World name"), group: "world", kind: K::Text, default: "Bedrock level", help: None, choices: &[], min: None, max: None },
        P { key: "level-seed", label: t("World seed"), group: "world", kind: K::Text, default: "", help: None, choices: &[], min: None, max: None },
        // Performance
        P { key: "view-distance", label: t("View distance (chunks)"), group: "performance", kind: K::Int, default: "32", help: None, choices: &[], min: Some(5), max: None },
        P { key: "tick-distance", label: t("Tick distance (chunks)"), group: "performance", kind: K::Int, default: "4", help: None, choices: &[], min: Some(4), max: Some(12) },
        P { key: "max-threads", label: t("Max threads"), group: "performance", kind: K::Int, default: "8", help: Some(t("0 uses as many as possible.")), choices: &[], min: Some(0), max: None },
        P { key: "client-side-chunk-generation-enabled", label: t("Client-side chunk generation"), group: "performance", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "server-build-radius-ratio", label: t("Server build radius ratio"), group: "performance", kind: K::Text, default: "Disabled", help: None, choices: &[], min: None, max: None },
        // Network
        P { key: "server-port", label: t("IPv4 port"), group: "network", kind: K::Int, default: "19132", help: Some(t("Keep this the same as the port in Crafty's server config.")), choices: &[], min: Some(1), max: Some(65535) },
        P { key: "server-portv6", label: t("IPv6 port"), group: "network", kind: K::Int, default: "19133", help: None, choices: &[], min: Some(1), max: Some(65535) },
        P { key: "enable-lan-visibility", label: t("Visible on LAN"), group: "network", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        P { key: "compression-threshold", label: t("Compression threshold"), group: "network", kind: K::Int, default: "1", help: None, choices: &[], min: Some(0), max: Some(65535) },
        P { key: "compression-algorithm", label: t("Compression algorithm"), group: "network", kind: K::Choice, default: "zlib", help: None, choices: &["zlib", "snappy"], min: None, max: None },
        P { key: "block-network-ids-are-hashes", label: t("Hashed block network IDs"), group: "network", kind: K::Bool, default: "true", help: None, choices: &[], min: None, max: None },
        // Anti-cheat / movement
        P { key: "server-authoritative-block-breaking", label: t("Server-checked block breaking"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "server-authoritative-block-breaking-pick-range-scalar", label: t("Block breaking range scalar"), group: "advanced", kind: K::Text, default: "1.5", help: None, choices: &[], min: None, max: None },
        P { key: "correct-player-movement", label: t("Correct player movement"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "player-movement-score-threshold", label: t("Movement score threshold"), group: "advanced", kind: K::Int, default: "20", help: None, choices: &[], min: Some(0), max: None },
        P { key: "player-movement-action-direction-threshold", label: t("Movement direction threshold"), group: "advanced", kind: K::Text, default: "0.85", help: None, choices: &[], min: None, max: None },
        P { key: "player-movement-distance-threshold", label: t("Movement distance threshold"), group: "advanced", kind: K::Text, default: "0.3", help: None, choices: &[], min: None, max: None },
        P { key: "player-movement-duration-threshold-in-ms", label: t("Movement duration threshold (ms)"), group: "advanced", kind: K::Int, default: "500", help: None, choices: &[], min: Some(0), max: None },
        // Logging / scripting / telemetry
        P { key: "content-log-file-enabled", label: t("Content log file"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "content-log-level", label: t("Content log level"), group: "advanced", kind: K::Choice, default: "info", help: None, choices: &["verbose", "info", "warning", "error"], min: None, max: None },
        P { key: "content-log-console-output-enabled", label: t("Content log in console"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "emit-server-telemetry", label: t("Server telemetry"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "allow-outbound-script-debugging", label: t("Outbound script debugging"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "allow-inbound-script-debugging", label: t("Inbound script debugging"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
        P { key: "script-debugger-auto-attach", label: t("Script debugger auto-attach"), group: "advanced", kind: K::Bool, default: "false", help: None, choices: &[], min: None, max: None },
    ]
}

/// A parsed server.properties that remembers its exact lines (comments, order, blank lines), so saving
/// only touches the values that changed and appends keys that weren't there.
pub struct PropertiesFile {
    bom: bool,
    newline: &'static str,
    lines: Vec<String>,
}

fn parse(line: &str) -> Option<(String, String)> {
    let l = line.trim_start();
    if l.is_empty() || l.starts_with('#') || l.starts_with('!') {
        return None;
    }
    let sep = l.find(['=', ':']).filter(|i| *i > 0)?;
    Some((l[..sep].trim().to_string(), l[sep + 1..].trim_start().to_string()))
}

impl PropertiesFile {
    pub fn new(text: &str) -> Self {
        let bom = text.starts_with('\u{feff}');
        let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
        let body = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
        Self { bom, newline, lines: body.split('\n').map(str::to_string).collect() }
    }

    /// Later lines win for duplicate keys, the same as Java's Properties. In file order.
    pub fn values(&self) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = vec![];
        for (k, v) in self.lines.iter().filter_map(|l| parse(l)) {
            if let Some(x) = out.iter_mut().find(|(ok, _)| *ok == k) {
                x.1 = v;
            } else {
                out.push((k, v));
            }
        }
        out
    }

    /// The file text with [changes] applied (key -> new raw value), in its original line endings.
    pub fn render(&self, changes: &[(String, String)]) -> String {
        let mut seen: Vec<String> = vec![];
        let mut out: Vec<String> = self
            .lines
            .iter()
            .map(|line| match parse(line) {
                Some((k, _)) => match changes.iter().find(|(ck, _)| *ck == k) {
                    Some((_, v)) => {
                        seen.push(k.clone());
                        format!("{k}={v}")
                    }
                    None => line.clone(),
                },
                None => line.clone(),
            })
            .collect();
        while out.last().map(|l| l.is_empty()).unwrap_or(false) {
            out.pop();
        }
        for (k, v) in changes {
            if !seen.contains(k) {
                out.push(format!("{k}={v}"));
            }
        }
        format!("{}{}{}", if self.bom { "\u{feff}" } else { "" }, out.join(self.newline), self.newline)
    }
}

/// The four hex digits of a \\uXXXX that starts at `i`.
fn unit(c: &[char], i: usize) -> Option<u16> {
    if c.get(i) != Some(&'\\') || c.get(i + 1) != Some(&'u') {
        return None;
    }
    let d = c.get(i + 2..i + 6)?;
    d.iter().try_fold(0u16, |n, x| Some(n << 4 | x.to_digit(16)? as u16))
}

/// Java writes ':', '=', '#', '!' and non-ASCII escaped (minecraft\:normal, é). Show them plainly.
pub fn unescape(v: &str) -> String {
    let c: Vec<char> = v.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < c.len() {
        if c[i] == '\\' && i + 1 < c.len() {
            let n = c[i + 1];
            // An emoji is written as two halves (UTF-16), one after the other.
            if let Some(hi) = unit(&c, i) {
                let pair = unit(&c, i + 6).and_then(|lo| char::decode_utf16([hi, lo]).next()?.ok()).filter(|x| x.len_utf16() == 2);
                out.push(pair.or(char::from_u32(hi as u32)).unwrap_or('\u{fffd}'));
                i += if pair.is_some() { 12 } else { 6 };
                continue;
            }
            out.push(match n {
                't' => '\t',
                'n' => '\n',
                'r' => '\r',
                'f' => '\u{c}',
                x => x,
            });
            i += 2;
        } else {
            out.push(c[i]);
            i += 1;
        }
    }
    out
}

/// Escapes a value the way Java's Properties.store does (Minecraft reads it back the same way).
pub fn escape(v: &str) -> String {
    let mut out = String::new();
    for (idx, ch) in v.chars().enumerate() {
        match ch {
            '\\' => out.push_str("\\\\"),
            ':' | '=' | '#' | '!' => {
                out.push('\\');
                out.push(ch);
            }
            ' ' if idx == 0 => out.push_str("\\ "),
            '\n' => out.push_str("\\n"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{:04x}", u));
                }
            }
            c => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(k: &str, v: &str) -> (String, String) {
        (k.into(), v.into())
    }

    const FILE: &str = "#Minecraft server properties\n#Tue Dec 22 10:00:00 UTC 2026\n\nmotd=A Minecraft Server\nmax-players = 20\npvp:true\nlevel-seed=\n";

    #[test]
    fn only_changed_lines_are_written() {
        let f = PropertiesFile::new(FILE);
        assert_eq!(f.render(&[]), FILE);
        assert_eq!(f.render(&[set("max-players", "8")]), FILE.replace("max-players = 20", "max-players=8"));
        assert_eq!(f.render(&[set("pvp", "false"), set("white-list", "true")]), FILE.replace("pvp:true", "pvp=false") + "white-list=true\n");
    }

    #[test]
    fn windows_files_stay_windows_files() {
        let crlf = format!("\u{feff}{}", FILE.replace('\n', "\r\n"));
        let f = PropertiesFile::new(&crlf);
        assert_eq!(f.render(&[]), crlf);
        assert_eq!(f.render(&[set("max-players", "8")]), crlf.replace("max-players = 20", "max-players=8"));
        assert_eq!(f.values()[0], set("motd", "A Minecraft Server"));
    }

    #[test]
    fn values_as_java_reads_them() {
        let f = PropertiesFile::new("a=1\n  b = x = y\n!c=2\n=lost\nno separator\na=3\nurl=http\\://a\\=b");
        assert_eq!(f.values(), [set("a", "3"), set("b", "x = y"), set("url", "http\\://a\\=b")]);
        // Both lines of a key change, so the last one can't win with the old value.
        assert_eq!(PropertiesFile::new("a=1\na=3\n").render(&[set("a", "2")]), "a=2\na=2\n");
        assert_eq!(PropertiesFile::new("").render(&[set("a", "2")]), "a=2\n");
    }

    #[test]
    fn escapes_there_and_back() {
        assert_eq!(escape("minecraft:normal"), "minecraft\\:normal");
        assert_eq!(escape(" é😀 #1"), "\\ \\u00e9\\ud83d\\ude00 \\#1");
        for v in ["", " led", "a b ", "C:\\dir", "é😀=!", "two\nlines", "§aGreen §lbold", "\\u0041", "tab\t"] {
            assert_eq!(unescape(&escape(v)), v, "{v:?}");
        }
    }

    #[test]
    fn odd_escapes() {
        assert_eq!(unescape("\\u00A7a"), "§a");
        assert_eq!(unescape("\\ud83d\\uDE00!"), "😀!");
        // Half an emoji, too few digits, a sign, a lone backslash: nothing is lost around it.
        assert_eq!(unescape("a\\ud83db"), "a\u{fffd}b");
        assert_eq!(unescape("\\ud83d\\u0041"), "\u{fffd}A");
        assert_eq!(unescape("\\u12"), "u12");
        assert_eq!(unescape("\\u+123"), "u+123");
        assert_eq!(unescape("end\\"), "end\\");
    }

    #[test]
    fn every_setting_has_a_sound_default() {
        for list in [java(), bedrock()] {
            for (i, p) in list.iter().enumerate() {
                assert!(list[..i].iter().all(|q| q.key != p.key), "{} is there twice", p.key);
                match p.kind {
                    K::Choice => assert!(p.choices.contains(&p.default), "{}", p.key),
                    K::Bool => assert!(["true", "false"].contains(&p.default), "{}", p.key),
                    K::Int => {
                        let n: i64 = p.default.parse().unwrap_or_else(|_| panic!("{}", p.key));
                        assert!(p.min.is_none_or(|m| n >= m) && p.max.is_none_or(|m| n <= m), "{}", p.key);
                    }
                    _ => {}
                }
            }
        }
    }
}
