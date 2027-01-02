# Changelog

What changed in each release of CraftyCtrl for Linux, newest first. Every release on the [Releases page](https://github.com/VoidedKN0X/CraftyCtrl-Linux/releases) has the same notes, with the download and its SHA-256.

This file follows the release list in the app's AppStream metadata (`data/com.vknxworks.CraftyCtrl.metainfo.xml`), which is what GNOME Software shows.

## v1.0.41 (2027-01-02)

**Improved:** With the phone on its side and the keyboard open, a long title takes one line instead of two, and the field you type in stays in sight in a few more cases.

**Under the hood:** the libraries for the connection to the keyring are up to date. When a server sends CraftyCtrl on to another address, that address is no longer told where it came from.

## v1.0.40 (2027-01-01)

**Fixed:** **Schedules for a backup, restart, start or stop that you made or changed in CraftyCtrl never ran.** Crafty showed them, but the app had left out the command Crafty needs. New ones now run.

**Please look at your schedules, above all at the backups.** One that lacks its command now says "Doesn't run" and has a Repair button. Nothing is changed until you confirm it.

- Changing a schedule could delete it without a word (in Crafty 4.10.3 and newer). The app now sends all of its values, reads the schedule back afterwards and only then says "Schedule saved". If Crafty deleted or changed it, the editor says so and keeps what you entered.
- "Every 3 days at 04:00" opens as what it is, no longer as "Daily at". What you don't touch in the editor stays as it was.
- Turning a task that runs after another task off and on no longer loses that other task. Crafty 4.10.3 to 4.10.5 themselves delete such a task when it is turned on; the app then makes it anew. It gets a new number: if a third task runs after that one, link it again in Crafty's web panel.
- "Run now" also works for a schedule that lacks its command.
- A schedule whose backup profile isn't there any more says so, and you can choose another profile.
- A schedule that someone else deleted in the meantime: the app says that it isn't in Crafty any more and loads the list again.
- On Crafty 4.11, a server without schedules no longer shows an error instead of an empty list.
- If the connection drops while the schedules load, the app says so instead of leaving some out.
- Repeats and cron lines that Crafty can't plan are refused with the reason.

Tested with Crafty's own program (4.4.0, 4.10.2, 4.10.3 and 4.11.2) and a made-up server on a PC: every kind of schedule made, saved untouched, each of its values changed, turned off and on, each time compared with what Crafty had afterwards. A backup schedule as the earlier app made it didn't start a backup; once repaired it did, and so did a new one. The pages on a PC in the phone's system, against a stand-in panel and against Crafty 4.11.2 and 4.10.3.

## v1.0.39 (2027-01-01)

**Fixed:** **Long German words break where a syllable ends**, and no longer one or two letters before their end ("Serverwarnunge-n").

- The processor's speed has a decimal comma in Dutch, French and German.
- A file read at the very moment it is saved for the first time no longer counts as damaged.


Tested on a PC in the phone's system with a stand-in panel (PIN after a damaged and a missing lock file, locked starts from cold, all pages in German with larger text, the processor's speed). On a Fairphone 6: the update from 1.0.38 with a PIN, a wrong and the right one, locked again when covered. Not tried: a real Crafty panel.

## v1.0.38 (2026-12-31)

**Fixed:** **A number is saved as you type it, or not at all.** In a server's options and in the limits of a user the app dropped signs it didn't expect, so 1.5 became 15 without a word. A number that isn't whole, or that you leave empty where one is needed, is now marked in red and can't be saved.

- The same goes for the delay of a task, the number of backups to keep and the port of a new server.
- The app could, rarely, close by itself while a window to choose or save a file closed (a fault in GTK). It no longer does.

Tested on a PC with the phone's system against a stand-in panel: the number fields with a whole number and with 1.5, 2,5 or nothing in them, with what reached the panel read back; tasks, backups, users and roles edited, a backup restored, the file menus. On a Fairphone 6: the update from 1.0.37 with a PIN, a wrong and the right PIN, and locking again.

## v1.0.37 (2026-12-30)

