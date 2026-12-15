# CraftyCtrl for Linux phones: development

Building, testing and the test hooks. What the app does and how to install it: [README.md](README.md).

Test hooks (every `*_TEST*` variable, screen hooks, test-only options, frame measurements,
`CTRL_BLUR*`) exist only in builds with the `testhooks` cargo feature, which is off by default and
never used by `scripts/build-phone.sh --release` or `scripts/make-release.sh`:
`scripts/build-phone.sh --profile phonetest --features testhooks`, `cargo test --features testhooks`.

## Build

```sh
scripts/make-sysroot.sh                          # once: the phone's libraries (Alpine aarch64)
scripts/build-phone.sh --release                 # cross-build for the phone
PHONE=user@172.16.42.1 scripts/install-phone.sh  # build and install into the phone's ~/.local
scripts/make-release.sh                          # the release tarball
cargo run                                        # run on this computer for testing
```

For checking on a device: `CRAFTYCTRL_TEST=1` runs a test instance with its own app id and keyring items
(use it with temporary `XDG_CONFIG_HOME`/`XDG_DATA_HOME`), `CRAFTYCTRL_LOGIN="<address> <api key>"` signs in,
`CRAFTYCTRL_AUTO=ok|trust|…` answers the next dialog, `CRAFTYCTRL_TAB=servers|host`,
`CRAFTYCTRL_PAGE=you|settings|server:<id>|…`, `CRAFTYCTRL_SERVER_TAB=overview|console|stats|files|backups|schedules`,
`CRAFTYCTRL_EGG=1` plays the creeper on the server page, and `CRAFTYCTRL_WIDTHS=1` prints widgets wider than
a 360 px phone. In builds with the `testhooks` feature, `CRAFTYCTRL_TEST_FRAMES=<seconds>` scrolls the open tab's list for 4 s after that many seconds and prints the frame times; `CTRL_BLUR=0` turns the blur off and `CTRL_BLUR_RADIUS=<dp>` changes its radius (20 dp, as on Android).

Translations come from the Android app's strings: `python3 -I scripts/i18n.py table . <CraftyCtrl>/app/src/main/res`
(with `data/i18n/manual-*.json` for the Linux-only wording).


### Long runs and large text

In builds with the `testhooks` feature: `CRAFTYCTRL_TEST_SOAK=<seconds>` goes back to the first screen and on to
the next tab or screen every that many seconds, round and round (`CRAFTYCTRL_TEST_SOAK_ONLY=a,b`: only those
steps), to watch memory, threads and file descriptors over a long run (`src/ui/soak.rs`, shared by the Ctrl
apps). `CRAFTYCTRL_TEST_FONT=1.25` (or `CTRL_FONT_SCALE=1.25`) makes every text as large as the phone's text size
setting at 125 %; with either, `TEST overflow` lines name anything that sticks out of the window.
Closed screens are freed by `src/ui/release.rs` (shared and identical in every Ctrl app);
`CTRL_TEST_RELEASE=1` prints whether each one really went.

## Releases

Releases are built by GitHub Actions, not on the PC (`.github/workflows/ci.yml`): bump `version` in
`Cargo.toml`, write the release note as the commit message's body, push to main. The tests run first;
then `scripts/make-release.sh` builds the tarball natively on aarch64 in Alpine edge, and the release is
published with the tarball, its SHA-256 and a build attestation.
