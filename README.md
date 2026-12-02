<p align="center">
  <img src="crates/nisse-gui/ui/images/icons/app.svg" alt="" width="96">
</p>

<h1 align="center">Nisse</h1>

<p align="center">
  Move your Windows games and their saves to Steam on Linux, without downloading them again.
</p>

> [!NOTE]
> Nisse is a work in progress. Everything is tested with mock data, but it has seen few real drives and
> Steam libraries so far. Keep your backups until each game has started once on Linux.

<p align="center">
  <img src="docs/screenshots/library.png" alt="The library: every Steam game, which ones were started on Linux, and their compatibility" width="800">
</p>

## What it does

- **Migrate games** from a Windows drive into a Steam library on Linux. Nisse copies them, compares every
  byte, and adds a game to Steam only when everything matches. No download, and it continues where it
  stopped.
- **Restore saves** from a [Ludusavi](https://github.com/mtkennerly/ludusavi) backup, or straight from a
  Windows drive, into each game's Proton folder. Steam Cloud sometimes keeps only part of a game's saves;
  this brings all of them.
- **Prepare games** you haven't started yet, so their saves have somewhere to go
  (with [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher)).
- **Fix a game** that won't start: start its Windows folder fresh, or switch it to Windows-style file names
  ("Save.dat" and "save.dat" count as one file, as Steam does).
- **Show what's going on**: which games were started on Linux, which need attention, and
  everything Nisse has changed.

## Safe by design

- **Preview first.** Nothing changes until you have seen the preview and pressed the button.
- **Nothing is deleted.** Replaced saves and folders are kept as safety copies. You decide when they go
  to the Trash.
- **Undo.** Restores and folder changes can be undone from Activity.
- **Windows drives are only read.** Nisse can mount one read-only for you and unmounts it again when it
  closes.
- **Steam stays out of the way.** Nisse asks to close Steam before it changes anything Steam uses.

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

The screenshots show made-up example data.

## Install

There are no packages yet. Build it from this repository with Rust 1.100 or newer:

```sh
cargo build --release --locked -p nisse-gui   # the app
cargo build --release --locked                # the command line
install -Dm755 target/release/nisse-gui ~/.local/bin/nisse-gui
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Nisse also uses, when needed:

| Tool | For |
|---|---|
| [umu-launcher](https://github.com/Open-Wine-Components/umu-launcher) | preparing games you haven't started yet |
| e2fsprogs (`chattr`, `lsattr`) | Windows-style file names |
| curl | downloading Ludusavi's list of save locations, if it isn't on your PC yet |

Settings shows which of them are missing and how to install them.

## Using the app

1. **Migrate Games**: pick your Windows drive (Nisse can mount it read-only), tick the games, preview,
   start. Afterwards let Steam verify each game once.
2. **Restore Saves**: pick your Ludusavi backup, tick the games, preview, restore.
3. Start each game once and check your progress. Then you can let go of the backup and the safety copies.

## Privacy

Nisse works offline. It goes online only for:

- **Ludusavi's list of save locations**, from GitHub, when it isn't on your PC yet (or from Settings).
- **Compatibility badges**, only if you turn them on in Settings. Then each game you look up sends its
  Steam number to [ProtonDB](https://www.protondb.com), and the anti-cheat list comes from
  [AreWeAntiCheatYet](https://areweanticheatyet.com).

## Command line

Everything the app does also works from the terminal, for scripts or a closer look.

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
with its Proton version, casefold status and leftover folders, and says which of them may be the only
copy.

`restore-drive` copies saves straight from a mounted Windows drive: from the places in Ludusavi's
manifest (for installed games) and from every `--path`. It only reads the drive; mount it read-only
anyway. It doesn't read the Windows registry or Steam Auto-Cloud settings.

`migrate` copies installed games from a mounted Windows drive into a Steam library, without downloading
them again. It compares every byte, adds a game to Steam only when everything matches, never overwrites
anything, and continues after a stop. Without App IDs it lists the games it finds. Afterwards let Steam
verify each game once. Workshop content isn't copied.

`cloud-check` only reads: it compares a backup with the list of cloud files Steam kept from its last
sync on this PC, so a matching game probably needs no restore. Valve doesn't document that list.

`restore`, `restore-drive`, `migrate`, `undo` and `prefix casefold` are dry runs unless you pass
`--apply`. Nothing gets deleted: replaced files are renamed to `*.before-ludusavi`, replaced prefixes to
`<appid>.before-umu-<time>`, and old `drive_c` folders to `drive_c.no-casefold-<time>`. The `prefix`
commands and `--apply` refuse to run while Steam or a Windows program is open, and Ctrl+C rolls back an
unfinished prefix. umu-run logs and registry saves (`registry/`) go to `~/.local/state/nisse/`.

Every run that changes something is noted in `~/.local/state/nisse/runs/` (one file per run, readable only
by you); `history` lists them with the kept copies. `undo` puts back the saves a restore replaced, but only
files that are unchanged since; the restored ones are set aside as `*.undone-<time>`. With `--folders` it
also puts back a prefix or drive_c that a run set aside; the current one is set aside with everything in
it, so saves made since are in there.

Keep the Ludusavi backup until you've started each game once and seen its saves. Zip backups and
Ludusavi's differential backups are not supported (the latest full backup is used).

If different files belong in the same place (for example an old save in Documents and a newer one in
OneDrive), none of them is copied; they are listed so you can decide.

Exit codes: 0 all done, 1 something failed, 2 prefix created but not case-insensitive like Steam's,
130 interrupted.

</details>

## Languages

The app is in English and Japanese. The Japanese is machine-made for now and will be checked by a native
speaker. The command line is in English.

## Tests

See [docs/TESTING.md](docs/TESTING.md).

## Why "Nisse"?

In Nordic folklore, a nisse is a small house spirit in a red cap. He quietly looks after the farm and keeps
its people and animals safe. Treat him well, and the home does well.

## License

GPL-3.0-or-later. The app uses [Slint](https://slint.dev) under its GPL-3.0-only option, so the finished
`nisse-gui` program as a whole is under GPL version 3. Compatibility data comes from
[ProtonDB](https://www.protondb.com) and [AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT).
