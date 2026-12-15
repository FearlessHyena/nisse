//! Activity: every run Nisse logged, by day, with what each did to which game and what can be undone.

use crate::{App, Data, RunDay, RunGame, RunItem, Tone, covers, initials, model, settings};
use nisse_core::runlog;
use slint::{ComponentHandle, SharedString};
use std::cell::RefCell;

/// Texts that come from Rust (found by tests/translations.rs).
mod text {
    use nisse_core::runlog;

    /// What a run did, in plain words.
    pub fn command(c: &str) -> &str {
        match c {
            "restore" => "Restored saves",
            "restore-drive" => "Restored saves from a Windows drive",
            "migrate" => "Migrated games",
            "clean up" => "Moved safety copies to the Trash",
            "undo" => "Undid a change",
            "prefix create" => "Prepared a game",
            "prefix casefold" => "Turned on Windows-style file names",
            other => other,
        }
    }

    /// An undo, by what it undid (%0: when that ran).
    pub fn undid(c: &str) -> &'static str {
        match c {
            "restore" => "Undid restored saves from %0",
            "restore-drive" => "Undid restored saves from %0",
            "prefix create" => "Undid a prepared game from %0",
            "prefix casefold" => "Undid Windows-style file names from %0",
            _ => "Undid a change from %0",
        }
    }

    /// How a run ended.
    pub fn outcome(o: runlog::Outcome) -> &'static str {
        match o {
            runlog::Outcome::Done => "Done",
            runlog::Outcome::Interrupted => "Stopped",
            runlog::Outcome::Problems => "With problems",
            runlog::Outcome::NotFinished => "Not finished",
            runlog::Outcome::Newer => "Made by a newer Nisse",
        }
    }

    /// Activity's day headings.
    pub const TODAY: &str = "Today";
    pub const YESTERDAY: &str = "Yesterday";
    pub const DAYS: [&str; 7] = [
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
    ];
    pub const MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
}

/// What a run did, in plain words (Activity's titles; the game page's history too).
pub(crate) use text::command;

thread_local! {
    /// Each run's games, for Activity's small posters (see Loaded::run_games).
    static RUN_GAMES: RefCell<RunGames> = RefCell::default();
    /// Installed games' sizes (see Loaded::sizes).
    static SIZES: RefCell<std::collections::HashMap<u64, u64>> = RefCell::default();
    /// All runs; the filter of Activity shows some of them.
    static RUNS: RefCell<Vec<RunItem>> = const { RefCell::new(Vec::new()) };
    /// Activity's days shown in full (the rest fold after two rows).
    static OPEN_DAYS: RefCell<std::collections::HashSet<SharedString>> = RefCell::default();
}

/// A run's entry without the texts made from its counts and games (`with_texts` adds them on the window's
/// thread, the only one where texts are translated), and those counts.
pub(crate) type LoadedRuns = Vec<(RunItem, runlog::Counts)>;

/// Each run as Activity shows it, and each run's games (by run id), from the run log. Away from the window:
/// what can still be undone is looked up in the files.
pub(crate) fn load(
    runs: &Result<Vec<runlog::Run>, String>,
) -> (RunGames, Result<LoadedRuns, String>) {
    let run_games = runs.as_ref().map_or_else(
        |_| Default::default(),
        |runs| {
            let undone = nisse_core::undo::Undone::new(runs);
            let undos = undos(runs);
            let games = |r: &runlog::Run| {
                let mut games = run_games(r);
                let gone = undos.get(r.id.as_str());
                for g in &mut games {
                    g.undone =
                        gone.is_some_and(|u| g.name.as_ref().is_some_and(|n| u.games.contains(n)));
                    g.can_undo = g.appid.is_some() && can_undo(&undone, r, g.appid);
                }
                (r.id.clone(), games)
            };
            runs.iter().map(games).collect()
        },
    );
    let items = runs.as_ref().map_err(Clone::clone).map(|runs| {
        let undone = nisse_core::undo::Undone::new(runs);
        let undos = undos(runs);
        runs.iter()
            .map(|r| {
                (
                    run_item(&undone, &undos, runs, r),
                    runlog::counts(&r.changes),
                )
            })
            .collect()
    });
    (run_games, items)
}

