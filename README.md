# CraftyCtrl for Linux phones

[![Tests](https://github.com/VoidedKN0X/CraftyCtrl-Linux/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/VoidedKN0X/CraftyCtrl-Linux/actions/workflows/ci.yml) [![Latest release](https://img.shields.io/github/v/release/VoidedKN0X/CraftyCtrl-Linux?label=release)](https://github.com/VoidedKN0X/CraftyCtrl-Linux/releases/latest) [![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue)](LICENSE)

A native GTK4/libadwaita version of [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl), the app that
manages your Minecraft servers on [Crafty Controller 4](https://craftycontrol.com), for Linux phones
(postmarketOS/Alpine, Phosh). Written in Rust against Crafty's REST API v2 and its WebSocket, with the
Android app's Ctrl Tonal look. No Android runtime, no emulation, no web view.

## Screenshots

<p>
  <img src="data/screenshots/1-servers.png" width="200" alt="All servers with players, memory and storage">
  <img src="data/screenshots/2-server.png" width="200" alt="A server: players, CPU, memory and controls">
  <img src="data/screenshots/3-host.png" width="200" alt="The host: CPU, memory and storage">
</p>

## Features

Everything CraftyCtrl for Android does, on a Linux phone:

**Servers**: the server list with live status, CPU, memory, players and uptime, players online as the
ring hero with memory and storage under it, pull to refresh, and **Broadcast**, a chat message to every
running server. **Host**: the panel machine's CPU, memory, every disk and the total storage, how much each
server's world takes up, and its uptime. Live stats are pushed by Crafty over its own WebSocket on the
server list, the Host tab and each server's page, falling back to refreshing on a timer (1 to 10 seconds).

**A server's page**: **Overview** with its state, players or CPU in the ring, CPU and memory, the player
list (tap a player for the player sheet: message, kick, ban, make or remove operator, game mode, whitelist,
clear inventory, kill), details, and **start, restart, stop and kill** (restart, stop and kill ask for your
fingerprint or app PIN first, and restart and stop can **warn players in chat** 1, 5 or 10 minutes ahead with
a countdown), with the Minecraft EULA asked before the first start. **Console** streamed live over Crafty's
WebSocket (reconnecting by itself, else refreshing the log), with Follow, All/Warnings/Errors, search,
long-press to copy a line, quick commands, recent commands and player-name completion. **Stats**: CPU,
memory and players history charts. **Files**: the server folder with a text editor, new file or folder,
upload, rename, move, copy, delete, unzip and **download to the phone** (a folder as a zip). **Backups**:
every backup profile with its settings, last result and schedules, back up now with its progress, edit a
profile, **restore** (type RESTORE first, in place or onto a cleared folder) and **download a backup to the
phone**. **Schedules**: create, edit, switch on or off, run now and delete scheduled tasks (commands,
backups, start, stop, restart; interval, cron or after another task).

**Managing a server**: **Server settings** (every `server.properties` option for Java and Bedrock, grouped,
with search; only changed lines are written), **Players & bans** (whitelist or allowlist, operators, banned
players and IPs, with Mojang lookups for online-mode servers), **Server options** (name, memory, auto-start,
crash detection, start and stop command, shutdown timeout, log retention, address and port, update URL),
**Plugins & mods** (turn them on or off, add or remove jars) and **Logs** (older log files, with search and
levels). From the menu: **update the server software**, **clone** and **delete** (type the server's name,
then your fingerprint or app PIN).

**Create a server**: Java (Paper, Purpur, Fabric, vanilla and more, from Crafty's download catalog) or
Bedrock, name, version, memory, port and the EULA, followed while Crafty downloads it, then started.

**The panel**: **users** (add, change, delete, roles and panel permissions), **roles** (servers and what
the role may do on each) and the **audit log**. **Several panels**: stay signed in to more than one Crafty
panel and switch between them from the You page.

**Alerts**: when a server stops (after two checks, so restarts don't alert) or crashes, and **player join
and leave alerts** for the servers you pick, checked every 15 or 30 seconds or 1 or 5 minutes, also with the
window closed (CraftyCtrl keeps running and starts at login while alerts are on; turn **Run in the background** off and alerts only come while it is open), with **Keep checking while
the screen is off** (asks logind not to suspend). **Push from Crafty through ntfy**: CraftyCtrl subscribes
to its own secret topic on your ntfy server and shows the push address; one tap adds a webhook to every
server so starts, stops, kills and crashes make it check at once (**Push only**: no monitor, a check every 15
minutes as the fallback). A push never causes an alert by itself: CraftyCtrl always checks with Crafty
first. With [NtfyCtrl](https://github.com/VoidedKN0X/NtfyCtrl-Linux) installed and switched on and **Push
only** chosen, CraftyCtrl doesn't keep running for this: NtfyCtrl's small service wakes it for each push or
check. **Progress notifications** follow a start, a stop or a backup you asked for until it's done.

**Safe by design**: HTTPS by default; plain HTTP only for your own panel after a warning; **self-signed
certificates only after you confirm the SHA-256 fingerprint** (Crafty's own certificate is shown with who it
was issued to and until when); HTTPS is never redirected to HTTP and nothing is passed on to another server
by a redirect; your login is kept in the keyring (gnome-keyring), with a password sign-in only the token is
kept; the **app lock** with its own PIN (600,000 rounds of PBKDF2; your login is sealed with it while
CraftyCtrl is locked), fingerprint unlock through fprintd, a wait after wrong PINs that survives restarts,
"lock again" after 0 to 60 minutes away or only at restart, and "Forgot PIN?", which asks for
the phone's own password and erases everything CraftyCtrl keeps here, the lock last. What the alert checks saw
(with player names) is encrypted at rest.

**Short vibrations** when you switch tabs, flip a switch or type your PIN; a firmer one when you hold a
console or log line to copy it and after a wrong PIN. They follow the phone's own feedback setting
(feedbackd): on silent nothing vibrates. The app has no switch of its own for them.

**Everything else**: back up and restore settings to a file (the Android app's format; never a login,
address or PIN), System/Light/Dark/Black themes, and English, Dutch, French and German following the
phone's language. Tap a server's name seven times.

**The look** (Ctrl Tonal, as in CraftyCtrl for Android): every screen is built from deep tones of one
colour family (soft light ones in light mode), worked out from the phone's accent colour with **Colour from
wallpaper** (on by default) or from CraftyCtrl's own mint; cards are solid rounded blocks one tone above the
background, the floating tab bar is a see-through pill over a blur of what scrolls under it (solid with **Reduce transparency**) whose selected tab
is a soft accent pill with its name, sub screens have a square back button,
and the players or CPU sit in a glowing ring. System fonts only, with the system monospace font for the
console and files.

## Install on your phone (postmarketOS / Alpine, aarch64)

**With apk (recommended).** Add the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk) to the phone once (three commands, in its README), then:

```sh
sudo apk add craftyctrl
```

It installs in `/usr` with everything it needs, and updates with the rest of the system (`sudo apk upgrade`, or GNOME Software's updates).

**Or by hand, from a release:**

Download `CraftyCtrl-Linux-<version>-aarch64-alpine.tar.gz` from the
[latest release](https://github.com/VoidedKN0X/CraftyCtrl-Linux/releases/latest), then on the phone:

```sh
sudo apk add gtk4.0 libadwaita gnome-keyring
tar xzf CraftyCtrl-Linux-*-aarch64-alpine.tar.gz && cd CraftyCtrl-Linux-*-aarch64-alpine
sh install.sh
```

Open CraftyCtrl, enter your panel address (like `https://crafty.example.com`; without `https://` or
`http://` HTTPS is used) and sign in with an **API key** (in Crafty: your profile → API Keys →
Generate) or your **username and password**, plus your 2FA code if you use one. Crafty Controller 4.x.

## Built by GitHub

**Built by GitHub, not on a personal computer.** Releases are built by [GitHub Actions](.github/workflows/ci.yml)
from the code in this repository, natively on aarch64 in Alpine edge, after the tests pass; the job that
builds has no secrets and the job that publishes runs none of the app's code.

**Check a download.** Compare `sha256sum CraftyCtrl-Linux-<version>-aarch64-alpine.tar.gz` with the SHA-256 in
the release notes, and check where it was built with the [GitHub CLI](https://cli.github.com/):
`gh attestation verify CraftyCtrl-Linux-<version>-aarch64-alpine.tar.gz -R VoidedKN0X/CraftyCtrl-Linux --signer-workflow VoidedKN0X/ctrl-apk/.github/workflows/app-release.yml`
(the release workflow is shared by all Ctrl apps and lives in the Ctrl apk repository).

## Privacy

CraftyCtrl has no server of its own and no analytics. It only talks to:

- **the Crafty panels you add**
- **Mojang** (api.mojang.com), to look up a player's name when you add someone to the whitelist,
  operators or bans of an online-mode server
- **Crafty's download catalog** (jars.arcadiatech.org), for the list of versions on the **Create
  server** screen
- **your ntfy server**, only when you turn on push

Neither Mojang nor the catalog gets your panel's address or login. The links on the You page and the
links you tap open in your browser.

## Security

Found a security problem? Please don't open a public issue: [report it privately](https://github.com/VoidedKN0X/CraftyCtrl-Linux/security/advisories/new). [SECURITY.md](SECURITY.md) says what counts, which versions get fixes and how releases are built and protected.

## Not possible on Phosh

**Hide in screenshots** and **Hide in recent apps** (apps can't hide themselves from
screenshots or the app switcher there; the settings are still kept in settings files), progress bars and
grouping inside notifications (the progress notification says the percentage in its text instead, and Phosh
groups CraftyCtrl's notifications by app), notification text hidden on the lock screen (that's Phosh's own
setting), confirming destructive actions with the phone's screen lock (no such prompt for
apps: CraftyCtrl asks for your fingerprint through fprintd or your app PIN instead, and goes ahead after the
confirmation alone when neither is set up, as Android does on a phone without a screen lock), the Android
battery-optimisation and ntfy battery advice (Linux has no per-app battery limits), and the Android Keystore
(the login and keys live in the keyring instead). On Android the ntfy app receives pushes; here CraftyCtrl
subscribes to the ntfy server itself, so it does connect to the ntfy server you enter. "Colour from
wallpaper" uses the accent colour picked in Phosh's settings, because Phosh offers no Material You palette from
the wallpaper itself.

## Development

Building from source and testing: [DEVELOPMENT.md](DEVELOPMENT.md).

## Support the project

CraftyCtrl is free and open source. If it's useful to you, you can support development on [GitHub Sponsors](https://github.com/sponsors/VoidedKN0X). Bugs and ideas are welcome in the [issue tracker](https://github.com/VoidedKN0X/CraftyCtrl-Linux/issues). Starring the repo helps too.

## The Ctrl series

Native apps for self-hosted services and everyday tools, all with the same design. Most of them exist for Android and for Linux phones (postmarketOS / Phosh). The Android apps install from their Releases page or the [CtrlF-Droid](https://github.com/VoidedKN0X/CtrlF-Droid) F-Droid repo, the Linux apps with apk from the [Ctrl apk repository](https://github.com/VoidedKN0X/ctrl-apk).

| App | What it's for | Android | Linux |
| --- | --- | --- | --- |
| AdCtrl | Control your AdGuard Home DNS server | [AdCtrl](https://github.com/VoidedKN0X/AdCtrl) | [AdCtrl-Linux](https://github.com/VoidedKN0X/AdCtrl-Linux) |
| ArrCtrl | Radarr, Sonarr, Prowlarr, Bazarr, qBittorrent, autobrr and Cleanuparr in one app | [ArrCtrl](https://github.com/VoidedKN0X/ArrCtrl) | [ArrCtrl-Linux](https://github.com/VoidedKN0X/ArrCtrl-Linux) |
| AskCtrl | Chat with Claude, OpenAI and your own AI servers, with your own keys | [AskCtrl](https://github.com/VoidedKN0X/AskCtrl) | [AskCtrl-Linux](https://github.com/VoidedKN0X/AskCtrl-Linux) |
| AuthCtrl | Offline two-factor authenticator with an encrypted vault | [AuthCtrl](https://github.com/VoidedKN0X/AuthCtrl) | [AuthCtrl-Linux](https://github.com/VoidedKN0X/AuthCtrl-Linux) |
| BeamCtrl | TV remote for phones with an IR blaster | [BeamCtrl](https://github.com/VoidedKN0X/BeamCtrl) | – |
| BinCtrl | Waste collection calendar for Belgium, with reminders | [BinCtrl](https://github.com/VoidedKN0X/BinCtrl) | [BinCtrl-Linux](https://github.com/VoidedKN0X/BinCtrl-Linux) |
| CallCtrl | Phone app: dialer, call history and in-call screen | [CallCtrl](https://github.com/VoidedKN0X/CallCtrl) | – |
| CameraCtrl | Private camera with RAW (DNG) on every lens | [CameraCtrl](https://github.com/VoidedKN0X/CameraCtrl) | [CameraCtrl-Linux](https://github.com/VoidedKN0X/CameraCtrl-Linux) |
| ChatCtrl | Matrix chat client for matrix.org and self-hosted Synapse | [ChatCtrl](https://github.com/VoidedKN0X/ChatCtrl) | [ChatCtrl-Linux](https://github.com/VoidedKN0X/ChatCtrl-Linux) |
| ClockCtrl | Alarms, timers, stopwatch and world clock | [ClockCtrl](https://github.com/VoidedKN0X/ClockCtrl) | [ClockCtrl-Linux](https://github.com/VoidedKN0X/ClockCtrl-Linux) |
| ContactCtrl | Contacts: browse, edit, import and export | [ContactCtrl](https://github.com/VoidedKN0X/ContactCtrl) | – |
| CordCtrl | Unofficial, native Discord client | [CordCtrl](https://github.com/VoidedKN0X/CordCtrl) | [CordCtrl-Linux](https://github.com/VoidedKN0X/CordCtrl-Linux) |
| **CraftyCtrl** (this app) | Manage Minecraft servers on Crafty Controller | [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl) | [CraftyCtrl-Linux](https://github.com/VoidedKN0X/CraftyCtrl-Linux) |
| DateCtrl | Calendar for the calendars on your phone and your accounts | [DateCtrl](https://github.com/VoidedKN0X/DateCtrl) | [DateCtrl-Linux](https://github.com/VoidedKN0X/DateCtrl-Linux) |
| DiagCtrl | Offline phone tests and reports | [DiagCtrl](https://github.com/VoidedKN0X/DiagCtrl) | – |
| DocCtrl | Private, offline viewer for PDFs, e-books and comics | [DocCtrl](https://github.com/VoidedKN0X/DocCtrl) | [DocCtrl-Linux](https://github.com/VoidedKN0X/DocCtrl-Linux) |
| FilesCtrl | File manager with NFS, SMB, SFTP, FTP and WebDAV | [FilesCtrl](https://github.com/VoidedKN0X/FilesCtrl) | [FilesCtrl-Linux](https://github.com/VoidedKN0X/FilesCtrl-Linux) |
| FluxCtrl | Native Fluxer chat client with voice and video calls | [FluxCtrl](https://github.com/VoidedKN0X/FluxCtrl) | [FluxCtrl-Linux](https://github.com/VoidedKN0X/FluxCtrl-Linux) |
| FrigateCtrl | Watch and review your Frigate NVR cameras | [FrigateCtrl](https://github.com/VoidedKN0X/FrigateCtrl) | [FrigateCtrl-Linux](https://github.com/VoidedKN0X/FrigateCtrl-Linux) |
| GalleryCtrl | Private, offline gallery with an encrypted vault | [GalleryCtrl](https://github.com/VoidedKN0X/GalleryCtrl) | [GalleryCtrl-Linux](https://github.com/VoidedKN0X/GalleryCtrl-Linux) |
| HomeCtrl | Native app for your Home Assistant | [HomeCtrl](https://github.com/VoidedKN0X/HomeCtrl) | [HomeCtrl-Linux](https://github.com/VoidedKN0X/HomeCtrl-Linux) |
| ImmichCtrl | Photos and backup for your Immich server | [ImmichCtrl](https://github.com/VoidedKN0X/ImmichCtrl) | [ImmichCtrl-Linux](https://github.com/VoidedKN0X/ImmichCtrl-Linux) |
| JellyCtrl | Movies, shows, music and Live TV from Jellyfin | [JellyCtrl](https://github.com/VoidedKN0X/JellyCtrl) | [JellyCtrl-Linux](https://github.com/VoidedKN0X/JellyCtrl-Linux) |
| LijnCtrl | Live De Lijn bus and tram departures | [LijnCtrl](https://github.com/VoidedKN0X/LijnCtrl) | [LijnCtrl-Linux](https://github.com/VoidedKN0X/LijnCtrl-Linux) |
| LinkCtrl | Connect your phone and computer (KDE Connect) | [LinkCtrl](https://github.com/VoidedKN0X/LinkCtrl) | [LinkCtrl-Linux](https://github.com/VoidedKN0X/LinkCtrl-Linux) |
| LumenCtrl | Private, offline photo and video editor | [LumenCtrl](https://github.com/VoidedKN0X/LumenCtrl) | [LumenCtrl-Linux](https://github.com/VoidedKN0X/LumenCtrl-Linux) |
| MailCtrl | Email for Gmail and Proton Mail | [MailCtrl](https://github.com/VoidedKN0X/MailCtrl) | [MailCtrl-Linux](https://github.com/VoidedKN0X/MailCtrl-Linux) |
| MapsCtrl | Private, offline maps and navigation | [MapsCtrl](https://github.com/VoidedKN0X/MapsCtrl) | [MapsCtrl-Linux](https://github.com/VoidedKN0X/MapsCtrl-Linux) |
| MemoCtrl | Notes on your Memos server | [MemoCtrl](https://github.com/VoidedKN0X/MemoCtrl) | [MemoCtrl-Linux](https://github.com/VoidedKN0X/MemoCtrl-Linux) |
| NaviCtrl | Music player for Navidrome servers | [NaviCtrl](https://github.com/VoidedKN0X/NaviCtrl) | [NaviCtrl-Linux](https://github.com/VoidedKN0X/NaviCtrl-Linux) |
| NtfyCtrl | Shared ntfy push service for the Ctrl apps, with topics and history | – | [NtfyCtrl-Linux](https://github.com/VoidedKN0X/NtfyCtrl-Linux) |
| PaperCtrl | Scan and browse documents on Paperless-ngx | [PaperCtrl](https://github.com/VoidedKN0X/PaperCtrl) | [PaperCtrl-Linux](https://github.com/VoidedKN0X/PaperCtrl-Linux) |
| PrintCtrl | Bambu Lab printers through Bambuddy, and Spoolman spools | [PrintCtrl](https://github.com/VoidedKN0X/PrintCtrl) | [PrintCtrl-Linux](https://github.com/VoidedKN0X/PrintCtrl-Linux) |
| ProxCtrl | Manage your Proxmox VE server | [ProxCtrl](https://github.com/VoidedKN0X/ProxCtrl) | [ProxCtrl-Linux](https://github.com/VoidedKN0X/ProxCtrl-Linux) |
| RecorderCtrl | Private, offline voice recorder | [RecorderCtrl](https://github.com/VoidedKN0X/RecorderCtrl) | [RecorderCtrl-Linux](https://github.com/VoidedKN0X/RecorderCtrl-Linux) |
| ReelCtrl | Video and music player for the files on your phone and network streams | [ReelCtrl](https://github.com/VoidedKN0X/ReelCtrl) | [ReelCtrl-Linux](https://github.com/VoidedKN0X/ReelCtrl-Linux) |
| RideCtrl | Offline maintenance, fuel and mod log for your vehicles | [RideCtrl](https://github.com/VoidedKN0X/RideCtrl) | [RideCtrl-Linux](https://github.com/VoidedKN0X/RideCtrl-Linux) |
| SeerrCtrl | Request movies and shows on Seerr / Jellyseerr | [SeerrCtrl](https://github.com/VoidedKN0X/SeerrCtrl) | [SeerrCtrl-Linux](https://github.com/VoidedKN0X/SeerrCtrl-Linux) |
| SendCtrl | Send files and text to nearby devices with LocalSend | [SendCtrl](https://github.com/VoidedKN0X/SendCtrl) | [SendCtrl-Linux](https://github.com/VoidedKN0X/SendCtrl-Linux) |
| ShutterCtrl | Remote control and photo transfer for Canon cameras | [ShutterCtrl](https://github.com/VoidedKN0X/ShutterCtrl) | – |
| SkyCtrl | Weather, air quality, pollen and warnings for your places | [SkyCtrl](https://github.com/VoidedKN0X/SkyCtrl) | [SkyCtrl-Linux](https://github.com/VoidedKN0X/SkyCtrl-Linux) |
| SoundCtrl | JBL headphones and speakers, without the account | [SoundCtrl](https://github.com/VoidedKN0X/SoundCtrl) | – |
| SumCtrl | Offline calculator, unit converter and work tools | [SumCtrl](https://github.com/VoidedKN0X/SumCtrl) | [SumCtrl-Linux](https://github.com/VoidedKN0X/SumCtrl-Linux) |
| SynapseCtrl | Administer your Matrix Synapse server | [SynapseCtrl](https://github.com/VoidedKN0X/SynapseCtrl) | [SynapseCtrl-Linux](https://github.com/VoidedKN0X/SynapseCtrl-Linux) |
| TalkCtrl | Cardo intercom settings, radio and updates | [TalkCtrl](https://github.com/VoidedKN0X/TalkCtrl) | – |
| TapoCtrl | Tapo plugs, bulbs and cameras on your home network | [TapoCtrl](https://github.com/VoidedKN0X/TapoCtrl) | [TapoCtrl-Linux](https://github.com/VoidedKN0X/TapoCtrl-Linux) |
| TextCtrl | Private SMS and MMS messaging | [TextCtrl](https://github.com/VoidedKN0X/TextCtrl) | – |
| TrueCtrl | Monitor and manage your TrueNAS server | [TrueCtrl](https://github.com/VoidedKN0X/TrueCtrl) | [TrueCtrl-Linux](https://github.com/VoidedKN0X/TrueCtrl-Linux) |
| TubeCtrl | YouTube without ads, with SponsorBlock, Return YouTube Dislike and DeArrow | [TubeCtrl](https://github.com/VoidedKN0X/TubeCtrl) | [TubeCtrl-Linux](https://github.com/VoidedKN0X/TubeCtrl-Linux) |
| VaultCtrl | Bitwarden and Vaultwarden password manager | [VaultCtrl](https://github.com/VoidedKN0X/VaultCtrl) | [VaultCtrl-Linux](https://github.com/VoidedKN0X/VaultCtrl-Linux) |
| WakeCtrl | Keep the screen awake, per app or while charging | [WakeCtrl](https://github.com/VoidedKN0X/WakeCtrl) | – |
| WrtCtrl | Manage your OpenWrt router | [WrtCtrl](https://github.com/VoidedKN0X/WrtCtrl) | [WrtCtrl-Linux](https://github.com/VoidedKN0X/WrtCtrl-Linux) |

## License

GPL-3.0-only, like CraftyCtrl.