"Forgot PIN?" now erases only once your phone's keyring is open. The keyring can ask for its password first, and that question can stay up for two minutes; before, your panels and settings were already deleted while it waited (found by reading). Close the question, leave it unanswered or answer the phone's own question with no, and nothing is touched: the page says the lock is still on. With large text on a narrow screen, the button "Support CraftyCtrl" takes two lines and no longer makes the page wider than the screen. Checked on a Fairphone 6 with made-up data and a test build of the same code: updated from 1.0.36 with a PIN, a wrong PIN refused, the right one opens, five locked starts in a row, and "Forgot PIN?" to its end. On a PC with the phone's system: every file compared before and after for each of those answers, and the pages in German and French on a window 360 px wide.

## v1.0.36 (2026-12-30)

With large text, the grey hint in an empty field stays whole: its letters get smaller or its text is shorter; before, its end was cut off. With large text, the menus of a server and of a file no longer go over the edge of the screen, so their longest line can be read to its end; a setting's long value stands whole below its name; and so do the name of the open tab on a server's page and the label above a figure. The last line of a scheduled task takes up to three lines, so you can read what it does. Checked on a Fairphone 6 with made-up data and a test build of the same code: updated from 1.0.35 with a PIN, PIN changed, after a restart the old one is refused and the new one opens, and the menus of a server and a file, the host page and the schedules opened. On a PC with the phone's system: every page in German and French at twice the text size, and 100 starts with and without a PIN. Not tried: turning the phone itself, a real finger.

## v1.0.35 (2026-12-30)

When the phone asks for the keyring's password while the app is locked, you can type your PIN meanwhile: the page says that it waits and opens by itself once you've answered. With large text, the names of servers, users and roles stay whole, and a server's players and memory go on in a second line; before, a few letters were left of a name. Checked on a Fairphone 6 with made-up data and a test build of the same code: updated from 1.0.34 with a PIN, a wrong PIN refused, PIN changed, after a restart the old one is refused and the new one opens. On a PC with the phone's system: a wrong and the right PIN, the PIN typed while the keyring's question is up, the lists in German at twice the text size, and 100 starts with and without a PIN. Not tried: turning the phone itself, a real finger.

## v1.0.34 (2026-12-30)

With the phone on its side, the page for your PIN goes back to its top after a wrong PIN, so you see "Wrong PIN" or how long to wait. Before, that text stayed out of sight when you had scrolled down to the lower digits. When your login for a panel is missing from the phone's keyring, CraftyCtrl says so and offers "Sign in again". Before, it said "CraftyCtrl is locked." although it was open, and "Retry" didn't help; this was found in a test on a Fairphone with a made-up server. Checked on a Fairphone 6 with made-up data and a test build of the same code: updated from 1.0.33 with a PIN, a wrong PIN refused, PIN changed, after a restart the old one is refused and the new one opens. On a PC with the phone's system: the lock page on its side at two text sizes with wrong PINs, the wait and the right PIN, a login missing from the keyring (signing in again brings the servers back, a second panel stays), a keyring that answers only after 20 seconds, and 100 starts with and without a PIN. Not tried: turning the phone itself, a real finger.

## v1.0.33 (2026-12-30)

Large text: a long name of a field, as in the server settings, now stands in full above the field, page titles take a second line, an error message puts its button below the text, and a text file has its "Wrap" button above the text. An empty text box can be seen again as a box. On its side, the page for your PIN starts at the top, so you see "Wrong PIN".

## v1.0.32 (2026-12-30)

"Forgot PIN?" says what it waits for, and erases nothing when CraftyCtrl was opened or locked again in the meantime. With a real keyboard, Enter on the lock page gives your PIN instead of typing a digit once more. At twice the text size a setting's value stands under its name instead of being cut. The settings name everything the app connects to, and the icon is drawn cleaner. Tested on a phone and on a PC with the phone's system, with a made-up server and stand-ins for the fingerprint reader and for the phone's password question, not with a real finger.

## v1.0.31 (2026-12-29)

The audit log scrolls by finger from everywhere. Before, a finger on an entry's text marked the text and the list stayed where it was. With a mouse the text can still be marked. The same goes for the other texts that can be marked.