/// On the window's thread: the entries with what each run did and to which games, in the window's language.
pub(crate) fn with_texts(runs: LoadedRuns, games: &RunGames) -> Vec<RunItem> {
    let item = |(item, counts): (RunItem, runlog::Counts)| {
        let games = games.get(item.id.as_str()).map_or(&[][..], Vec::as_slice);
        let names: Vec<String> = games.iter().map(GameDid::shown_name).collect();
        // the first two by name, so that the card is known at a glance: "Hades, Celeste +3"
        let rest = names.len().saturating_sub(2);
        let first = names.iter().take(2).cloned().collect::<Vec<_>>().join(", ");
        let lines = games
            .iter()
            .zip(&names)
            .map(|(g, name)| format!("{name} · {}", g.did()));
        RunItem {
            detail: run_detail(&counts).into(),
            names: if rest > 0 {
                format!("{first} +{rest}")
            } else {
                first
            }
            .into(),
            games: lines.collect::<Vec<_>>().join("\n").into(),
            ..item
        }
    };
    runs.into_iter().map(item).collect()
}

/// Show what was loaded: the runs, their games and the installed games' sizes (for the posters' tips).
pub(crate) fn show(
    app: &App,
    runs: Vec<RunItem>,
    run_games: RunGames,
    sizes: std::collections::HashMap<u64, u64>,
) {
    RUNS.set(runs);
    RUN_GAMES.set(run_games);
    SIZES.set(sizes);
    show_runs(app);
}

pub(crate) fn connect(app: &App) {
    // Activity: the games of one run, as small posters with what was done to each
    app.global::<Data>().on_run_games(|id| {
        let games = RUN_GAMES.with_borrow(|all| all.get(id.as_str()).cloned().unwrap_or_default());
        let item = |g: GameDid| {
            // Steam's own note of its size; no folder is read for it
            let size = g.appid.map(|id| SIZES.with_borrow(|s| s.get(&id).copied()));
            let size = match size {
                Some(Some(0)) | None => String::new(),
                Some(Some(bytes)) => {
                    crate::tf("%0 on the drive", &[&nisse_core::util::human(bytes)])
                }
                Some(None) => crate::t("Not installed now"),
            };
            let name = g.shown_name();
            RunGame {
                appid: g.appid.map(|id| id.to_string()).unwrap_or_default().into(),
                initials: initials(&name),
                has_cover: g.appid.is_some_and(covers::has),
                name: name.into(),
                did: g.did().into(),
                size: size.into(),
                can_undo: g.can_undo,
                undone: g.undone,
            }
        };
        model(games.into_iter().map(item).collect())
    });
    let weak = app.as_weak();
    app.global::<Data>().on_expand_day(move |key| {
        OPEN_DAYS.with_borrow_mut(|open| {
            if !open.remove(&key) {
                open.insert(key);
            }
        });
        if let Some(app) = weak.upgrade() {
            show_runs(&app);
        }
    });
    app.global::<Data>()
        .set_run_grid(settings::flag(&crate::grid_key("activity")).unwrap_or(true));
    let weak = app.as_weak();
    app.global::<Data>().on_refilter_runs(move || {
        if let Some(app) = weak.upgrade() {
            show_runs(&app);
        }
    });
}

/// For the filters: migrate, restore or fix.
fn kind(command: &str) -> (&'static str, &'static str) {
    match command {
        "migrate" => ("migrate", "M"),
        "restore" | "restore-drive" => ("restore", "R"),
        "clean up" => ("fix", "C"),
        "undo" => ("fix", "U"),
        _ => ("fix", "F"),
    }
}

