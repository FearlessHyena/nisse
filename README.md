<p align="center">
  <img src="crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  Migrate your Steam Windows games and their saves to Linux, without having to download them again.
</p>

> [!NOTE]
> Nisse is a work in progress. He never deletes anything, but keep your backups until your games work on
> Linux.

<p align="center">
  <img src="docs/screenshots/library.png" alt="The library: every Steam game, which ones were started on Linux, and their compatibility" width="800">
</p>

## What is Nisse?

In Nordic folklore, a Nisse is a small house spirit in a red cap who looks after the farm. This one looks
after your games: he moves them and their saves from Windows to Linux, and keeps a copy of anything he
replaces.

## Features

- **Migrate games** from a Windows drive into a Steam library on Linux, without downloading them again.
  Every byte is compared before Steam sees the game, and an interrupted copy continues where it stopped.
- **Restore saves** from a [Ludusavi](https://github.com/mtkennerly/ludusavi) backup or straight from a
  Windows drive. Games you haven't started yet get their Windows folder first, via
  [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher), which Nisse can download for you.
- **Find games fast.** Grid or list, filters, search, and sorting by name, size or last played, with
  Steam's own game pictures.
- **Fix games that won't start.** Give a game a fresh Windows folder (the old one is kept), or turn on
  Windows-style file names ("Save.dat" and "save.dat" as one file).
- **Activity.** Every change is listed and restores and folder changes can be undone.

## Why not just Steam Cloud?

Steam Cloud often brings back only part of your progress, or nothing:

- Many games don't use it.
- The developer picks what is synced, so settings, extra save slots or mods can stay behind.
- Some games sync differently on Windows and Linux, so Windows saves never arrive.

Nisse restores everything your Ludusavi backup or Windows drive has. `nisse cloud-check` shows which games
really need it.

## Safe by design

- **Preview first.** Nothing changes until you've seen the preview.
- **Nothing is deleted.** Replaced saves and folders are kept as safety copies until you move them to the
  Trash.
- **Undo** restores and folder changes from Activity.
- **Windows drives are only read.** Nisse can mount one read-only, and unmounts it when you close the app.
- **Steam is closed first** before Nisse changes anything Steam uses.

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

Some features need extra tools. Settings shows which are missing and how to get them.

| Tool | Needed for |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | games you haven't started yet (Nisse can download it, needs python3) |
| e2fsprogs (`chattr`, `lsattr`) | Windows-style file names |
| curl | downloads (Ludusavi's save list, umu-launcher) |

## Using the app

1. **Migrate Games**: pick your Windows drive, tick the games, preview, start. Then let Steam verify each
   game once (Properties › Installed Files › Verify integrity).
2. **Restore Saves**: pick your Ludusavi backup, tick the games, preview, restore.
3. Start each game and check your progress. Then you no longer need the backup or the safety copies.

## Privacy

Nisse works offline. He only goes online for:

- **Ludusavi's list of save locations** from GitHub, if it isn't on your PC yet or you update it.
- **umu-launcher** from its GitHub releases, only when you click Download. The checksum is verified.
- **Compatibility badges**, only if you turn them on in Settings: each game's Steam number goes to
  [ProtonDB](https://www.protondb.com), and the anti-cheat list comes from
  [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Command line

Most of what the app does also works from the terminal.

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