Checked on a PC with the phone's system, a made-up server and a stand-in for the touch screen: scrolling the audit log from the text, marking with the mouse, all pages in low windows at normal and twice the text size, and 100 starts in a row. Checked on a Fairphone 6, also with a made-up server: the update from 1.0.30 with an app PIN, a wrong PIN, the audit log and the console. Not tried: a real finger.

## v1.0.30 (2026-12-29)

**Fixed:** Scrolling up in the console with a finger now pauses "Follow", so you can read on while new lines come in. Before, the next line pulled the console back to its end, and it could jump to the top each time the log was fetched again. The lines you are reading stay where they are; tap "Follow" to go back to the end.

**Fixed:** With the keyboard open or the phone on its side, the field you are typing in stays in sight, also above the Save bar of a server's settings. Long menus and questions scroll to their last line in low windows, so their buttons can always be reached.

Checked on a PC with the phone's system and a made-up Crafty server: the console with a made-up finger and with a mouse, its filters and its search while new lines come in, typing in windows down to 124 points high at normal and twice the text size, all pages upright, on their side and in low windows, the app lock, and 100 starts in a row. Checked on a Fairphone 6, also with a made-up server: the update from 1.0.29 with an app PIN, changing the PIN, and the console with new lines coming in. Known: with twice the text size, the phone on its side and suggested words above the keyboard, the console's command field is below the edge. Not tried: a real Crafty server, a real finger on the fingerprint reader, and turning the phone itself.

## v1.0.29 (2026-12-28)

**Fixed: with the phone on its side the console keeps its command field in sight, and "Save" can always be reached.** With a long start command and very large text, turning the phone could leave "Save" of the server options below the end of the page. An empty server list shows its whole text when the phone is on its side. In large text the answers of a question and long lines are whole. The app lock's PIN is kept more carefully: when the phone's storage is full or its keyring doesn't take a new PIN, CraftyCtrl says so and your old PIN keeps working, and your PIN and sign-in stay when the phone's keyring service, gnome-keyring, is replaced by its successor oo7. A rare case in which the app wouldn't have opened is gone; it was found in another Ctrl app and never seen in CraftyCtrl. Tested on a PC with the phone's system and a made-up server: all of this, a full storage, "Forgot PIN?" and 100 starts in a row. On a Fairphone 6: the update from 1.0.28 with a PIN. Not tried: a real Crafty server, a real finger, and turning the phone itself.

## v1.0.28 (2026-12-28)

**Fixed: when Crafty refuses something, you see why on the open sheet.** Before, the message was hidden behind it and nothing seemed to happen: saving or deleting a user or role, a schedule or the backup settings; seen on a PC with the published 1.0.25 and a made-up panel, and the same in 1.0.27 by reading the code. When Crafty's answer lacks a user's rights, limits or roles, or the servers of a role, CraftyCtrl says so and leaves them as they are when you save the rest; before, a missing limit counted as "no limit" and saving would have written that. This was found by reading the code. The message "Saved. Restart the server to apply." now has its "Restart" button; in 1.0.27 that was missing, found by reading the code. Tried on a PC with the phone's system and a made-up panel, and the update on a Fairphone 6; not with a real Crafty.

## v1.0.27 (2026-12-27)

Leaving Settings while CraftyCtrl asked for your finger could still turn fingerprint unlock on. The question now ends when you leave the page. (Seen on a Fairphone 6 with a stand-in fingerprint reader; not tried with a real finger.)

- A screen reader says what the account button is, not only its letter.
- With large text the keys of the PIN page fit the screen in German.
- With very large text the memory and storage values on the start page are shown whole ("540.0 GB" instead of "540.0 …").

## v1.0.26 (2026-12-27)