fn run_item(
    undone: &nisse_core::undo::Undone,
    undos: &Undos,
    runs: &[runlog::Run],
    r: &runlog::Run,
) -> RunItem {
    let (kind, letter) = kind(&r.header.command);
    let done = r.end.as_ref().is_some_and(|e| e.exit_code == 0);
    let games = run_games(r);
    // an undo says what it undid: "Undid restored saves from 6 Dec"
    let target = (r.header.command == "undo")
        .then(|| undid(r))
        .flatten()
        .and_then(|id| runs.iter().find(|t| t.id == id));
    let (title, title_of) = match target {
        // its day; made into words on the window's thread
        Some(t) => (text::undid(&t.header.command), day_of(&t.header.started)),
        None => (text::command(&r.header.command), String::new()),
    };
    // undone by a later undo: all of it, or some of its games
    let gone = undos.get(r.id.as_str());
    let undone_games = gone.map_or(0, |u| u.games.len());
    let undoable = games
        .iter()
        .filter(|g| g.undoable)
        .count()
        .max(undone_games);
    let can = can_undo(undone, r, None);
    RunItem {
        // English: shown_run translates them
        title: title.into(),
        title_of: title_of.into(),
        result: text::outcome(runlog::outcome(r)).into(),
        tone: if done { Tone::Good } else { Tone::Warning },
        tip: SharedString::new(),
        when: runlog::short_time(&r.header.started).into(),
        day: day_of(&r.header.started).into(),
        id: r.id.as_str().into(),
        can_undo: can,
        // all games undone, but a game can have saves left that weren't undone: then it is only partly
        undone: undone_games as i32,
        undoable: if can {
            undoable as i32
        } else {
            undone_games as i32
        },
        undone_when: gone.map(|u| u.when.clone()).unwrap_or_default().into(),
        kind: kind.into(),
        letter: letter.into(),
        count: games.len() as i32,
        // with_texts: detail, names, games
        ..RunItem::default()
    }
}

/// The local day a run started on ("2026-12-08"), for Activity's day headings.
fn day_of(started: &str) -> String {
    nisse_core::util::log_day(started).unwrap_or_default()
}

/// The run an undo put things back for.
fn undid(r: &runlog::Run) -> Option<&str> {
    r.changes.iter().find_map(|c| match c {
        runlog::Change::SaveUndone { run, .. } | runlog::Change::FolderUndone { run, .. } => {
            Some(run.as_str())
        }
        _ => None,
    })
}

/// What later undos put back of a run: which games, and when last.
#[derive(Default)]
struct UndoneBy {
    games: std::collections::BTreeSet<String>,
    when: String,
}

/// By the id of the run that was undone.
type Undos = std::collections::HashMap<String, UndoneBy>;

fn undos(runs: &[runlog::Run]) -> Undos {
    let mut out = Undos::new();
    // oldest first, so that the newest undo's time is the one kept
    let mut runs: Vec<&runlog::Run> = runs.iter().collect();
    runs.sort_by(|a, b| a.header.started.cmp(&b.header.started));
    for r in runs {
        for c in &r.changes {
            let (run, game) = match c {
                runlog::Change::SaveUndone { run, game, .. }
                | runlog::Change::FolderUndone { run, game, .. } => (run, game),
                _ => continue,
            };
            let u = out.entry(run.clone()).or_default();
            u.games.insert(game.clone());
            u.when = runlog::short_time(&r.header.started);
        }
    }
    out
}

/// Each run's games, by run id.
pub(crate) type RunGames = std::collections::HashMap<String, Vec<GameDid>>;

/// One game of a run and what was done to it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct GameDid {
    appid: Option<u64>,
    /// Empty: a safety copy of no known game. None: only its App ID is known.
    name: Option<String>,
    counts: runlog::Counts,
    /// It has changes an undo could put back (saves; Windows folders of a run about them).
    undoable: bool,
    /// Some of it can still be undone, on its own.
    can_undo: bool,
    /// A later undo put some of it back.
    undone: bool,
}

