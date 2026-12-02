# Nisse

Restores Windows game saves from a [Ludusavi](https://github.com/mtkennerly/ludusavi) backup into
Steam/Proton on Linux

While Steam cloud saves are sometimes good enough, in several cases, the cloud saves only backup some of your saves which isn't ideal

Still a work in progress

It can also create a game's prefix without launching the game (via umu-launcher) and enable ext4
casefolding on prefixes that don't have it.

## Build

```sh
cargo build --release --locked
install -Dm755 target/release/nisse ~/.local/bin/nisse
```

Needs Rust 1.100+. At runtime: umu-launcher (for `prefix create`), e2fsprogs (`chattr`/`lsattr`),
and curl if Ludusavi's manifest isn't already on disk.

The graphical interface is optional and still being built. It shows your library and what Nisse did, and can
restore saves, migrate games, repair a game's Windows folder, undo, and move safety copies
to the Trash:

```sh
cargo build --release --locked -p nisse-gui
```

If you turn it on in Settings, it shows compatibility badges from [ProtonDB](https://www.protondb.com) and
[AreWeAntiCheatYet](https://areweanticheatyet.com) (MIT license). It looks up only the games you open or
migrate, and sends their Steam numbers to ProtonDB; it is off at first.

It uses [Slint](https://slint.dev) under the GPL-3.0-only option, so the finished `nisse-gui` program as a
whole is under GPL version 3. Nisse's own source, the library and the command line are GPL-3.0-or-later.

## Usage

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

`restore`, `restore-drive`, `migrate`, `undo` and `prefix casefold` are dry runs unless you pass `--apply`. Nothing gets deleted:
replaced files are renamed to `*.before-ludusavi`, replaced prefixes to
`<appid>.before-umu-<time>`, and old `drive_c` folders to `drive_c.no-casefold-<time>`. The
`prefix` commands and `--apply` refuse to run while Steam or a Windows program is open, and
Ctrl+C rolls back an unfinished prefix. umu-run logs and registry saves (`registry/`) go to
`~/.local/state/nisse/`.

Every run that changes something is noted in `~/.local/state/nisse/runs/` (one file per run, readable only
by you); `history` lists them with the kept copies. `undo` puts back the saves a restore replaced, but only
files that are unchanged since; the restored ones are set aside as `*.undone-<time>`. With `--folders` it
also puts back a prefix or drive_c that a run set aside; the current one is set aside with everything in
it, so saves made since are in there.

Keep the Ludusavi backup until you've started each game once and seen its saves. Zip backups and
Ludusavi's differential backups are not supported (the latest full backup is used).

If different files belong in the same place (e.g. an old save in Documents and a newer one in OneDrive),
none of them is copied; they are listed so you can decide.

Exit codes: 0 all done, 1 something failed, 2 prefix created but not case-insensitive like Steam's,
130 interrupted.

## Tests

See [docs/TESTING.md](docs/TESTING.md).

## License

GPL-3.0-or-later
