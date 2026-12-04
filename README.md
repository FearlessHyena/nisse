<p align="center">
  <img src="crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  Migrate your Steam Windows games and their saves to Linux, without having to download them again.
</p>

> [!NOTE]
> Nisse is still a work in progress, and while he doesn't perform destructive operations, please keep your
> backups until you verify your game works on Linux.

<p align="center">
  <img src="docs/screenshots/library.png" alt="The library: every Steam game, which ones were started on Linux, and their compatibility" width="800">
</p>

## What is Nisse?

In Nordic folklore, a Nisse is a small house spirit in a red cap. He quietly looks after the farm and keeps
its people and animals safe. This Nisse looks after your games: he moves them and their saves from Windows to
Linux, and keeps a copy of anything he replaces.

## Features

- **Migrate games** from a Windows drive into a Steam library on Linux. Nisse copies them, compares every
  byte, and adds a game to Steam only when everything matches. Nothing is downloaded again, and an
  interrupted copy continues where it left off.
- **Restore saves** from a [Ludusavi](https://github.com/mtkennerly/ludusavi) backup, or straight from a
  Windows drive, into each game's Proton folder.
- **Prepare games** you haven't started yet, so their saves can be restored before the first launch. This
  uses [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher).
- **Fix games that won't start.** Give a game a fresh, empty Windows folder (the old one is kept), or turn
  on Windows-style file names. Windows treats "Save.dat" and "save.dat" as the same file, but Linux doesn't,
  and some games get confused by that.
- **Activity log.** Every change Nisse makes is listed, newest first, and restores and folder changes can
  be undone from there.

## Why not just Steam Cloud?

Steam Cloud often brings back only part of your progress, or nothing at all:

- **Not every game uses it.** Many games keep their saves only on your PC.
- **The developer decides what is synced.** Often only some folders are, so settings, extra save slots or
  mods stay behind. Each game also has a storage limit.
- **Some games sync differently on each system.** Saves made on Windows then never reach the game on Linux.
- **Games without their own cloud settings** sync only a default folder, and saves kept elsewhere are left
  out.

Nisse restores everything your [Ludusavi](https://github.com/mtkennerly/ludusavi) backup has, or takes
the saves straight from your Windows drive. On the command line, `nisse cloud-check` compares a backup
with what Steam Cloud has, so you know which games really need a restore.

## Safe by design

- **Preview first.** Nothing changes until you have seen the preview and confirmed it.
- **Nothing is deleted.** Replaced saves and folders are kept as safety copies. You decide when they go
  to the Trash.
- **Undo.** Restores and folder changes can be undone from Activity.
- **Windows drives are only read.** Nisse can mount one read-only for you, and unmounts it again when you
  close the app.
- **Steam is closed first.** Nisse asks to close Steam before he changes anything Steam uses.

## Screenshots

<table>
  <tr>
    <td><img src="docs/screenshots/migrate.png" alt="Migrate Games: the games on a Windows drive, ready to copy"></td>
    <td><img src="docs/screenshots/restore.png" alt="Restore Saves: the games in a Ludusavi backup, compared with the saves on Linux"></td>
  </tr>
  <tr>
    <td align="center">Migrate games from a Windows drive</td>
    <td align="center">Restore saves from a Ludusavi backup</td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/game.png" alt="A game's page with its ProtonDB rating and ways to fix it"></td>
    <td><img src="docs/screenshots/activity.png" alt="Activity: everything Nisse changed, with undo"></td>
  </tr>
  <tr>
    <td align="center">A game's page, with fixes and its ProtonDB rating</td>
    <td align="center">Everything Nisse changed, with undo</td>
  </tr>
</table>

<details>
<summary>Light theme</summary>
<p align="center"><img src="docs/screenshots/home-light.png" alt="The home screen in the light theme" width="800"></p>
</details>

## Install

There are no packages yet. Build Nisse from this repository with Rust 1.100 or newer:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Some features need extra tools:

| Tool | Needed for |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | preparing games you haven't started yet |
| e2fsprogs (`chattr`, `lsattr`) | Windows-style file names |
| curl | downloading Ludusavi's list of save locations, if it isn't on your PC yet |

The Settings screen shows which ones are missing and how to install them.

## Using the app

1. **Migrate Games**: pick your Windows drive (Nisse can mount it read-only), tick the games, run the
   preview, then start. Afterwards, let Steam verify each game once (Properties › Installed Files › Verify
   integrity).
2. **Restore Saves**: pick your Ludusavi backup, tick the games, run the preview, then restore.
3. Start each game once and check your progress. Once everything works, you no longer need the backup or
   the safety copies.

## Privacy

Nisse works offline. He only connects to the internet for:

- **Ludusavi's list of save locations**, downloaded from GitHub if it isn't on your PC yet, or when you
  update it in Settings.
- **Compatibility badges**, only if you turn them on in Settings. Then each game you look up sends its
  Steam number to [ProtonDB](https://www.protondb.com), and the anti-cheat list comes from
  [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Command line

Everything the app does can also be done from the terminal.

```sh
nisse doctor
nisse history [RUN]
nisse undo RUN [--folders] [--apply]
nisse restore BACKUP [--only GAME...] [--saves-only] [--create-prefix [--proton DIR]] [--json] [--apply]
nisse restore-drive DRIVE [--user NAME] [--path GAME=PATH] [same options as restore]
nisse migrate DRIVE [APPID... | --all] [--to LIBRARY] [--apply]
nisse cloud-check BACKUP [--only GAME...]
nisse prefix create APPID --proton DIR [--move-existing]
nisse prefix casefold (APPID... | --all) [--apply]
```

<details>
<summary>What each command does</summary>

`BACKUP` is a Ludusavi backup folder in the default "simple" format. `doctor` lists every prefix
with its Proton version, casefold status and leftover folders, and points out any folder that may be the
only copy of your saves.

`restore-drive` copies saves straight from a mounted Windows drive: from the places in Ludusavi's
manifest (for installed games) and from every `--path`. It only reads from the drive, but mounting it
read-only is still the safest choice. It doesn't read the Windows registry or Steam Auto-Cloud settings.

`migrate` copies installed games from a mounted Windows drive into a Steam library, without downloading
them again. It compares every byte, adds a game to Steam only when everything matches, never overwrites
anything, and continues where it left off if interrupted. Without App IDs it lists the games it finds.
Afterwards, let Steam verify each game once. Workshop content isn't copied.

`cloud-check` changes nothing. It compares a backup with the list of cloud files Steam kept from its last
sync on this PC. If they match, the game probably doesn't need a restore. Valve doesn't document that list.

`restore`, `restore-drive`, `migrate`, `undo` and `prefix casefold` are dry runs unless you pass
`--apply`. Nothing gets deleted: replaced files are renamed to `*.before-ludusavi`, replaced prefixes to
`<appid>.before-umu-<time>`, and old `drive_c` folders to `drive_c.no-casefold-<time>`. The `prefix`
commands and `--apply` refuse to run while Steam or a Windows program is open, and Ctrl+C rolls back an
unfinished prefix. umu-run logs and registry saves (`registry/`) go to `~/.local/state/nisse/`.

Every run that changes something is noted in `~/.local/state/nisse/runs/` (one file per run, readable only
by you); `history` lists them with the kept copies. `undo` puts back the saves a restore replaced, but only
files that are unchanged since; the restored ones are set aside as `*.undone-<time>`. With `--folders` it
also puts back a prefix or drive_c that a run set aside; the current one is set aside with everything in
it, so any saves made since then are kept there.

Keep the Ludusavi backup until you've started each game once and seen its saves. Zip backups and
Ludusavi's differential backups are not supported; Nisse uses the latest full backup.

If different files belong in the same place (for example an old save in Documents and a newer one in
OneDrive), none of them is copied. Nisse lists them so you can decide which one to keep.

Exit codes: 0 all done, 1 something failed, 2 prefix created but not case-insensitive like Steam's,
130 interrupted.

</details>

## Languages

| Language | Status |
|---|---|
| English | Complete |
| Japanese | Machine-translated for now, so it might have a few errors |
| Spanish, Chinese | Planned |

The command line is in English only.

## Tests

See [docs/TESTING.md](docs/TESTING.md).

## License

- Nisse's own source code (the library, the command line and the app) is under
  [GPL-3.0-or-later](LICENSE).
- The app is built with [Slint](https://slint.dev), which the app uses under Slint's GPL-3.0-only option. So
  the finished `nisse-gui` program, Slint included, is under GPL-3.0 only.
- The banner titles use the [Fraunces](https://github.com/undercasetype/Fraunces) font, under the SIL Open Font
  License 1.1 (`crates/nisse-gui/assets/fonts/OFL.txt`).
- Compatibility data comes from [ProtonDB](https://www.protondb.com) and
  [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).
