//! Command-line front end for the `nisse` library: argument parsing and exit codes only.
//! All the work happens in the library (src/lib.rs), so a GUI such as Heinzel can reuse it.

use clap::{Parser, Subcommand};
use nisse::{doctor, prefix, restore, ui, util};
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
    /// Create or repair Proton prefixes
    #[command(subcommand)]
    Prefix(PrefixCmd),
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
                backup,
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
            Ok(prefix::casefold(&prefix::CasefoldOptions {
                appids,
                all,
                apply,
            }))
        }
        Cmd::Doctor => doctor::run(),
    };
    match code {
        Ok(c) => std::process::exit(c),
        Err(e) => ui::stop(format!("{e:#}")),
    }
}