impl GameDid {
    /// Its name in the window's language where it has none of its own.
    fn shown_name(&self) -> String {
        match &self.name {
            None => crate::tf("Steam App %0", &[&self.appid.unwrap_or_default()]),
            Some(n) if n.is_empty() => crate::t("Safety copy"),
            Some(n) => n.clone(),
        }
    }

    /// "copied · 3 saves restored"
    fn did(&self) -> String {
        // one game: "copied" says it better than "1 game copied"
        let copied = (self.counts.games > 0).then(|| crate::t("copied"));
        let rest = run_detail(&runlog::Counts {
            games: 0,
            ..self.counts
        });
        let parts: Vec<String> = copied
            .into_iter()
            .chain([rest])
            .filter(|p| !p.is_empty())
            .collect();
        parts.join(" · ")
    }
}

/// Each game of a run, in the order the run first touched it.
fn run_games(r: &runlog::Run) -> Vec<GameDid> {
    use runlog::Change as C;
    let mut games: Vec<(Option<String>, runlog::Counts, Option<u64>)> = Vec::new();
    for c in &r.changes {
        let name = match c {
            C::SaveCopied { game, .. }
            | C::PrefixCreated { game, .. }
            | C::CasefoldFixed { game, .. }
            | C::GameCopied { game, .. }
            | C::ToolChosen { game, .. }
            | C::SaveUndone { game, .. }
            | C::FolderUndone { game, .. }
            | C::Trashed { game, .. } => Some(game.clone()),
            // only its App ID is known
            C::PrefixFailed { .. } | C::LeftAside { .. } => None,
            _ => continue,
        };
        let i = games
            .iter()
            .position(|(n, _, appid)| *n == name && (name.is_some() || *appid == c.appid()))
            .unwrap_or_else(|| {
                games.push((name, runlog::Counts::default(), c.appid()));
                games.len() - 1
            });
        let n = &mut games[i].1;
        match c {
            C::SaveCopied { kept, .. } => {
                n.saves += 1;
                n.kept += u64::from(kept.is_some());
            }
            C::PrefixCreated { .. } => n.prefixes += 1,
            C::CasefoldFixed { .. } => n.casefold += 1,
            C::GameCopied { .. } => n.games += 1,
            // part of copying the game
            C::ToolChosen { .. } => {}
            C::SaveUndone { .. } => n.undone += 1,
            C::FolderUndone { .. } => n.folders += 1,
            C::Trashed { .. } => n.trashed += 1,
            _ => n.failed += 1,
        }
    }
    let line = |(name, c, appid): &(Option<String>, runlog::Counts, Option<u64>)| {
        let undoable = c.saves > 0 || undoes_folders(r) && c.prefixes + c.casefold > 0;
        GameDid {
            appid: *appid,
            name: name.clone(),
            counts: *c,
            undoable,
            can_undo: false,
            undone: false,
        }
    };
    games.iter().map(line).collect()
}

/// Windows folders are put back only for a run that was about them (a restore that prepared a game first
/// keeps the prepared folder).
pub(crate) fn undoes_folders(r: &runlog::Run) -> bool {
    r.header.command.starts_with("prefix ")
}

pub(crate) fn can_undo(
    undone: &nisse_core::undo::Undone,
    r: &runlog::Run,
    only: Option<u64>,
) -> bool {
    !r.is_newer()
        && (nisse_core::undo::open_saves(undone, r, only) > 0
            || undoes_folders(r) && nisse_core::undo::open_folders(undone, r, only) > 0)
}

