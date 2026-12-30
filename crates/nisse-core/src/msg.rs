//! Every message the library sends: what happened, plus the values. The English wording is here and
//! nowhere else; a GUI can word each message in another language by its name and values.
//!
//! Rules: one whole sentence per message (no glued parts), counts as numbers so plurals can follow
//! the language, sizes and paths as values and not as formatted text.

use crate::util;
use std::fmt;
use std::path::{Path, PathBuf};

/// A path shown with ~ for the home folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place(pub PathBuf);

/// A path shown in full.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FullPath(pub PathBuf);

/// A size in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bytes(pub u64);

impl fmt::Display for Bytes {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&util::human(self.0))
    }
}
impl From<Bytes> for Value {
    fn from(b: Bytes) -> Self {
        Value::Bytes(b)
    }
}

impl From<&Path> for Place {
    fn from(p: &Path) -> Self {
        Place(p.into())
    }
}
impl From<&Path> for FullPath {
    fn from(p: &Path) -> Self {
        FullPath(p.into())
    }
}
impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&util::tilde(&self.0))
    }
}
impl fmt::Display for FullPath {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}", self.0.display())
    }
}

/// A value in a message, for formatting it in the user's language.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Value {
    Text(String),
    Number(u64),
    Bytes(Bytes),
    Place(Place),
    FullPath(FullPath),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Text(s) => f.write_str(s),
            Value::Number(n) => n.fmt(f),
            Value::Bytes(b) => b.fmt(f),
            Value::Place(p) => p.fmt(f),
            Value::FullPath(p) => p.fmt(f),
        }
    }
}
impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::Text(s)
    }
}
impl From<u64> for Value {
    fn from(n: u64) -> Self {
        Value::Number(n)
    }
}
impl From<Place> for Value {
    fn from(p: Place) -> Self {
        Value::Place(p)
    }
}
impl From<FullPath> for Value {
    fn from(p: FullPath) -> Self {
        Value::FullPath(p)
    }
}

macro_rules! messages {
    ($($name:ident $({ $($field:ident: $ty:ty),* })? => $english:literal;)*) => {
        #[derive(Debug, Clone, PartialEq, Eq)]
        #[non_exhaustive]
        pub enum Msg {
            $(#[doc = $english] $name $({ $($field: $ty),* })?,)*
        }

        impl Msg {
            /// Name and English text of every message, for making translation files.
            pub const ALL: &[(&str, &str)] = &[$((stringify!($name), $english)),*];

            /// Name that stays the same when the wording changes.
            pub fn id(&self) -> &'static str {
                match self {
                    $(Msg::$name $({ $($field: _),* })? => stringify!($name),)*
                }
            }

            pub fn english(&self) -> &'static str {
                match self {
                    $(Msg::$name $({ $($field: _),* })? => $english,)*
                }
            }

            pub fn values(&self) -> Vec<(&'static str, Value)> {
                match self {
                    $(Msg::$name $({ $($field),* })? => {
                        vec![$($((stringify!($field), Value::from($field.clone()))),*)?]
                    })*
                }
            }
        }

        impl fmt::Display for Msg {
            fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
                match self {
                    $(Msg::$name $({ $($field),* })? => write!(f, $english),)*
                }
            }
        }
    };
}

impl std::error::Error for Msg {}

impl Msg {
    /// The message in other words: `{name}` in `template` is replaced by the value of that name.
    pub fn render(&self, template: &str) -> String {
        self.render_with(template, |_, v| v)
    }

    pub(crate) fn render_with(
        &self,
        template: &str,
        show: impl Fn(&str, String) -> String,
    ) -> String {
        let values = self.values();
        let mut out = String::new();
        let mut rest = template;
        while let Some(start) = rest.find('{') {
            let Some(len) = rest[start..].find('}') else {
                break;
            };
            out.push_str(&rest[..start]);
            let hole = &rest[start..=start + len];
            let name = &hole[1..hole.len() - 1];
            match values.iter().find(|(n, _)| *n == name) {
                Some((_, v)) => out.push_str(&show(name, v.to_string())),
                None => out.push_str(hole),
            }
            rest = &rest[start + len + 1..];
        }
        out + rest
    }
}

/// A made-up language for testing: accented and longer, so untranslated or cut-off text stands out.
pub fn test_language(english: &str) -> String {
    let mut in_hole = false;
    let accented: String = english
        .chars()
        .map(|c| {
            match c {
                '{' => in_hole = true,
                '}' => in_hole = false,
                _ => {}
            }
            match c {
                _ if in_hole => c,
                'a' => 'å',
                'c' => 'ç',
                'e' => 'é',
                'i' => 'ï',
                'n' => 'ñ',
                'o' => 'ø',
                'u' => 'ü',
                'A' => 'Å',
                'E' => 'É',
                'N' => 'Ñ',
                'O' => 'Ø',
                _ => c,
            }
        })
        .collect();
    format!("[{accented}{}]", "~".repeat(english.chars().count() / 3))
}

