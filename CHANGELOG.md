# Changelog

All notable changes to plMail Desktop are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/).

## [0.5.0] - 2027-01-01

### Added

- **Activity page** (*Tools → Activity*, or from the settings): the mail that was announced, the
  failed checks and the updates of the last month, day by day. Click a message to open it. It is kept
  on this computer only and can be cleared.
- **More in the tray menu**: new message, check for new mail now, and pause the notifications for an
  hour.
- **The "server unreachable" page reconnects by itself** and opens the mail as soon as the server
  answers.

### Changed

- **Notifications follow the tabs and labels chosen in pl_mail** (*Settings → Notifications*). With
  pl_mail's default, only the Primary tab notifies: switch the others on there if you want them. With
  an older pl_mail, the whole inbox notifies as before.
- **A `mailto:` link fills in the whole message**: every recipient, Cc, Bcc, the subject and the text.
- **Less memory**: the settings window no longer keeps six processes running while it is closed, and
  the mail window gives memory back while it is in the tray.
- **Errors say what is wrong**: an expired or refused certificate and an unknown address have their
  own message, instead of "connection refused" or "server unreachable".
- Several accounts are checked in one request instead of one each.

### Fixed

- **An account added to pl_mail was not watched** until the application was restarted or an error
  occurred.
- **An account the server fails on no longer keeps the others from being checked.**
- When the Inbox could not be read at the first check, mail from every folder was notified.
- A `+` in a `mailto:` link became a space, so an address such as `me+news@example.com` was lost.
- When Windows' credential store was not ready at logon, the application behaved as if it had never
  been set up until it was restarted.
- A power cut while the settings were being saved could lose them.
- Uninstalling left the application in Windows' list of mail apps. *Delete the application data* now
  removes the app password too.

### Security

- The saved app password is no longer sent to another server when the address is changed: that
  server's own password has to be entered.
- A sign-in with Google or Microsoft can leave the pl_mail server for fifteen minutes at most, needs a
  complete request, and the title bar names the site being shown.

## [0.4.0] - 2026-11-14

### Added

- **The mail window remembers its size, position, maximised state and zoom** from one launch to
  the next.
- **A log file** (*Help → Open log folder*): failed checks, notifications, updates and window
  errors are written there, which a release build could not report anywhere before.