/// What a run changed, in sentences ("2 saves restored · 1 older save kept").
pub(crate) fn run_detail(c: &runlog::Counts) -> String {
    let mut parts = Vec::new();
    let mut add = |n: u64, text: String| {
        if n > 0 {
            parts.push(text);
        }
    };
    add(
        c.saves,
        crate::plural(c.saves, "%0 save restored", "%0 saves restored"),
    );
    add(
        c.kept,
        crate::plural(c.kept, "%0 older save kept", "%0 older saves kept"),
    );
    add(
        c.prefixes,
        crate::plural(
            c.prefixes,
            "%0 Windows folder made",
            "%0 Windows folders made",
        ),
    );
    add(
        c.casefold,
        crate::plural(
            c.casefold,
            "%0 folder got Windows-style file names",
            "%0 folders got Windows-style file names",
        ),
    );
    add(
        c.games,
        crate::plural(c.games, "%0 game copied", "%0 games copied"),
    );
    add(
        c.failed,
        crate::plural(c.failed, "%0 folder set aside", "%0 folders set aside"),
    );
    add(
        c.undone,
        crate::plural(c.undone, "%0 save undone", "%0 saves undone"),
    );
    add(
        c.folders,
        crate::plural(c.folders, "%0 folder put back", "%0 folders put back"),
    );
    add(
        c.trashed,
        crate::plural(
            c.trashed,
            "%0 safety copy moved to the Trash",
            "%0 safety copies moved to the Trash",
        ),
    );
    add(
        c.unknown,
        crate::plural(
            c.unknown,
            "%0 change by a newer Nisse",
            "%0 changes by a newer Nisse",
        ),
    );
    parts.join(" · ")
}

/// How a run ended, in the window's language.
pub(crate) fn run_result(r: &runlog::Run) -> String {
    crate::t(text::outcome(runlog::outcome(r)))
}

fn show_runs(app: &App) {
    let data = app.global::<Data>();
    let filter = data.get_run_filter();
    let search = data.get_run_search();
    let shown: Vec<RunItem> = RUNS.with_borrow(|runs| {
        let found = |r: &RunItem| {
            [&r.title, &r.detail, &r.games]
                .iter()
                .any(|t| crate::filter::name_matches(t, &search))
        };
        let wanted = |r: &&RunItem| (filter == "all" || r.kind == filter) && found(r);
        runs.iter().filter(wanted).cloned().map(shown_run).collect()
    });
    let open = OPEN_DAYS.with_borrow(Clone::clone);
    let mut days: Vec<RunDay> = Vec::new();
    for (key, runs) in shown
        .chunk_by(|a, b| a.day == b.day)
        .map(|d| (d[0].day.clone(), d))
    {
        let games: i32 = runs.iter().map(|r| r.count).sum();
        let runs_n = crate::plural(runs.len() as u64, "%0 change", "%0 changes");
        let counts = if games > 0 {
            format!(
                "{runs_n} · {}",
                crate::plural(games as u64, "%0 game", "%0 games")
            )
        } else {
            runs_n
        };
        days.push(RunDay {
            heading: day_heading(&key).into(),
            counts: counts.into(),
            expanded: open.contains(key.as_str()),
            key,
            runs: model(runs.to_vec()),
        });
    }
    data.set_run_days(model(days));
    data.set_runs(model(shown));
}

/// An entry as Activity shows it: its title in the window's language, and what became of it since.
fn shown_run(r: RunItem) -> RunItem {
    let title = if r.title_of.is_empty() {
        crate::t(&r.title)
    } else {
        crate::tf(&r.title, &[&short_day(&r.title_of)])
    };
    let (result, tone, tip) = if r.undone > 0 && r.undone < r.undoable {
        (
            crate::tf("Partly undone · %0 of %1", &[&r.undone, &r.undoable]),
            Tone::Neutral,
            crate::tf(
                "Some of its games were undone, last on %0",
                &[&r.undone_when],
            ),
        )
    } else if r.undone > 0 {
        (
            crate::t("Undone"),
            Tone::Neutral,
            crate::tf("Undone on %0", &[&r.undone_when]),
        )
    } else if r.kind == "migrate" {
        (
            crate::t(&r.result),
            r.tone,
            crate::t(
                "Copied games can't be undone here: Nisse never removes a game. Uninstall it in Steam if you don't want it.",
            ),
        )
    } else {
        (crate::t(&r.result), r.tone, String::new())
    };
    RunItem {
        title: title.into(),
        result: result.into(),
        tone,
        tip: tip.into(),
        ..r
    }
}

