//! Command-line front end for the `nisse-core` library: argument parsing and exit codes only.
//! All the work happens in the library (crates/nisse-core), so a GUI such as Heinzel can reuse it.

// Doc comments here are help texts; <...> in them is not HTML.
#![allow(rustdoc::invalid_html_tags)]

use clap::{Parser, Subcommand};
use nisse_core::{cloud, doctor, migrate, prefix, restore, runlog, ui, undo, util, windrive};
use std::path::PathBuf;

#[derive(Parser)]
#[command(version, about, long_about = None, after_help = "Safe by default: every command that changes files does a dry run unless you add --apply\n(prefix create always changes things - it refuses to touch an existing prefix without --move-existing).")]
struct Cli {
    /// Turn colors off (also: NO_COLOR=1)
    #[arg(long, global = true)]
    no_color: bool,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Copy saves from a Windows Ludusavi backup into the games' Proton prefixes
    #[command(
        after_help = "Examples:\n  restore BACKUP --only \"Abzû\"                       dry run for one game\n  restore BACKUP --only \"Abzû\" --saves-only --apply   copy only save files\n  restore BACKUP --create-prefix --proton \"PROTON_DIR\" --apply\n\nExisting files that differ are kept as <name>.before-ludusavi, never deleted.\nFolder names are matched regardless of upper/lower case."
    )]
    Restore {
        /// Ludusavi backup folder (default "simple" format)
        backup: PathBuf,
        /// Only these games (names as Ludusavi shows them, any case)
        #[arg(long, num_args = 1..)]
        only: Vec<String>,
        /// Skip files Ludusavi tags as settings (unless the game has no save-tagged files)
        #[arg(long)]
        saves_only: bool,
        /// Really copy (without it: dry run)
        #[arg(long)]
        apply: bool,
        /// Create missing prefixes first (Steam must be closed)
        #[arg(long)]
        create_prefix: bool,
        /// Proton folder for --create-prefix when a game has no Proton forced in Steam
        #[arg(long, value_name = "DIR")]
        proton: Option<PathBuf>,
        /// Ludusavi manifest.yaml (default: Ludusavi's own copy)
        #[arg(long, value_name = "FILE")]
        manifest: Option<PathBuf>,
        /// Show full paths and identical files too
        #[arg(short, long)]
        verbose: bool,
        /// Print only a summary as JSON (errors go to stderr; the exit code stays the same)
        #[arg(long, conflicts_with = "verbose")]
        json: bool,
    },
    /// Copy saves from a mounted Windows drive (only read) into the games' Proton prefixes
    #[command(
        after_help = "Looks where the Ludusavi manifest says installed games keep their saves, and in every --path.\nMount the drive read-only first, e.g.: udisksctl mount -b /dev/disk/by-label/LABEL -o ro\nExample: restore-drive /run/media/alex/Windows --only \"Abzû\" --path \"Abzû=C:/Users/alex/Saves\""
    )]
    RestoreDrive {
        /// Where the Windows drive (C:) is mounted
        drive: PathBuf,
        /// Windows user folder, if there are several
        #[arg(long, value_name = "NAME")]
        user: Option<String>,
        /// Look in this place too (can be given several times)
        #[arg(long, value_name = "GAME=PATH", value_parser = game_path)]
        path: Vec<(String, String)>,
        /// Only these games (names as Ludusavi shows them, any case)
        #[arg(long, num_args = 1..)]
        only: Vec<String>,
        /// Skip files Ludusavi tags as settings (unless the game has no save-tagged files)
        #[arg(long)]
        saves_only: bool,
        /// Really copy (without it: dry run)
        #[arg(long)]
        apply: bool,
        /// Create missing prefixes first (Steam must be closed)
        #[arg(long)]
        create_prefix: bool,
        /// Proton folder for --create-prefix when a game has no Proton forced in Steam
        #[arg(long, value_name = "DIR")]
        proton: Option<PathBuf>,
        /// Ludusavi manifest.yaml (default: Ludusavi's own copy)
        #[arg(long, value_name = "FILE")]
        manifest: Option<PathBuf>,
        /// Show full paths and identical files too
        #[arg(short, long)]
        verbose: bool,
        /// Print only a summary as JSON (errors go to stderr; the exit code stays the same)
        #[arg(long, conflicts_with = "verbose")]
        json: bool,
    },
    /// Create or repair Proton prefixes
    #[command(subcommand)]
    Prefix(PrefixCmd),
    /// Copy installed games from a mounted Windows drive (only read) into a Steam library here
    #[command(
        after_help = "Without App IDs: lists the games on the drive.\nMount the drive read-only first, e.g.: udisksctl mount -b /dev/disk/by-label/LABEL -o ro\nEvery file is compared after copying. Nothing that exists is overwritten. After a stop, run the same command again to continue."
    )]
    Migrate {
        /// Where the Windows drive is mounted (or a Steam library on it)
        drive: PathBuf,
        /// Steam App IDs to copy
        appids: Vec<u64>,
        /// Every game that isn't on Linux yet
        #[arg(long, conflicts_with = "appids")]
        all: bool,
        /// Steam library to copy to (needed if there are several)
        #[arg(long, value_name = "LIBRARY")]
        to: Option<PathBuf>,
        /// Really copy (without it: dry run)
        #[arg(long)]
        apply: bool,
        /// Games (App IDs) to run as their Linux version: Steam downloads it, and their saves may be
        /// elsewhere. Other games that have one get Proton, so they keep the copied Windows version.
        #[arg(long, value_name = "APPID", value_delimiter = ',', num_args = 1..)]
        linux_version: Vec<u64>,
    },
    /// Compare a Ludusavi backup with Steam's list of cloud files (only reads)
    CloudCheck {
        /// Ludusavi backup folder (default "simple" format)
        backup: PathBuf,
        /// Only these games (names as Ludusavi shows them, any case)
        #[arg(long, num_args = 1..)]
        only: Vec<String>,
        /// Ludusavi manifest.yaml (default: Ludusavi's own copy)
        #[arg(long, value_name = "FILE")]
        manifest: Option<PathBuf>,
        /// Show identical files too
        #[arg(short, long)]
        verbose: bool,
    },
    /// What earlier runs changed and where the kept copies are (only reads)
    History {
        /// Show everything this run changed
        run: Option<String>,
    },
    /// Undo a restore: put the kept older saves back (with --folders also Windows folders)
    #[command(
        after_help = "Only files that are unchanged since the restore are touched. The restored files are set aside as <name>.undone-<time>, never deleted."
    )]
    Undo {
        /// Run to undo, as shown by: nisse history
        run: String,
        /// Also put back prefixes and drive_c folders that the run set aside; the current one is set
        /// aside with everything in it, also saves made since
        #[arg(long)]
        folders: bool,
        /// Really undo (without it: dry run)
        #[arg(long)]
        apply: bool,
    },
    /// Overview of all prefixes: Proton version, casefold, leftover folders
    Doctor,
}