- **The unread count is shown on the tray icon**, so it stays in sight when the mail window is
  closed to the tray (the taskbar badge goes away with the window's button).
- **Instant notifications while the mail window is open**: the application listens to pl_mail's
  push (JMAP EventSource) and checks as soon as mail arrives or is read elsewhere, instead of
  waiting for the next check. In the tray it keeps checking at the set interval, as pl_mail asks
  clients not to hold the stream in the background. It can be switched off in the advanced
  settings.

### Changed

- **Notifications are grouped across accounts**: past three new messages in one check, a single
  notification stands for all of them, whichever accounts received them.
- **A revoked app password is reported once**, by a notification that opens the client settings,
  and the server is then asked less and less often (up to every 30 minutes) instead of every minute.
- Each check needs fewer requests: the unread count comes with the list of changes, and new
  messages are fetched in batches of 50.
- **The installer speaks English, German and French**, following the Windows language.
- The settings window shows the connection status as it changes instead of asking every 3 seconds,
  and the settings and the app password are kept in memory instead of being read at every action.

### Fixed

- **Mail that arrived while the server was unreachable was never notified**: after an error the
  application forgot where each account stood and started over from "now". It now keeps it.
- The unread badge could drop to 0 when the count could not be read; it keeps the last known count.
- A server answer without a new state could make a check loop forever.
- Opening the mail window twice in quick succession (a double click on the tray icon) could show
  "server unreachable" although the server was fine.
- The zoom got out of step after the settings were saved (*Zoom in* jumped from 100 % to 140 %).
- *File → New message* sent pages without a compose link to `/inbox`, which pl_mail does not
  have; it now opens the composer directly.
- Clicking a notification while the settings dialog was open did not open the message.
- An update check made while offline postponed the next one by a whole day; it now tries again at
  the next round.
- The unread badge did not show its number on a machine where Windows is not on `C:`.

### Security

- **The mail window only shows the pl_mail server.** A link or a redirect to another site now
  opens in the default browser instead of loading inside the application. A sign-in that pl_mail
  starts itself (connecting a Gmail or Microsoft account) still runs in the window until it comes
  back to the server.
- **"Accept a self-signed certificate" now applies to the configured server only.** It used to
  switch certificate checks off for every site the mail window talked to, including what a mail
  loads.
- The settings window has a strict Content-Security-Policy, and the Tauri API is no longer exposed
  as a global.

## [0.3.0] - 2026-10-27

### Added

- **Notifications with buttons**, laid out like Thunderbird's: the account that received the mail
  ("you@example.com received 1 new message"), the subject, the sender, and **Reply**, **Mark
  read** and **Delete** buttons. Reply opens the reply form in pl_mail; Delete moves the message to
  the Trash, as in pl_mail. A click on the text still opens the message. A grouped notification
  (more than three at once) has no buttons.

### Fixed

- **The application did not start with Windows after a new version was installed by hand.** The
  "uninstall first" choice of the installer deletes Windows' autostart entry. It is now put back at
  launch whenever "Start with Windows" is on.

## [0.2.1] - 2026-10-25

### Fixed

- **Checking for updates failed** with "Could not fetch a valid release JSON from the remote", even
  though a release was published: GitHub answers 404 to the JSON-only request the updater sent for
  `latest.json`. The check now accepts any content type, and the download keeps its own.
  Version 0.2.0 cannot update itself because of this: install 0.2.1 by hand once.
- **The unread badge disappeared from the taskbar button** after the window was closed to the tray
  and opened again, and stayed away until the number changed. It is now painted again at every
  check and whenever the window is shown.

## [0.2.0] - 2026-10-25

### Added

- **Updates.** The application looks for a newer release on GitHub at launch (at most once a day,
  switchable in the settings) and from *Help → Check for updates…*. A dialog shows the release
  notes and offers to install, remind later or skip that version. Pre-releases are never offered.
  An installed copy downloads the installer, checks its signature against the key built into the
  application, and updates in place, keeping its shortcuts, taskbar pin and settings, then
  restarts. A portable copy only points to the release page. Versions before this one cannot
  update themselves: install this one by hand once.
- A portable `plMail-Desktop_X.Y.Z_x64-portable.exe` is attached to each release.

### Changed

- **At Windows logon the mail window now opens**, like in any mail client; before, only the tray icon
  appeared and the taskbar button stayed idle. The old behaviour is a new option, "Start in the tray
  only". If the network is not up yet, the application keeps trying for a minute before reporting
  that the server is unreachable.
- The unread count is no longer drawn on the tray icon, where it was too small to read. It stays on
  the taskbar icon and in the tray icon's tooltip.
- "Sync now" is no longer in the tray menu; it is still in the File menu of the mail window.

### Fixed

- The settings, about and error dialogs open centred over the mail window, and closing one gives the
  focus back to the mail window instead of leaving it behind other applications.

## [0.1.1] - 2026-10-24

### Fixed

- **Links in mails did nothing.** Clicking "Accept", "View profile" or any other link in a message
  had no effect: WebView2 does not report clicks on `target="_blank"` links, which pl_mail puts on
  every link of a mail. They now behave as expected:
  - a link to another site opens in your default browser;
  - a link to your own pl_mail server stays in the mail window;
  - a `mailto:` link opens a new message in pl_mail;
  - any other kind of link (`file:`, `tel:`, `javascript:`…) is ignored, since the content of a mail
    is untrusted.

### Added

- AGPL-3.0-or-later licence (`LICENSE`), the same as pl_mail.
- Tests for the link handling.

### Changed

- Updated `winreg` to 0.56.

## [0.1.0] - 2026-10-24

First release.

### Added

- Mail window showing your pl_mail server's web UI, with its own session.
- Windows notifications for new unread mail in the inbox, across all accounts; a click opens the
  message.
- Unread count badge on the taskbar and tray icons.
- Tray icon with a menu (open, sync now, settings, quit); closing a window keeps the application
  running.
- Thunderbird-style menu bar shown with `Alt`: File, View, Go, Tools and Help.
- "Server unreachable" page with the cause and a retry button.
- English, Deutsch, Français and Pirate English, following the Windows language by default.
- Optional handling of `mailto:` links, through Windows' default mail app setting.
- Start with Windows, and a setting for self-signed certificates.
- Windows installer for the current user, no administrator rights needed.

[0.5.0]: https://github.com/Gamso/pl_mail_desktop/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/Gamso/pl_mail_desktop/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/Gamso/pl_mail_desktop/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/Gamso/pl_mail_desktop/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/Gamso/pl_mail_desktop/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/Gamso/pl_mail_desktop/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/Gamso/pl_mail_desktop/releases/tag/v0.1.0
