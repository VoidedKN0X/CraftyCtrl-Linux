# CraftyCtrl for Linux phones

[![Tests](https://github.com/VoidedKN0X/CraftyCtrl-Linux/actions/workflows/ci.yml/badge.svg?branch=main&event=push)](https://github.com/VoidedKN0X/CraftyCtrl-Linux/actions/workflows/ci.yml)

A native GTK4/libadwaita version of [CraftyCtrl](https://github.com/VoidedKN0X/CraftyCtrl), the app that
manages your Minecraft servers on [Crafty Controller 4](https://craftycontrol.com), for Linux phones
(postmarketOS/Alpine, Phosh). Written in Rust against Crafty's REST API v2 and its WebSocket, with the
Android app's Ctrl Tonal look. No Android runtime, no emulation, no web view.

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
first. **Progress notifications** follow a start, a stop or a backup you asked for until it's done.

**Safe by design**: HTTPS by default; plain HTTP only for your own panel after a warning; **self-signed
certificates only after you confirm the SHA-256 fingerprint** (Crafty's own certificate is shown with who it
was issued to and until when); HTTPS is never redirected to HTTP and nothing is passed on to another server
by a redirect; your login is kept in the keyring (gnome-keyring), with a password sign-in only the token is
kept; the **app lock** with its own PIN (600,000 rounds of PBKDF2; your login is sealed with it while
CraftyCtrl is locked), fingerprint unlock through fprintd, a wait after wrong PINs that survives restarts,
"lock again" after 0 to 60 minutes away or only at restart, and "Forgot PIN?". What the alert checks saw
(with player names) is encrypted at rest.

**Everything else**: back up and restore settings to a file (the Android app's format; never a login,
address or PIN), System/Light/Dark/Black themes, and English, Dutch, French and German following the
phone's language. Tap a server's name seven times.

**The look** (Ctrl Tonal, as CraftyCtrl 2.22 for Android): every screen is built from deep tones of one
colour family (soft light ones in light mode), worked out from the phone's accent colour with **Colour from
wallpaper** (on by default) or from CraftyCtrl's own mint; cards are solid rounded blocks one tone above the
background, the floating tab bar is a see-through pill over a blur of what scrolls under it (solid with **Reduce transparency**) whose selected tab
is a soft accent pill with its name, switches tick through feedbackd, sub screens have a square back button,
and the players or CPU sit in a glowing ring. System fonts only, with the system monospace font for the
console and files.

## Built by GitHub

**Built by GitHub, not on a personal computer.** Releases are built by [GitHub Actions](.github/workflows/ci.yml)
from the code in this repository, natively on aarch64 in Alpine edge, after the tests pass; the job that
builds has no secrets and the job that publishes runs none of the app's code.

**Check a download.** Compare `sha256sum CraftyCtrl-Linux-<version>-aarch64-alpine.tar.gz` with the SHA-256 in
the release notes, and check where it was built with the [GitHub CLI](https://cli.github.com/):
`gh attestation verify CraftyCtrl-Linux-<version>-aarch64-alpine.tar.gz -R VoidedKN0X/CraftyCtrl-Linux --signer-workflow VoidedKN0X/ctrl-apk/.github/workflows/app-release.yml`
(the release workflow is shared by all Ctrl apps and lives in the Ctrl apk repository).

## License

GPL-3.0-only, like CraftyCtrl.

## Not possible on Phosh

**Hide in screenshots** and **Hide in recent apps** (apps can't hide themselves from
screenshots or the app switcher there; the settings are still kept in settings files), progress bars and
grouping inside notifications (the progress notification says the percentage in its text instead, and Phosh
groups CraftyCtrl's notifications by app), notification text hidden on the lock screen (that's Phosh's own
setting), confirming "Forgot PIN?" and destructive actions with the phone's screen lock (no such prompt for
apps: CraftyCtrl asks for your fingerprint through fprintd or your app PIN instead, and goes ahead after the
confirmation alone when neither is set up, as Android does on a phone without a screen lock), the Android
battery-optimisation and ntfy battery advice (Linux has no per-app battery limits), and the Android Keystore
(the login and keys live in the keyring instead). On Android the ntfy app receives pushes; here CraftyCtrl
subscribes to the ntfy server itself, so it does connect to the ntfy server you enter. "Colour from
wallpaper" uses the accent colour picked in Phosh's settings, because Phosh offers no Material You palette from
the wallpaper itself.

## Development

Building from source and testing: [DEVELOPMENT.md](DEVELOPMENT.md).