messages! {
    // general
    Yes => "yes";
    No => "no";
    Reading { file: FullPath } => "reading {file}";
    BackupFolderNotFound { folder: FullPath } => "backup folder not found: {folder}";
    NotInBackup { game: String } => "not in the backup: '{game}' (use the game name exactly as Ludusavi shows it)";
    CannotReadMapping { error: String } => "cannot read mapping.yaml: {error}";
    LabelBackup => "Backup";
    LabelWindowsDrive => "Windows drive";
    LabelCopyTo => "Copy to";
    LabelMode => "Mode";
    ModeDryRun => "DRY RUN";
    ModeNothingChanged => "- nothing is changed (add --apply)";
    Writing { file: FullPath } => "writing {file}";
    Creating { file: FullPath } => "creating {file}";
    Parsing { file: FullPath } => "parsing {file}";
    NotAsRoot => "run as your normal user, not with sudo. Nothing changed.";
    HomeNotSet => "HOME is not set to your home folder. Nothing changed.";
    SteamNotFound { places: String } => "Steam not found (no steamapps/libraryfolders.vdf in {places})";
    SteamRunning => "Steam is running. Quit Steam fully (Steam menu > Exit), then run again. Nothing changed.";
    ManifestNotFound => "Ludusavi manifest not found and download failed. Open Ludusavi once (it downloads it) or pass --manifest FILE";
    DriveFolderNotFound { folder: FullPath } => "drive folder not found: {folder}";
    DriveWritable => "the Windows drive is mounted writable. Nisse only reads it, but a read-only mount is safer: udisksctl mount -b DEVICE -o ro";
    NotAFolder { path: FullPath } => "{path} is not a folder";

    NothingChanged => "Nothing changed.";
    Interrupted => "interrupted";
    NothingToDo => "Nothing to do.";
    LabelGame => "Game";
    LabelLibrary => "Library";
    LabelPrefix => "Prefix";
    LabelProton => "Proton";
    ModeApply => "APPLY";
    WineserverRunning => "a wineserver is running (a Windows program is still open). Close it, then run again. Nothing changed.";
    CasefoldToolsNeeded => "chattr/lsattr not found (package e2fsprogs). Nothing changed.";
    CouldNotCreate { path: FullPath, error: String } => "could not create {path}: {error}";

    // prefix create
    PutBackFailed { kept: Place, place: Place, error: String, command: String } => "could NOT put {kept} back as {place} ({error}). Move it back yourself before starting the game: {command}";
    NoProtonThere { folder: FullPath } => "no executable 'proton' in {folder}. Nothing changed.";
    UmuNeeded => "umu-run not found: install umu-launcher, or let the Nisse app download it (Settings). Nothing changed.";
    AppNotInstalled { appid: u64 } => "app {appid} is not installed in any Steam library. Nothing changed.";
    HasPrefix => "this game already has a prefix. Restore saves into it directly, or add --move-existing to set it aside and build a new one. Nothing changed.";
    CouldNotSetAside { error: String } => "could not rename the old folder: {error}. Nothing changed.";
    OldPrefixKept { place: Place } => "old prefix kept as {place}";
    OldFolderKept { place: Place } => "existing folder (no prefix inside) kept as {place}";
    HalfMadeMoved { place: Place } => "half-made prefix moved to {place} (safe to delete)";
    HalfMadeNotMoved { path: FullPath, error: String } => "could not move {path} aside ({error}) - check it before starting the game";
    OldFolderPutBack { place: Place } => "old folder put back: {place}";
    DriveCCreated => "drive_c created and set case-insensitive (casefold)";
    CasefoldFailed { error: String, example: Place } => "could not set casefold on the new drive_c ({error}), but Steam's prefixes here have it (e.g. {example})";
    CasefoldNotAvailable => "casefold not available here (no Steam prefix in this library has it) - continuing without";
    BusyBuildingPrefix => "Proton is building the prefix (first run downloads the Steam Linux Runtime)";
    NotARealFolder { path: FullPath } => "not a real folder: {path}";
    Missing { path: FullPath } => "missing: {path}";
    PrefixFailed { code: String, log: Place } => "prefix creation FAILED (umu-run exit code {code}); log: {log}";
    PrefixCreated { version: String } => "prefix created - Proton {version}";
    UmuCodeAndLog { code: String, log: Place } => "(umu-run exit code {code}; log: {log})";
    PrefixCasefoldOk => "drive_c is case-insensitive, like a prefix made by Steam";
    PrefixCasefoldMissing { example: Place } => "drive_c (or users/steamuser) is NOT case-insensitive, but Steam's prefixes here are (e.g. {example})";
    DontStartUndo => "Don't start the game with it. Undo:";
    PrefixNoCasefoldHere => "drive_c is not case-insensitive - same as the other prefixes in this library";
    NextRestoreSaves => "Next: restore saves (dry run first), then start the game from Steam";

    // prefix casefold
    GiveAppIds => "give one or more App IDs, or --all. Nothing changed.";
    SkippingLibrary { library: Place } => "skipping library {library}: no prefix there has casefold (filesystem may not support it)";
    NoPrefixInLibrary { appid: u64 } => "{appid}: no prefix found in its Steam library - skipped";
    AppIdAndPlace { appid: u64, place: Place } => "{appid} · {place}";
    RebuildUmuPrefix { command: String } => "pfx is a symlink (umu-made prefix). Rebuild it with: {command}";
    NoDriveC => "no drive_c in this prefix";
    AlreadyCasefold => "already case-insensitive";
    NamesClash => "these names differ only in upper/lower case and would clash:";
    FilesSizeFree { files: u64, size: Bytes, free: Bytes } => "{files} files, {size} · free on this drive: {free}";
    NoSpaceForCopy => "not enough free space for the temporary copy (needs its size + 1 GiB)";
    WouldFix => "would fix (dry run)";
    CasefoldFixed { place: Place } => "fixed - old copy kept: {place}";
    FixedAndProblems { fixed: u64, problems: u64 } => "Fixed: {fixed}   Problems/skipped: {problems}";
    StartFixedGames => "Start each fixed game once and check its saves. Then free the space of the old copies with:";
    DryRunAddToFix { option: String, problems: u64 } => "Dry run only. Add {option} to fix. Problems/skipped: {problems}";
    CasefoldNotOnHere { error: String } => "could not turn casefold on for a new folder here ({error}). Nothing changed for this prefix.";
    BusyComparing => "comparing the copy with the original";
    FixInterruptedCopy { copy: FullPath } => "interrupted during copy. Original drive_c untouched; unfinished copy: {copy} (safe to delete)";
    FixCopyError { copy: FullPath } => "copy error. Original drive_c untouched; partial copy: {copy} (safe to delete)";
    FixInterruptedCompare { copy: FullPath } => "interrupted while comparing. Original drive_c untouched; copy: {copy} (safe to delete)";
    FixFileDiffers { file: String, copy: FullPath } => "the copy does not match the original ({file}). Original drive_c untouched; copy: {copy} (safe to delete)";
    FixListDiffers { copy: FullPath } => "the copy does not match the original (different files). Original drive_c untouched; copy: {copy} (safe to delete)";
    FixNotInherited { copy: FullPath } => "subfolders did not inherit casefold. Original drive_c untouched; copy: {copy} (safe to delete)";
    FixRenameFailed { error: String, copy: FullPath } => "could not rename drive_c ({error}). Original untouched; copy: {copy} (safe to delete)";
    FixSwapPutBack { error: String, copy: FullPath } => "could not move the new drive_c into place ({error}); original put back. Copy: {copy}";
    FixSwapFailed { error: String, problem: String, copy: FullPath } => "could not move the new drive_c into place ({error}); {problem}. Copy: {copy}";

    // which Proton
    ProtonGameSetting { tool: String } => "(game's Steam setting: {tool})";
    ProtonSteamDefault { tool: String } => "(Steam default setting: {tool})";
    ProtonOption => "(--proton)";
    ProtonGameSettingMissing { tool: String } => "game's Steam setting is '{tool}' but its folder was not found - use --proton DIR";
    ProtonSteamDefaultMissing { tool: String } => "Steam default setting is '{tool}' but its folder was not found - use --proton DIR";
    ProtonOptionWrong { folder: FullPath } => "--proton {folder}: no executable 'proton' there";
    ProtonUnknown => "no Proton forced for this game in Steam - check Properties > Compatibility and add --proton DIR";

    // restore: where a file goes
    UnsafePath => "unsafe path in the backup - not copied";
    InstallFolderDiffers => "install folder name differs";
    NoPrefixYet => "no prefix yet - start the game once in Steam, quit, run again";
    NotOnC => "not on C:, not in a Steam game folder and not in one of the game's usual save folders";
    PlaceGameFolder => "[game folder]";
    PlaceUserdata => "[Steam userdata]";
    PlaceUserFolder => "[prefix user folder]";
    PlaceC => "[prefix C:]";
    PlaceManifest { rule: String } => "[manifest {rule}]";
    PlaceMoved { rule: String } => "[manifest {rule}, on another drive in Windows]";

    // restore
    SteamRunningMaySync => "Steam is running and may sync or change save files while they are copied. Quit Steam fully (Steam menu > Exit), then run again. Nothing changed.";
    BusyReadingManifest => "Reading Ludusavi manifest";
    BusyLookingForSaves => "Looking for saves on the Windows drive";
    LabelWindowsUser => "Windows user";
    LabelManifest => "Manifest";
    LabelLibraries => "Libraries";
    LabelOptions => "Options";
    GamesAndSeconds { games: u64, seconds: String } => "({games} games, {seconds}s)";
    ModeApplyFiles => "APPLY - copying files";
    OptionSavesOnly => "saves only (settings files skipped)";
    OptionCreatePrefixes => "create missing prefixes";
    OptionCreatePrefixesWith { proton: Place } => "create missing prefixes (default Proton: {proton})";
    NoSavesOnDrive => "no saves found on the Windows drive";
    NoSavesOnDriveFor { game: String } => "no saves found on the drive: '{game}' (use the game name exactly as Ludusavi shows it)";
    TodoMappingUnreadable { game: String } => "{game}: mapping.yaml could not be read";
    OneFile => "1 file";
    Files { files: u64 } => "{files} files";
    StateNoAppId => "no Steam AppID in manifest";
    StateNotInstalled => "not installed on Linux";
    StatePrefixOk => "prefix OK";
    StateNoPrefix => "NO PREFIX YET";
    StateNoPrefixNeeded => "no prefix needed";
    StateLinuxVersion => "runs its Linux version";
    DifferentialBackups => "has differential backups; using the full backup only";
    TodoDifferential { game: String } => "{game}: newer differential backups were not used - check its save date, or make a full backup in Ludusavi";
    ZipBackup => "zip backups are not supported - make a backup in Ludusavi's simple format";
    UnsafeBackupName => "unsafe backup name in mapping.yaml - nothing copied for this game";
    TodoBackupUnusable { game: String } => "{game}: its backup could not be used (see above)";
    TodoNoAppId { game: String } => "{game}: no Steam AppID in manifest";
    TodoNotInstalled { game: String } => "{game}: not installed on Linux";
    CannotCreatePrefix => "cannot create prefix";
    WouldCreatePrefix { proton: Place } => "would create the prefix with {proton}";
    CreatingPrefix { proton: Place } => "creating the prefix with {proton}";
    PrefixNotCreated { code: String } => "prefix not created (exit code {code}) - nothing copied for this game";
    TodoPrefixFailed { game: String } => "{game}: prefix creation failed (see above)";
    TodoPrefixNotCreated { game: String } => "{game}: prefix not created";
    TodoStartOnce { game: String } => "{game}: start it once in Steam, quit, then run this again (or use --create-prefix)";
    NoSaveTags => "Ludusavi tags no file of this game as a save, so its 'settings' files may hold progress - copying them";
    SteamsOwnRecord => "Steam's own sync record - left to Steam";
    KindUnlocks => "(Ren'Py unlocks - always copied)";
    KindPossibleSave => "(tagged settings, but the game has no save-tagged files - copied as possible save)";
    KindUnknown => "(type unknown - not in the manifest)";
    SettingsFile => "settings file (--saves-only)";
    LogFile => "log file (--saves-only)";
    ForWindowsVersion => "for the Windows version, but Steam runs the Linux version";
    MissingInBackup { file: FullPath } => "missing in backup: {file}";
    SamePlaceTaken => "other files here belong in the same place and differ - none of them is copied";
    TodoNoPlace { game: String, files: u64 } => "{game}: {files} file(s) left out, Nisse can't tell where they belong on Linux (see above). They are still in the backup";
    TodoLinuxVersion { game: String, files: u64 } => "{game}: {files} file(s) left out. Steam runs its Linux version, which keeps its saves somewhere else. To use them, choose a Proton version in the game's Properties > Compatibility in Steam, then run this again";
    TodoSamePlace { game: String } => "{game}: several different files belong in the same place; none of them was copied (see above)";
    CopyFileTo { file: String, place: FullPath } => "{file}  → {place}";
    OldFileKept => "old file kept as .before-ludusavi";
    OneIdentical => "1 file already identical";
    Identical { files: u64 } => "{files} files already identical";
    ColumnCopied => "Copied";
    ColumnWouldCopy => "Would copy";
    ColumnIdentical => "Identical";
    ColumnOldKept => "Old kept";
    ColumnSkipped => "Skipped";
    ColumnSettingsSkipped => "Settings, logs skipped";
    ColumnSteamRecords => "Steam records";
    RestoreInterrupted => "interrupted - stopped after the last file shown above";
    HeadingToDo => "To do";
    HeadingRegistry => "Registry saves";
    RegistryHowTo => "Import by hand after the game has started once. They can hold PROGRESS (Unity games keep progress in the registry):";
    RegistryOldFormat { game: String, file: FullPath } => "{game}: {file} is the old YAML format; re-run the backup with Ludusavi 0.31+";
    CouldNotWriteFor { game: String, file: FullPath, error: String } => "{game}: could not write {file}: {error}";
    RegistryPutThereByApply => "(file is put there by --apply)";
    HeadingBeforeDelete => "Before you delete anything";
    KeepBackup => "Keep your Ludusavi backup until you've started each game once and seen its saves.";
    KeepDrive => "Keep your Windows drive as it is until you've started each game once and seen its saves.";
    CloudLocalHint => "If Steam asks which save to keep: \"Local\" is the one just restored. Compare both first - a newer date can hold less progress.";
    AddToCopy { option: String } => "add {option} to copy these files";
    FolderWithThisName => "there is a folder with this name";
    NoParentFolder => "no parent folder";
    CopyDiffersFromBackup => "the copy does not match the backup";
    KeepingOldFile => "keeping the old file";
    OldFileNow { error: String, place: FullPath, problem: String } => "{error}; the old file is now {place} ({problem})";
    OldFilePutBack { error: String } => "{error}; the old file was put back";

    // history
    RunLogChangeSkipped => "one change could not be noted in the run log (its path isn't text), so it can't be undone later; the others can";
    RunLogNotWritten => "the run log could not be written, so this run can't be undone later";
    ColumnRun => "Run";
    ColumnTime => "Time";
    ColumnCommand => "Command";
    ColumnChanges => "Changes";
    ColumnResult => "Result";
    HistoryEmpty => "nothing yet - runs that change something are listed here";
    HistoryNoSuchRun { run: String } => "no run '{run}' in the history";
    HistorySaves { saves: u64, kept: u64 } => "{saves} save(s), {kept} replaced";
    HistoryPrefixes { prefixes: u64 } => "{prefixes} prefix(es) created";
    HistoryCasefold { prefixes: u64 } => "{prefixes} prefix(es) made case-insensitive";
    HistoryGames { games: u64 } => "{games} game(s) copied";
    HistoryFailedPrefixes { folders: u64 } => "{folders} folder(s) left from failed prefix creation";
    HistoryUnknown { changes: u64 } => "{changes} change(s) by a newer Nisse";
    HistoryDone => "done";
    HistoryInterrupted => "interrupted";
    HistoryProblems => "with problems";
    HistoryNotFinished => "not finished";
    HistoryNewerNisse => "made by a newer Nisse";
    HistorySave { game: String, file: FullPath } => "{game}: save restored to {file}";
    HistoryPrefix { game: String, place: FullPath } => "{game}: prefix created at {place}";
    HistoryPrefixFailed { place: FullPath } => "creating a prefix at {place} failed; the half-made one was moved";
    HistoryLeftAside { place: FullPath } => "the old folder could not be put back at {place}";
    HistoryFixed { game: String, place: FullPath } => "{game}: made case-insensitive: {place}";
    HistoryGame { game: String, place: FullPath } => "{game}: copied to {place}";
    HistoryKeptAt { place: FullPath } => "kept: {place}";
    HistoryDamaged { lines: u64 } => "{lines} line(s) of this log could not be read (e.g. after a power cut)";

    HistoryUndone { saves: u64 } => "{saves} save(s) undone";
    HistoryFoldersUndone { folders: u64 } => "{folders} folder(s) put back";
    HistoryFolderUndo { game: String, place: FullPath } => "{game}: the older folder was put back at {place}";
    HistoryUndo { game: String, file: FullPath } => "{game}: restore undone for {file}";

    // undo
    UndoFile { game: String, file: FullPath } => "{game}: {file}";
    UndoLogOdd => "the log entry doesn't fit together - left alone";
    UndoKeptMissing => "the kept older file is missing - left alone";
    UndoNoFingerprint => "can't tell whether it changed since - left alone";
    UndoChanged => "changed since the restore (e.g. played) - left alone";
    UndoUnreadable { error: String } => "could not be read ({error}) - left alone";
    UndoNotSetAside { error: String } => "could not be set aside ({error}); nothing changed";
    UndoNotMovedBack { error: String } => "the older one could not be moved back ({error}); nothing changed";
    UndoHalfDone { error: String, place: FullPath, problem: String } => "the older one could not be moved back ({error}); the newer one is now {place} ({problem})";
    UndoNewerNisse => "this run was made by a newer Nisse. Nothing changed.";
    UndoAlready => "already undone";
    UndoNothingThere => "already gone";
    UndoSwap => "the older file goes back, the restored one is set aside";
    UndoSetAside => "there was no file before; the restored one is set aside";
    UndoMoveBack => "the restored file is gone; the older file goes back";
    UndoOthers { changes: u64 } => "{changes} other change(s) of this run (e.g. prefixes, copied games) are not undone";
    UndoFolderSwap => "the older folder goes back, the newer one is set aside with everything in it";
    UndoFolderMoveBack => "the folder is gone; the older one goes back";
    UndoFolderWasNew => "there was no folder before - left alone";
    UndoFolderNewerFirst { run: String } => "a later run changed this folder again - undo that one first: {run}";
    UndoFolderOdd => "it isn't a plain folder any more - left alone";
    UndoNoFolders => "This run changed nothing that can be undone.";
    UndoNoSaves => "This run restored no saves. Nothing to undo.";
    UndoSummary { done: u64, left: u64 } => "Undone: {done}   Left alone: {left}";
    UndoWould { done: u64, left: u64 } => "Dry run only. Would undo: {done}   Left alone: {left}";
    UndoAddApply { option: String } => "add {option} to undo";

    ManifestGameUnreadable { game: String, file: FullPath, error: String } => "{game} is left out: its part of the Ludusavi manifest {file} can't be read ({error})";
    ManifestNotUpdated => "the game save database could not be downloaded (offline?); the one there is stays";

    // Nisse's own copy of umu-launcher
    UmuNotDownloaded => "umu-launcher could not be downloaded (offline?). Nothing changed.";
    UmuChecksumWrong => "the downloaded umu-launcher doesn't match the checksum GitHub lists for it, so it wasn't used. Nothing changed.";
    UmuNotInDownload => "the downloaded umu-launcher file has no umu-run in it, so it wasn't used. Nothing changed.";
    UmuNeedsPython => "umu-launcher needs Python 3, which isn't installed. Install python3 with your package manager.";
    UmuNotSaved { error: String } => "umu-launcher could not be saved: {error}. Nothing changed.";

    // safety copies
    CopyTrashed { place: FullPath } => "moved to the Trash: {place}";
    CopyNotOne => "isn't a safety copy (any more) - left alone";
    CopyOnlyOne => "may be the only copy - left alone";
    TrashFailed { error: String } => "could not be moved to the Trash ({error}); it is where it was";
    TrashNotUsable { folder: FullPath } => "the Trash can't be used for it ({folder}); it is where it was";
    TrashOtherDrive => "it is a drive of its own; left alone";
    HistoryTrashedCount { copies: u64 } => "{copies} safety copy/copies moved to the Trash";
    HistoryTrashed { game: String, place: FullPath } => "{game}: moved to the Trash: {place}";

    // saves on a Windows drive
    WindowsNoUsersFolder { folder: FullPath } => "no readable Users folder in {folder} - give the folder where the Windows drive (C:) is mounted";
    WindowsNoSuchUser { user: String, found: String } => "no Windows user '{user}' there (found: {found})";
    WindowsNoUser { folder: FullPath } => "no Windows user folder in {folder}";
    WindowsSeveralUsers { users: String } => "several Windows users there, choose one with --user: {users}";
    PathUnknownGame { game: String } => "--path: no game '{game}' in the Ludusavi manifest";
    PathNotOnDrive { path: String } => "--path: '{path}' is not a path on the Windows drive, like C:/Users/NAME/...";
    PathNothingThere { path: FullPath } => "--path: nothing at {path}";
    PathLeadsOff { path: FullPath } => "--path: {path} leads off the drive";

    // migrate
    LinkOrSpecialFile { path: FullPath } => "{path} is a link or special file";
    BusyChecking => "checking";
    BusyCopying => "copying";
    BusyReadingGames => "Reading the games' folders";
    FilesDontMatch { count: u64, example: FullPath } => "{count} file(s) or folder(s) don't match, e.g. {example} - not added to Steam; run it again to copy them again";
    NotASteamLibrary { folder: FullPath, libraries: String } => "{folder} is not one of Steam's libraries ({libraries})";
    ChooseLibrary { libraries: String } => "choose the library to copy to with --to: {libraries}";
    DriveAndLibrarySame => "the drive and the Steam library to copy to are in the same place. Nothing changed.";
    NoLibraryOnDrive { folder: FullPath } => "no Steam library found on {folder}";
    ModeApplyGames => "APPLY - copying games";
    GameNotOnDrive { appid: u64 } => "{appid}: not on the Windows drive";
    GameAlreadyOnLinux { game: String, appid: u64 } => "{game} ({appid}): already on Linux";
    GameFolderNotOnDrive { game: String, appid: u64 } => "{game} ({appid}): its folder is not on the Windows drive";
    GameFolderEmpty { game: String, appid: u64 } => "{game} ({appid}): its folder is empty";
    GameLabel { game: String, appid: u64 } => "{game} ({appid})";
    GameFolderNameTaken { game: String, appid: u64 } => "{game} ({appid}): another game above has a folder of the same name with its own files - not copied";
    NothingToCopy => "Nothing to copy.";
    ToCopyAndFree { size: Bytes, free: Bytes } => "to copy: {size} · free: {free}";
    NotEnoughSpace { needed: Bytes, free: Bytes } => "not enough space: needs {needed} plus 1G to spare, but {free} is free. Choose fewer games or another library. Nothing copied.";
    GameFilesAndSize { appid: u64, files: u64, size: Bytes } => "{appid} · {files} file(s), {size}";
    WindowsUpdatePending => "Windows Steam had not finished installing or updating it - expect a download in Steam";
    WouldAddShared => "shares its folder with a game above; would be added to Steam";
    WouldContinue => "would continue the unfinished copy";
    WouldCompareAndAdd => "its folder is already here; would be compared and added to Steam";
    WouldCopyGame => "would be copied";
    SharedFolderNotCopied => "its folder (shared with a game above) was not copied";
    FolderHereDiffers { folder: FullPath, example: FullPath } => "{folder} is already here and differs (e.g. {example}) - nothing changed; move it away first";
    PuttingCopyInPlace => "putting the copy in place";
    GameFolderMissing => "its folder is missing";
    GameCopied => "copied, all files match, added to Steam";
    DryRunAddToCopy { option: String } => "Dry run only. Add {option} to copy.";
    CopiedAndProblems { copied: u64, problems: u64 } => "Copied: {copied}   Problems: {problems}";
    VerifyEachGame => "Start Steam, then let it check each game once (Verify integrity):";
    KeepWindowsCopy => "Keep the Windows copy until each game has started once here.";
    ProtonWouldBeChosen { tool: String } => "has a Linux version: Steam would be set to run this Windows version with {tool} (no download)";
    ProtonChosenBefore { tool: String } => "has a Linux version; Steam is already set to run it with {tool}";
    LinuxVersionChosen { size: Bytes } => "Linux version chosen: Steam downloads it when the game first starts (at most {size}; files that are the same are reused). Its saves may be in another place there.";
    LinuxVersionChosenNoSize => "Linux version chosen: Steam downloads it when the game first starts. Its saves may be in another place there.";
    LinuxVersionChosenSamePackage => "Linux version chosen: one package for all systems, nothing to download. Its saves may be in another place there.";
    NoProtonInstalled => "has a Linux version, but no Proton is installed: Steam will download and run its Linux version. To keep the Windows version, install Proton Experimental in Steam first.";
    SteamAppDataUnreadable => "Steam's app data (appcache/appinfo) could not be read, so games with a Linux version can't be told apart";
    LinuxVersionUnknown => "Steam's data on this game could not be read. If it has a Linux version, Steam will switch to that one. To keep the Windows version, choose Proton in its Properties > Compatibility in Steam before updating or starting it.";
    ProtonChosen { tool: String, games: u64, kept: Place } => "Steam set to run {games} game(s) with {tool}, like on Windows (Steam's settings as they were: {kept})";
    ProtonNotChosen => "Proton could not be chosen for these games, so Steam would switch them to their Linux version. Before starting one, choose Proton in its Properties > Compatibility:";
    SteamConfigUnknown { file: FullPath } => "{file} could not be read as Steam's settings; not changed";
    SteamConfigNotWritten { file: FullPath, error: String } => "{file} could not be written ({error}); not changed";
    HistoryToolChosen { game: String, tool: String } => "{game}: Steam set to run it with {tool}";
    MigrateStopped => "stopped safely. Finished games are done; run the same command again to continue";
    ColumnSize => "Size";
    ColumnState => "State";
    StateOnLinux => "already on Linux";
    StateFolderMissing => "folder is missing";
    StateUnfinished => "copy not finished";
    StateNotInSteam => "folder here, not in Steam";
    StateUpdatePending => "can be copied (update pending)";
    StateCanCopy => "can be copied";
    NoGames => "no games";
    CopyWith => "Copy with:";

    // cloud-check
    LabelComparedWith => "Compared with";
    CloudListFromLastSync => "Steam's list from its last sync on this PC";
    CloudSeveralAccounts { accounts: u64 } => "{accounts} Steam accounts on this PC - a file counts as the same if any of them has it";
    CloudNoList => "Steam has no list of cloud files for this game here (not synced yet, or no Steam Cloud)";
    CloudSourceMissing { file: String } => "{file}  missing or unsafe in the backup";
    FileError { file: String, error: String } => "{file}: {error}";
    CloudDiffers { file: String } => "{file}  differs";
    CloudNotListed { file: String } => "{file}  not in Steam's list";
    CloudNotComparable { file: String } => "{file}  in Steam's list, but not comparable";
    CloudAllSame { files: u64 } => "all {files} file(s) match Steam's list - a restore is probably not needed (you still can)";
    CloudSummary { same: u64, different: u64, not_listed: u64, unknown: u64 } => "{same} same, {different} different, {not_listed} not listed, {unknown} not comparable";
    CloudSyncFirst => "let Steam sync this game first (button next to Play), then compare again:";

    // doctor
    LabelSteamRunning => "Steam running";
    UmuNotFound => "not found (needed for prefix create)";
    ToolsFound => "found";
    CasefoldToolMissing { tool: String } => "{tool} not found (package e2fsprogs, needed for casefold)";
    CasefoldToolsMissing => "chattr and lsattr not found (package e2fsprogs, needed for casefold)";
    CompatdataUnreadable { error: String } => "could not read steamapps/compatdata: {error}";
    LibraryCasefoldUnknown => "casefold unknown (lsattr not found)";
    LibraryCasefoldSupported => "casefold supported";
    LibraryNoCasefold => "no prefix here has casefold";
    NoPrefixes => "no prefixes";
    LibraryMissing => "Steam lists this library, but it has no steamapps folder (drive not mounted?)";
    ColumnAppId => "AppID";
    ColumnGame => "Game";
    ColumnProton => "Proton";
    ColumnCasefold => "Casefold";
    ColumnNotes => "Notes";
    NotUsedGameElsewhere { library: Place } => "not used: the game is in {library}";
    PfxSymlinkUmu => "pfx is a symlink (umu-made)";
    PfxSymlinkElsewhere => "pfx is a symlink to another place";
    SavesWithoutCasefold => "users/steamuser (saves) has no casefold";
    DriveCMissingCopyLeft => "drive_c is missing, a copy is left (see below)";
    GameFolderMissingCopyLeft => "the Windows folder is missing, a kept copy is left";
    OldCopyLeft => "old copy left (see below)";
    NoName => "(no name)";
    NoAppId => "(no App ID)";
    MaybeNonSteam => "(non-Steam game?)";
    NotInstalled => "(not installed)";
    VersionNotRecorded => "not recorded";
    CasefoldYes => "yes";
    CasefoldPartly => "partly";
    CasefoldNo => "no";
    NoPrefix => "no prefix";
    CasefoldUnknown => "?";
    LeftoversOnlyCopy { folders: u64 } => "{folders} folder(s) may be the ONLY copy: the original is missing. Don't delete before checking:";
    LeftoversPutBack => "To put back the newest one of each (quit Steam first):";
    LeftoversSafetyCopies { copies: u64 } => "{copies} safety copy/copies from earlier fixes. Delete each one after its game is confirmed working:";
    LeftoversUnneeded { copies: u64 } => "{copies} failed attempt(s) or unfinished copy/copies, safe to delete:";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique() {
        let mut ids: Vec<&str> = Msg::ALL.iter().map(|(id, _)| *id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), Msg::ALL.len());
    }

    #[test]
    fn english_and_template_agree() {
        let m = Msg::CloudSummary {
            same: 1,
            different: 2,
            not_listed: 3,
            unknown: 4,
        };
        let english = Msg::ALL.iter().find(|(id, _)| *id == m.id()).unwrap().1;
        assert_eq!(m.english(), english);
        assert_eq!(m.render(english), m.to_string());
        // another word order, and a name that doesn't exist
        assert_eq!(m.render("{unknown}/{same} {nope} {"), "4/1 {nope} {");
        let p = Msg::NotUsedGameElsewhere {
            library: Place("/lib".into()),
        };
        assert_eq!(p.render("[{library}]"), "[/lib]");
        // a value that looks like a hole is not replaced again
        let g = Msg::NotInBackup {
            game: "{game}".into(),
        };
        assert_eq!(g.render("<{game}>"), "<{game}>");
    }

    #[test]
    fn test_language_keeps_the_holes() {
        let t = test_language("no {file} here");
        assert_eq!(t, "[ñø {file} héré~~~~]");
    }
}
