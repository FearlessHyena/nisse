# Testing nisse

All checks below must pass before a change is shared or committed.

| Check | Command |
|---|---|
| Formatting | `cargo fmt --check` |
| Lints | `cargo clippy --workspace --all-targets -- -D warnings` |
| Docs | `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps` |
| Unit tests | `cargo test --workspace` |
| Mock tests | `cargo build --release && tests/fixtures/run.sh` |
| Dependency audit (optional) | `cargo audit` (needs `cargo install cargo-audit --locked`) |

## The window's Restore Saves flow
`cargo test -p nisse-gui` runs it from start to end on mock data without a window. Steam must be closed.

## Pictures of the window
`cargo run -p nisse-gui --example pictures -- FOLDER` draws every screen into a file without opening a
window. It shows the Steam that `STEAM_ROOT` points to: use a mock one, and a mock `HOME`.

## Mock tests (`tests/fixtures/run.sh`)
Runs the release binary against fake Steam libraries in a temporary folder (deleted afterwards).
Nothing outside that folder is touched, so it is safe on a real gaming PC. Steam must be closed
(otherwise it stops with exit code 2). Two table checks need `script` (util-linux) and python3.

- **Stubs** put first in `PATH`:
  - `umu-run`: behaves like umu-launcher `setup_pfx` + Proton `setup_prefix` (pfx symlink when
    pfx is missing, `drive_c/users/steamuser`, `version` file). Env: `UMU_FAIL=1`, `UMU_RC=N`,
    `UMU_SLEEP=S`.
  - `chattr` / `lsattr`: emulate ext4 casefold by inode (flag follows renames, inherited by new
    subfolders, `+F` only on empty folders, only with `CHATTR_OK=1`). Works on any filesystem.
  - `cp`: optional delay (`CPSLEEP=S`) to test Ctrl+C during a copy.
- **Covers**: prefix create (incl. rollback, Ctrl+C, closed pipe, refusals), prefix casefold (incl.
  case clashes, umu symlink prefixes, timestamps, symlinks), restore (dry run, `--create-prefix`
  Proton selection, `--saves-only` rules, case-insensitive folder reuse, `.before-ludusavi`,
  running it twice, failed copies, unsafe paths), restore-drive (users, extra paths, drive
  unchanged), cloud-check, migrate (drive
  unchanged, stop and continue, damaged copies, shared folders, no space), history, undo, doctor (leftover folders, labels, tables).
- **Parity** (optional): compares resulting files (paths, sizes, timestamps) with the Python
  reference `tests/reference/ludusavi-to-proton-v6.py` on `tests/fixtures/parity-v5/` in 4 modes.
  Needs python3 + PyYAML and a Ludusavi manifest (`~/.config/ludusavi/manifest.yaml` or
  `NISSE_MANIFEST=...`); skipped otherwise.
- Run as a normal user (prefix commands refuse root). Exit code 0 = all passed.

## Not covered by automated tests
- Real ext4 casefold and real umu/Proton runs. Check manually on a non-critical game:
  `nisse prefix create APPID --proton DIR`, then `lsattr -d .../pfx/drive_c` shows `F`, and the
  game starts from Steam with its restored save.

## Picture styles and motion (by hand, in a real window)
`STORYBOOK=1` makes the picture tool draw the painted style (Hygge; called `storybook` in the code, Lagom is `classic`). The rest needs a real window:

```sh
cargo run --release -p nisse-gui
SLINT_DEBUG_PERFORMANCE=refresh_lazy,console cargo run --release -p nisse-gui
```

- Settings > Picture style: switching Lagom and Hygge changes the banner of every page at once, the goat
  ride on Migrate's progress bar and the lantern; after closing and starting again the choice is still there.
- With `SLINT_DEBUG_PERFORMANCE`: on a page left alone, the frames per second drop to nothing after about 20 s
  (the snow and the glow settle); with the window minimized there are no frames.
- During a copy: the numbers go on while the window is minimized, and are right when it comes back.
- Reduce motion: no snow, glow, swinging or riding, but the progress bar still fills.
- Reduce motion's first value follows the desktop (Plasma: animation speed "Instant"); once it is set in
  Settings, that choice wins.
