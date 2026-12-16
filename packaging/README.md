# Packaging and releases

How Nisse's packages are built and released. Everything runs on GitHub Actions and costs nothing:
standard GitHub runners are free in public repositories, and release files have no storage limit.

## What gets built, and when

| When | What happens | Workflow |
|---|---|---|
| Every push to master, every pull request | Formatting, clippy, docs, all tests, mock tests, workflow checks | `ci.yml` |
| Every push to master (and pull requests that change packaging) | Builds the packages, installs each one on Ubuntu 22.04/24.04, Debian 12/13, Fedora, openSUSE Tumbleweed and Arch, and keeps the files 14 days under the run's **Artifacts** | `packages.yml` |
| A version tag `vX.Y.Z` | Same as above, plus a **draft** GitHub release with the files, `SHA256SUMS` and an attestation (a signed record that GitHub Actions built them) | `packages.yml` |
| Publishing that draft release | Updates the AUR packages, once turned on (below) | `aur.yml` |

Packages from master are versioned like `0.1.0~git20261216093000.abc1234` (the commit's time in UTC, then
the commit); package managers sort that before `0.1.0`.

## The packages

| File | For | Made by |
|---|---|---|
| `nisse-VERSION-x86_64-linux.tar.gz` | Any distro (how to install: below) | `tarball.sh` |
| `nisse_VERSION-1_amd64.deb` | Debian, Ubuntu, Linux Mint, Pop!_OS | `deb/build.sh` |
| `nisse-VERSION-1.x86_64.rpm` | Fedora, openSUSE | `rpm/build.sh` + `rpm/nisse.spec` |
| AUR `nisse`, `nisse-bin`, `nisse-git` | Arch, CachyOS, EndeavourOS, Manjaro | `aur/*/PKGBUILD.in` + `aur/render.sh` |

All of them hold the same files, listed once in `install.sh`. The programs are built on Ubuntu 22.04, so
they run on Ubuntu 22.04, Debian 12, Fedora 36, current Arch and newer (any system whose C library, glibc,
is version 2.35 or newer). Each package contains both programs: the app (`nisse-gui`) and the command
line (`nisse`).

To install the tarball for one user, unpack it into `~/.local` from the folder it was downloaded to:

```bash
tar -xzf nisse-*-x86_64-linux.tar.gz --strip-components=1 -C ~/.local
```

The menu entry starts `nisse-gui` by name: if clicking it does nothing, `~/.local/bin` isn't in the
desktop's PATH (the list of folders searched for programs). Not tried on Steam Deck yet.

## Making a release

1. Set the version in the top `Cargo.toml` (`[workspace.package] version`) and merge that to master.
2. Tag that commit `vX.Y.Z` (same version) and push the tag.
3. Wait for the Packages workflow; it makes a draft release. Check the files and notes, then publish it.
4. Raise the version in `Cargo.toml` right away (e.g. to the next patch), so builds from master sort
   after the release.

## Turning on AUR updates

1. Make an account on aur.archlinux.org and add an SSH public key to it (a key only for this).
2. In the repository's Settings > Secrets and variables > Actions:
   - secrets `AUR_USERNAME`, `AUR_EMAIL` (shown in the AUR commits) and `AUR_SSH_PRIVATE_KEY`;
   - variable `AUR_PUBLISH` = `true`.
3. The next published release updates all three packages. To push an already published release, run the
   AUR workflow by hand with its version.

## Optional settings

- Repository variable `PACKAGER`: the "Name <email>" written into the .deb and .rpm. If it isn't set,
  the repository owner's GitHub no-reply address is used.

## Not built (yet)

- **Flatpak**: inside Flatpak's sandbox Nisse can't see whether Steam is running, so it could change
  Steam's files while Steam is open. That has to be solved first.
- **Official Debian/Ubuntu/Fedora repositories, Launchpad PPAs**: they build with the distro's own Rust,
  which is older than the Rust 1.100 Nisse needs (Debian 13, Ubuntu 24.04), or need every Rust library
  packaged separately.
- **A Fedora Copr repository** (updates through dnf): possible, since Fedora 43 and newer have Rust 1.100;
  needs a Fedora account.