/// A day inside a sentence: "today", "yesterday", "6 December" ("6 December 2025" for another year).
fn short_day(key: &str) -> String {
    let Some(d) = nisse_core::util::day_parts(key) else {
        return key.to_string();
    };
    match d.days_ago {
        0 => crate::t("today"),
        1 => crate::t("yesterday"),
        _ => {
            let month = crate::t(text::MONTHS[d.month]);
            match d.year {
                None => crate::tf("%0 %1", &[&d.day, &month]),
                // its own text (the heading's "%0 %1 %2" is weekday, day, month): month, day, year
                Some(year) => crate::tf("%1 %0 %2", &[&month, &d.day, &year]),
            }
        }
    }
}

/// "Today", "Yesterday", "Monday 8 December" ("... 2025" for another year).
fn day_heading(key: &str) -> String {
    let Some(d) = nisse_core::util::day_parts(key) else {
        return crate::t("Some time ago");
    };
    match d.days_ago {
        0 => crate::t(text::TODAY),
        1 => crate::t(text::YESTERDAY),
        _ => {
            let weekday = crate::t(text::DAYS[d.weekday]);
            let month = crate::t(text::MONTHS[d.month]);
            match d.year {
                None => crate::tf("%0 %1 %2", &[&weekday, &d.day, &month]),
                Some(year) => crate::tf("%0 %1 %2 %3", &[&weekday, &d.day, &month, &year]),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A run as the log has it, started at that time, with these changes.
    fn logged(id: &str, command: &str, started: &str, changes: Vec<runlog::Change>) -> runlog::Run {
        runlog::Run {
            id: id.into(),
            header: runlog::Header {
                version: 1,
                nisse: "0".into(),
                command: command.into(),
                started: started.into(),
            },
            changes,
            end: Some(runlog::End {
                finished: started.into(),
                exit_code: 0,
            }),
            damaged: 0,
        }
    }

    fn save(game: &str, appid: u64) -> runlog::Change {
        runlog::Change::SaveCopied {
            game: game.into(),
            appid,
            file: format!("/s/{appid}.sav").into(),
            kept: None,
            sha1: None,
        }
    }

    fn save_undone(run: &str, game: &str, appid: u64) -> runlog::Change {
        runlog::Change::SaveUndone {
            run: run.into(),
            game: game.into(),
            appid,
            file: format!("/s/{appid}.sav").into(),
            aside: None,
            back: None,
        }
    }

    #[test]
    fn undone_runs_and_undo_titles() {
        let restore = logged(
            "r",
            "restore",
            "2026-12-06T10:00:00+01:00",
            vec![save("Alpha", 1), save("Beta", 2), save("Gamma", 3)],
        );
        let undo = logged(
            "u",
            "undo",
            "2026-12-07T12:30:00+01:00",
            vec![save_undone("r", "Beta", 2)],
        );
        let runs = vec![undo, restore];
        let undone = nisse_core::undo::Undone::new(&runs);
        let by = undos(&runs);
        let items: Vec<RunItem> = runs
            .iter()
            .map(|r| run_item(&undone, &by, &runs, r))
            .collect();
        // the undo says what it undid, and when that ran
        assert_eq!(items[0].title, "Undid restored saves from %0");
        assert_eq!(items[0].title_of, "2026-12-06");
        assert_eq!(
            shown_run(items[0].clone()).title,
            "Undid restored saves from 6 December 2026"
                .replace(" 2026", if this_year() { "" } else { " 2026" })
        );
        assert_eq!(items[0].day, "2026-12-07");
        // the restore: one of three games undone, the other two still can be
        assert_eq!((items[1].undone, items[1].undoable), (1, 3));
        assert!(items[1].can_undo);
        let shown = shown_run(items[1].clone());
        assert_eq!(shown.result, "Partly undone · 1 of 3");
        assert!(shown.tip.contains("2026-12-07 12:30"), "{}", shown.tip);
        // each game: undone or still undoable on its own
        let mut games = run_games(&runs[1]);
        for g in &mut games {
            g.undone = g.name.as_ref().is_some_and(|n| by["r"].games.contains(n));
            g.can_undo = can_undo(&undone, &runs[1], g.appid);
        }
        let flags: Vec<(bool, bool)> = games.iter().map(|g| (g.can_undo, g.undone)).collect();
        assert_eq!(flags, [(true, false), (false, true), (true, false)]);

        // all of it undone
        let all = logged(
            "u2",
            "undo",
            "2026-12-08T09:00:00+01:00",
            vec![save_undone("r", "Alpha", 1), save_undone("r", "Gamma", 3)],
        );
        let runs = vec![all, runs[0].clone(), runs[1].clone()];
        let undone = nisse_core::undo::Undone::new(&runs);
        let by = undos(&runs);
        let item = run_item(&undone, &by, &runs, &runs[2]);
        assert!(!item.can_undo);
        let shown = shown_run(item);
        assert_eq!(shown.result, "Undone");
        // the newest undo's time
        assert!(shown.tip.contains("2026-12-08 09:00"), "{}", shown.tip);

        // a migration can't be undone, and says why
        let migrate = logged("m", "migrate", "2026-12-08T09:00:00+01:00", vec![]);
        let item = shown_run(run_item(&undone, &by, &runs, &migrate));
        assert!(item.tip.contains("Steam"), "{}", item.tip);
    }

    fn this_year() -> bool {
        nisse_core::util::day_parts("2026-01-01").is_some_and(|d| d.year.is_none())
    }

    #[test]
    fn day_headings() {
        assert_eq!(day_heading("not a day"), "Some time ago");
        let today = nisse_core::util::day(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs(),
        )
        .unwrap();
        assert_eq!(day_heading(&today), "Today");
        assert_eq!(day_heading("2020-03-02"), "Monday 2 March 2020");
    }

    #[test]
    fn what_can_be_undone() {
        let run = |command: &str, kept: Option<&str>| runlog::Run {
            id: "1".into(),
            header: runlog::Header {
                version: 1,
                nisse: "0".into(),
                command: command.into(),
                started: String::new(),
            },
            changes: vec![runlog::Change::PrefixCreated {
                game: "G".into(),
                appid: 1,
                place: "/c/1".into(),
                kept: kept.map(Into::into),
            }],
            end: None,
            damaged: 0,
        };
        let kept = Some("/c/1.before-umu-1");
        let can = |r: runlog::Run| {
            can_undo(
                &nisse_core::undo::Undone::new(std::slice::from_ref(&r)),
                &r,
                None,
            )
        };
        assert!(can(run("prefix create", kept)));
        assert!(!can(run("prefix create", None)), "nothing was there before");
        assert!(!can(run("restore", kept)), "keeps what it prepared");
        assert!(!undoes_folders(&run("restore", kept)));
    }

    #[test]
    fn kinds_for_the_filters() {
        assert_eq!(kind("migrate").0, "migrate");
        assert_eq!(kind("restore-drive").0, "restore");
        for c in [
            "prefix create",
            "prefix casefold",
            "undo",
            "clean up",
            "new",
        ] {
            assert_eq!(kind(c).0, "fix", "{c}");
        }
    }
}