#[derive(Subcommand)]
enum PrefixCmd {
    /// Create a game's prefix without starting the game (uses umu-run; Steam must be closed)
    Create {
        /// Steam App ID
        appid: u64,
        /// Proton folder the game uses in Steam (Properties > Compatibility)
        #[arg(long, value_name = "DIR")]
        proton: PathBuf,
        /// If a prefix exists, keep it as <appid>.before-umu-<time> and build a new one
        #[arg(long)]
        move_existing: bool,
    },
    /// Make existing prefixes case-insensitive (ext4 casefold), like Steam-made ones
    Casefold {
        /// Steam App IDs
        appids: Vec<u64>,
        /// Every prefix without casefold, in libraries that support it
        #[arg(long, conflicts_with = "appids")]
        all: bool,
        /// Really do it (without it: dry run)
        #[arg(long)]
        apply: bool,
    },
}

fn game_path(s: &str) -> Result<(String, String), String> {
    match s.split_once('=') {
        Some((g, p)) if !g.is_empty() && !p.is_empty() => Ok((g.into(), p.into())),
        _ => Err("use GAME=PATH".into()),
    }
}

fn main() {
    let cli = Cli::parse();
    if cli.no_color {
        console::set_colors_enabled(false);
        console::set_colors_enabled_stderr(false);
    }
    util::install_ctrlc();
    let code = match cli.command {
        Cmd::Restore {
            backup,
            only,
            saves_only,
            apply,
            create_prefix,
            proton,
            manifest,
            verbose,
            json,
        } => {
            // files copied as root would belong to root, and the game couldn't save
            if (apply || create_prefix) && util::is_root() {
                ui::stop("run as your normal user, not with sudo. Nothing changed.");
            }
            let proton = proton.map(|p| std::path::absolute(&p).unwrap_or(p));
            restore::run(restore::Options {
                source: restore::Source::Backup(backup),
                only,
                saves_only,
                apply,
                create_prefix,
                proton,
                manifest,
                verbose,
                json,
            })
        }
        Cmd::RestoreDrive {
            drive,
            user,
            path,
            only,
            saves_only,
            apply,
            create_prefix,
            proton,
            manifest,
            verbose,
            json,
        } => {
            if (apply || create_prefix) && util::is_root() {
                ui::stop("run as your normal user, not with sudo. Nothing changed.");
            }
            let proton = proton.map(|p| std::path::absolute(&p).unwrap_or(p));
            restore::run(restore::Options {
                source: restore::Source::Drive(windrive::Drive {
                    root: std::path::absolute(&drive).unwrap_or(drive),
                    user,
                    paths: path,
                }),
                only,
                saves_only,
                apply,
                create_prefix,
                proton,
                manifest,
                verbose,
                json,
            })
        }
        Cmd::Prefix(PrefixCmd::Create {
            appid,
            proton,
            move_existing,
        }) => {
            let proton = std::path::absolute(&proton).unwrap_or(proton);
            Ok(prefix::create(&prefix::CreateOptions {
                appid,
                proton,
                move_existing,
                nested: false,
            }))
        }
        Cmd::Prefix(PrefixCmd::Casefold { appids, all, apply }) => {
            prefix::casefold(&prefix::CasefoldOptions { appids, all, apply })
        }
        Cmd::Migrate {
            drive,
            appids,
            all,
            to,
            apply,
            linux_version,
        } => migrate::run(&migrate::Options {
            drive,
            appids,
            all,
            to,
            apply,
            linux_version,
        }),
        Cmd::CloudCheck {
            backup,
            only,
            manifest,
            verbose,
        } => cloud::run(&cloud::Options {
            backup,
            only,
            manifest,
            verbose,
        }),
        Cmd::History { run } => runlog::history(run.as_deref()),
        Cmd::Undo {
            run,
            folders,
            apply,
        } => undo::run(&undo::Options {
            run,
            only: None,
            folders,
            apply,
        }),
        Cmd::Doctor => doctor::run(),
    };
    match code {
        Ok(c) => std::process::exit(c),
        Err(e) => ui::stop(format!("{e:#}")),
    }
}