When Crafty refuses the sign-in, CraftyCtrl keeps your login, says so in the app and in a single notification instead of a new one at every check, and offers "Retry" and "Sign in again". An answer from something in between, for example a proxy's own sign-in page, no longer signs you out. "Sign in again" replaces the old login only when the new one works. A tap that takes longer than a moment, for example on Stop, no longer gets lost when the page refreshes under your finger. App lock: when CraftyCtrl locks while you are changing the PIN, it asks for the current PIN again before a new one can be set. If you unlock with your fingerprint, enter your PIN once after this update; when a fingerprint is added to or removed from the phone later, CraftyCtrl asks for the PIN and you turn the fingerprint on again. Large text: the sign-in page, Stats, Backups, restoring a backup, the settings of schedules, backups and users, and the bar for unsaved changes now fit on the screen. In Dutch, German and French the dialog for restoring a backup was too wide at normal text size too. Dates and months follow the app's language. Checked with made-up servers on a Fairphone 6 (update from 1.0.25 with a PIN, a refused sign-in, long taps, large text, the lock, a restart) and on a PC with the phone's system (all pages at double text size in Dutch, German and French, a page from a proxy, two logins). Not tried: a real Crafty server and a real finger.

## v1.0.25 (2026-12-26)

**Fixed:** Uploading a file counts as done only when Crafty has confirmed it. If it doesn't, CraftyCtrl says that it isn't known whether the file arrived and loads the folder again. Large files that Crafty needs more than a minute to put together no longer fail. When a change or a console command went out and no answer came, CraftyCtrl no longer calls it a network error: it says that it isn't known whether it was carried out, so check first before you do it again. When something can't be saved, for example because the phone's storage is full, CraftyCtrl says so. Saving settings to a file no longer damages an older file when the storage is full. The app lock: turning on "Unlock with fingerprint" asks for your PIN first; when CraftyCtrl locks while you are turning the lock off, it stays on, and your logins are encrypted with the PIN again after the next unlock; leaving the PIN page while the PIN is being checked no longer changes anything afterwards; an action from another program can't open the page for a new PIN while a lock is on. Settings stay where you scrolled to after a PIN page. Checked with made-up servers on a Fairphone 6 (update from 1.0.24 with a PIN, uploads, the messages, the lock, a restart) and on a PC with the phone's system (slow and missing answers, a full disk, damaged files, two panels, Dutch, German and French). Not tried: a real Crafty server and a real finger.

## v1.0.24 (2026-12-25)

**Fixed:** a damaged settings or panel file no longer counts as an empty one: CraftyCtrl says what it couldn't read and keeps that file. The app lock stays on when its file is damaged. A stop, delete or other change that your server sends on to another address is no longer shown as done: CraftyCtrl says that it wasn't carried out. Signing out, switching or removing a panel says so when it couldn't be saved. While the keyring doesn't answer, what the server alerts saw is no longer written unencrypted. Long-pressing anywhere on a console or log line copies it, not only on its letters. **New:** short vibrations in the same places as on Android; they follow the phone's feedback setting. Checked on a Fairphone 6 with a test server; nobody has felt the vibrations yet.

## v1.0.23 (2026-12-24)

**Fixed:** the app lock now covers everything of CraftyCtrl, open dialogs included. After unlocking, what was open and typed is still there.
Fixed: the PIN question before a restart or a deletion could come back with buttons that did nothing after a wrong PIN.
Fixed: opening a menu no longer counts as leaving the app, so it doesn't lock CraftyCtrl.
Fixed: CraftyCtrl tries all addresses a panel's name has side by side, so one that doesn't answer no longer holds up the others.

## v1.0.22 (2026-12-24)

the line under a server's name (version, players, memory) is no longer bold.
Fixed: with large text the picture at the top of the Profile page keeps its shape.

## v1.0.21 (2026-12-24)

When the phone's keyring doesn't answer, CraftyCtrl no longer shows an empty window or an error: it says your sign-in can't be read right now, that you're not signed out, and goes on by itself as soon as the keyring answers. A PIN that couldn't be checked isn't called wrong and doesn't count as a wrong try. App lock can be switched on and off in Settings again: the PIN page used to close at once. A wait after wrong PINs goes on while the app is closed and doesn't begin again once it is over. Panels such as Manage a player now open at their full height.

## v1.0.20 (2026-12-23)

"Forgot PIN?" now erases everything CraftyCtrl keeps on this phone (sign-in, confirmed certificates, alerts, settings) and says exactly what goes, as on Android; cut off halfway, it finishes at the next start.

