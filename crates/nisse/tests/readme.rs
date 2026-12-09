//! The README in every language: each has the same language row at the top, and the same sections,
//! pictures, links, tables and commands as the English README.md, so a change there can't quietly leave a
//! translation behind. Relative links and pictures must point at files that exist.

use std::path::{Component, Path, PathBuf};

/// Code, name in its own language, file (from the repository's top folder). English comes first.
const LANGUAGES: &[(&str, &str, &str)] = &[
    ("en", "English", "README.md"),
    ("da", "Dansk", "docs/readme/README.da.md"),
    ("de", "Deutsch", "docs/readme/README.de.md"),
    ("es", "Español", "docs/readme/README.es.md"),
    ("fr", "Français", "docs/readme/README.fr.md"),
    ("nb", "Norsk", "docs/readme/README.nb.md"),
    ("fi", "Suomi", "docs/readme/README.fi.md"),
    ("sv", "Svenska", "docs/readme/README.sv.md"),
    ("ja", "日本語", "docs/readme/README.ja.md"),
    ("ko", "한국어", "docs/readme/README.ko.md"),
    ("zh-CN", "简体中文", "docs/readme/README.zh-CN.md"),
    ("zh-TW", "繁體中文", "docs/readme/README.zh-TW.md"),
];

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// `to` as a link from the folder of `from` (both from the top folder).
fn relative(from: &str, to: &str) -> String {
    let (from, to) = (Path::new(from), Path::new(to));
    if from.parent() == to.parent() {
        return to.file_name().unwrap_or_default().to_string_lossy().into();
    }
    let up = from.parent().map_or(0, |p| p.components().count());
    format!("{}{}", "../".repeat(up), to.display())
}

/// The language row as it must be in `file`: the file's own language in bold, the others linked.
fn language_row(file: &str) -> String {
    let items: Vec<String> = LANGUAGES
        .iter()
        .map(|(_, name, other)| {
            if *other == file {
                format!("<b>{name}</b>")
            } else {
                format!("<a href=\"{}\">{name}</a>", relative(file, other))
            }
        })
        .collect();
    format!("  {}", items.join(" · "))
}

/// `link` from the folder of `file`, as a path from the top folder ("" when it leaves the repository).
fn resolve(file: &str, link: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let base = Path::new(file).parent().unwrap_or(Path::new(""));
    for c in base
        .join(link.split('#').next().unwrap_or_default())
        .components()
    {
        match c {
            Component::ParentDir => {
                if out.pop().is_none() {
                    return String::new();
                }
            }
            Component::Normal(p) => out.push(p.to_string_lossy().into()),
            _ => {}
        }
    }
    out.join("/")
}

/// Every target of `src="…"`, `href="…"` and `](…)` in `text`.
fn targets(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (open, close) in [("src=\"", '"'), ("href=\"", '"'), ("](", ')')] {
        for part in text.split(open).skip(1) {
            if let Some(end) = part.find(close) {
                out.push(part[..end].to_string());
            }
        }
    }
    out
}

/// What must match the English README: heading levels, pictures and links (relative ones as paths from
/// the top folder), code blocks, table sizes and list lengths.
#[derive(Debug, PartialEq)]
struct Shape {
    headings: Vec<usize>,
    targets: Vec<String>,
    code: Vec<String>,
    tables: Vec<usize>,
    lists: Vec<usize>,
}

fn shape(file: &str, text: &str) -> Shape {
    let row = language_row(file);
    let body: String = text
        .lines()
        .filter(|l| *l != row)
        .collect::<Vec<_>>()
        .join("\n");
    let mut targets: Vec<String> = targets(&body)
        .into_iter()
        .map(|t| {
            if t.starts_with("http") || t.starts_with('#') {
                t
            } else {
                resolve(file, &t)
            }
        })
        .collect();
    targets.sort();
    let (mut code, mut tables, mut lists) = (Vec::new(), Vec::new(), Vec::new());
    let (mut in_code, mut block, mut rows, mut items) = (false, String::new(), 0, 0);
    for line in body.lines() {
        if line.starts_with("```") {
            if in_code {
                code.push(std::mem::take(&mut block));
            }
            in_code = !in_code;
            continue;
        }
        if in_code {
            block += line;
            block += "\n";
            continue;
        }
        if line.starts_with('|') {
            rows += 1;
        } else if rows > 0 {
            tables.push(std::mem::take(&mut rows));
        }
        let item = line.starts_with("- ")
            || line
                .split_once(". ")
                .is_some_and(|(n, _)| n.parse::<u32>().is_ok());
        if item {
            items += 1;
        } else if items > 0 && !line.starts_with("  ") {
            lists.push(std::mem::take(&mut items));
        }
    }
    let headings = body
        .lines()
        .filter(|l| !l.starts_with("```") && l.starts_with('#'))
        .map(|l| l.chars().take_while(|c| *c == '#').count())
        .collect();
    Shape {
        headings,
        targets,
        code,
        tables,
        lists,
    }
}

#[test]
fn readme_in_every_language() {
    let english = std::fs::read_to_string(root().join("README.md")).unwrap();
    let want = shape("README.md", &english);
    let mut problems = Vec::new();
    for (code, _, file) in LANGUAGES {
        let Ok(text) = std::fs::read_to_string(root().join(file)) else {
            problems.push(format!("{file}: missing"));
            continue;
        };
        if !text.lines().any(|l| l == language_row(file)) {
            problems.push(format!(
                "{file}: language row should be\n{}",
                language_row(file)
            ));
        }
        for t in targets(&text) {
            if t.starts_with("http") || t.starts_with('#') {
                continue;
            }
            let path = resolve(file, &t);
            if path.is_empty() || !root().join(&path).exists() {
                problems.push(format!("{file}: {t} doesn't exist"));
            }
        }
        let got = shape(file, &text);
        if *code != "en" && got != want {
            problems.push(format!(
                "{file}: differs from README.md\n  got  {got:?}\n  want {want:?}"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn links_between_languages() {
    assert_eq!(
        relative("README.md", "docs/readme/README.de.md"),
        "docs/readme/README.de.md"
    );
    assert_eq!(
        relative("docs/readme/README.de.md", "README.md"),
        "../../README.md"
    );
    assert_eq!(
        relative("docs/readme/README.de.md", "docs/readme/README.ja.md"),
        "README.ja.md"
    );
    assert_eq!(
        resolve("docs/readme/README.de.md", "../../LICENSE"),
        "LICENSE"
    );
    assert_eq!(
        resolve("docs/readme/README.de.md", "README.ja.md"),
        "docs/readme/README.ja.md"
    );
    assert_eq!(resolve("README.md", "../x"), "");
    assert!(
        language_row("README.md")
            .starts_with("  <b>English</b> · <a href=\"docs/readme/README.da.md\">")
    );
}
