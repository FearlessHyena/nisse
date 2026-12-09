<p align="center">
  <img src="crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  <b>English</b> · <a href="docs/readme/README.da.md">Dansk</a> · <a href="docs/readme/README.de.md">Deutsch</a> · <a href="docs/readme/README.es.md">Español</a> · <a href="docs/readme/README.fr.md">Français</a> · <a href="docs/readme/README.nb.md">Norsk</a> · <a href="docs/readme/README.fi.md">Suomi</a> · <a href="docs/readme/README.sv.md">Svenska</a> · <a href="docs/readme/README.ja.md">日本語</a> · <a href="docs/readme/README.ko.md">한국어</a> · <a href="docs/readme/README.zh-CN.md">简体中文</a> · <a href="docs/readme/README.zh-TW.md">繁體中文</a>
</p>

<p align="center">
  Move your Steam games and their saves from Windows to Linux, without downloading the games again.
</p>

<p align="center">
  <img src="docs/screenshots/library.webp" alt="The library: every Steam game with its cover, whether it was started on Linux and when it was last played" width="860">
</p>

In Nordic folklore, a nisse is a small house spirit in a red cap who looks after the farm. This one looks
after your games.

## Features

- **Migrate games** from a Windows drive into your Steam library on Linux. Every file is checked after
  copying, and a stopped copy continues where it left off. Games that also have a Linux version keep the
  Windows version you played, with Proton picked for them, unless you switch them to Linux.
- **Restore saves** from a [Ludusavi](https://github.com/mtkennerly/ludusavi) backup or straight from a
  Windows drive. The preview shows what each game gets, and warns when the save on this PC is newer than
  the backup.
- **Fix games that won't start**: give a game a fresh Windows folder, or turn on Windows-style file names
  (where "Save.dat" and "save.dat" are the same file).
- **Activity** lists every change by day. Restores and folder changes can be undone, all at once or one
  game at a time.

## Safe by design

- **Preview first.** Nothing changes until you've seen what will happen.
- **Nothing is deleted.** Replaced saves and folders are kept as safety copies until you move them to the
  Trash.
- **Windows drives are only read.** A drive Nisse mounts is mounted read-only and unmounted when you
  close Nisse.
- **Steam is closed first** whenever Nisse changes something Steam uses.

## Screenshots

<table>
  <tr>
    <td><img src="docs/screenshots/migrate.webp" alt="Migrate Games: the games on a Windows drive, with their sizes"></td>
    <td><img src="docs/screenshots/restore.webp" alt="Restore Saves: each game's preview on its cover, one warning that the save on this PC is newer"></td>
  </tr>
  <tr>
    <td align="center">Migrate games from a Windows drive</td>
    <td align="center">Restore saves, with a preview per game</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/game.webp" alt="A game's page: its Proton, its ProtonDB rating, fixes and history"></td>
    <td><img src="docs/screenshots/activity.webp" alt="Activity: changes grouped by day, with undo"></td>
  </tr>
  <tr>
    <td align="center">A game's page, with fixes and its ProtonDB rating</td>
    <td align="center">Every change by day, with undo</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/home-hygge.webp" alt="The home screen in the painted Hygge picture style"></td>
    <td><img src="docs/screenshots/library-light.webp" alt="The library in the light theme"></td>
  </tr>
  <tr>
    <td align="center">Painted picture style</td>
    <td align="center">Light theme</td>
  </tr>
</table>

## Install

There are no packages yet. Build Nisse with Rust 1.100 or newer:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Some features need extra tools. Settings shows which are missing and how to install them.

| Tool | Needed for |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | games you haven't started on Linux yet (Nisse can download it; needs python3) |
| e2fsprogs (`chattr`, `lsattr`) | Windows-style file names |
| curl | downloads |

## Getting started

1. **Migrate Games**: choose your Windows drive, tick the games, preview, start. Then let Steam verify
   each game once (Properties › Installed Files › Verify integrity).
2. **Restore Saves**: choose your Ludusavi backup, tick the games, preview, restore.
3. Start each game and check your progress. Keep the backup until you have.

Why not just Steam Cloud? Many games don't use it, and the ones that do often sync only part of your
progress, or sync differently on Windows and Linux.

## Privacy

Nisse works offline. He only goes online for:

- **Ludusavi's list of save locations** (from GitHub), if it isn't on your PC yet or you update it.
- **umu-launcher** (from its GitHub releases), only when you click Download. Its checksum is verified.
- **Compatibility badges**, only if you turn them on in Settings: each game's Steam number goes to
  [ProtonDB](https://www.protondb.com), and the anti-cheat list comes from
  [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Command line

The app's main features also work from the terminal. Commands that change files are dry runs until you
add `--apply`.

```sh
nisse doctor
nisse migrate DRIVE [APPID... | --all] [--to LIBRARY] [--linux-version APPID...] [--apply]
nisse restore BACKUP [--only GAME...] [--saves-only] [--create-prefix [--proton DIR]] [--json] [--apply]
nisse restore-drive DRIVE [--user NAME] [--path GAME=PATH] [same options as restore]
nisse cloud-check BACKUP [--only GAME...]
nisse history [RUN]
nisse undo RUN [--folders] [--apply]
nisse prefix create APPID --proton DIR [--move-existing]
nisse prefix casefold (APPID... | --all) [--apply]
```

`nisse help COMMAND` explains each one.

<details>
<summary>Details</summary>

- `BACKUP` is a Ludusavi backup folder in the default "simple" format. Zip and differential backups
  aren't supported.
- Replaced files are kept as `*.before-ludusavi`, replaced prefixes as `<appid>.before-umu-<time>`, old
  `drive_c` folders as `drive_c.no-casefold-<time>`.
- Every run that changes something is logged in `~/.local/state/nisse/runs/`. `history` lists the runs and
  their kept copies; `undo` only puts back files that are unchanged since.
- `cloud-check` compares a backup with Steam's list of cloud files from its last sync on this PC. Valve
  doesn't document that list.
- `migrate` doesn't copy Workshop content.
- Exit codes: 0 done, 1 something failed, 2 prefix created but not case-insensitive like Steam's,
  130 interrupted.

</details>

## Languages

The app is in English, Danish, Finnish, French, German, Japanese, Korean, Norwegian, Simplified and Traditional
Chinese, Spanish and Swedish (all but English machine-translated for now). The command line is English only.
This README is in the same languages (links at the top).

## License

- Nisse's source code is under [GPL-3.0-or-later](LICENSE).
- The app uses [Slint](https://slint.dev) under its GPL-3.0-only option, so the built `nisse-gui` is
  GPL-3.0-only.
- Banner titles use the [Fraunces](https://github.com/undercasetype/Fraunces) font (SIL Open Font License
  1.1, `crates/nisse-gui/assets/fonts/OFL.txt`).
- Compatibility data comes from [ProtonDB](https://www.protondb.com) and
  [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).

Tests: [docs/TESTING.md](docs/TESTING.md).
