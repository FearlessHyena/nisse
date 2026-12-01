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
    Place(Place),
    FullPath(FullPath),
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Value::Text(s) => f.write_str(s),
            Value::Number(n) => n.fmt(f),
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
                Some((_, v)) => out.push_str(&v.to_string()),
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