## v1.0.19 (2026-12-23)

Host comes back by itself after the server had trouble, such as a restart, instead of staying Offline until you open the app again.

## v1.0.18 (2026-12-23)

Uses about a third less processor time while Servers or Host is open: the pages change in place instead of being built again every 2 seconds.

## v1.0.17 (2026-12-23)

When you confirm an action with your fingerprint, CraftyCtrl now says to touch the sensor.

## v1.0.16 (2026-12-23)

Forgot PIN? now asks for the phone's own password, removes your panels and logins before the app lock goes off, and finishes a reset that was interrupted. Taps in the server list are no longer lost while it refreshes, long titles fit, and sizes use a comma in Dutch, French and German.

## v1.0.15 (2026-12-22)

**Fixed:** with unsaved server settings there were two back buttons, and the first one threw your changes away without asking. There is one now, and it asks. Emoji in the message of the day show as emoji.

## v1.0.14 (2026-12-22)

The icon of the Stats tab shows a chart line again instead of a zigzag.

## v1.0.13 (2026-12-22)

Messages about a failed connection or a file that cannot be read or written no longer show the system's own text such as "Connection refused (os error 111)": they say what happened in plain words, in English, Dutch, French and German.

## v1.0.12 (2026-12-22)

Battery: CraftyCtrl no longer does anything while it is behind another app. The live connection is closed and the refresh timers rest until you come back (a covered server page used about 1 % of a processor core and woke the phone ten times a second; the dashboard about 5 %). A timer that ran eight times a second for as long as a server page was open is gone. Buttons wrap their words at large text sizes, long messages wrap, and tapping the open tab goes back to the top.

## v1.0.10 (2026-12-18)

The app lock is harder to get around: the PIN is also tied to a secret in the phone's keyring, the lock stays on when its settings file is removed, the app locks when the phone's screen locks. PINs of 10 to 12 digits fit on the lock screen. Messages appear above the tab bar. New server is now a + at the top: the floating button covered the list.

## v1.0.9 (2026-12-16)

Privacy and polish: data the app keeps (history, recents, saved forecasts and similar) is now encrypted at rest with a key in your keyring; GalleryCtrl no longer leaves thumbnails of vaulted or deleted photos behind; lower idle CPU in SkyCtrl; layout fixes found in the final review.

## v1.0.8 (2026-12-16)

Final review on a real phone: layout and text fixes (labels no longer cut off, in all four languages), lower idle CPU use where found, and screenshots for GNOME Software. Details in the commits.

## v1.0.7 (2026-12-15)

The floating tab bar sits lower: 12 px above the bottom edge instead of higher up, with lists, mini player, buttons and toasts moved along.

## v1.0.6 (2026-12-15)

Fixes from a security review and testing on a real phone: the app lock checks one PIN at a time (also for Enter on a keyboard), plus app-specific fixes listed in the commits.

## v1.0.5 (2026-12-15)

Full review: memory leaks fixed, lower idle battery use, smoother scrolling with the Android blur, text grows with the system text size, no keyboard popping up on page open, a "Run in the background" switch where the app can run in the background, translations and dates in your language, and many smaller look and stability fixes.

## v1.0.4 (2026-12-14)

Can hand its notifications to NtfyCtrl, the shared ntfy service: one small background process for all Ctrl apps instead of each app staying resident. Notifications look exactly the same. Without NtfyCtrl the app works on its own as before.

## v1.0.3 (2026-12-14)

Screens line up with the Android app: content and top bars 20 px from both edges, no doubled top bar padding.

## v1.0.2 (2026-12-14)

The Ctrl Tonal look of the Android app: colours from one tone (colour from the system accent by default), floating tab bar, new hero, cards, switches and top bars, new app icon, system fonts. Hero rings on Servers, Host and the server page; the server tab bar fits narrow screens.

## v1.0.1 (2026-12-14)

Missing icons bundled (favourite, app icon on Add a panel); server, Host and Servers pages fit the screen in French and German; memory and storage values no longer cut off; Restart/Stop/Kill labels fit in every language.

## v1.0.0 (2026-12-13)

First release.
