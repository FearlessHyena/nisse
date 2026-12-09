//! The test language: every text of the window, marked so that untranslated ones stand out ("accented
//! English": [Ŕéšţöŕé Šåṽéš]). It shows what a translation would change, and that long texts still fit.
//!
//! Texts from Rust are listed in ui/words.slint (made here from the sources: the `mod text` blocks, and
//! what is passed to `crate::t`, `crate::tf` and `text::count`), so that Slint can translate them too.
//!
//! `NISSE_WRITE_PO=1 cargo test -p nisse-gui --test translations` writes both again after texts changed;
//! without it, these tests fail if a text of the window is missing.

use regex::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// A text and, for "one"/"many" texts, its plural.
type Texts = BTreeMap<String, Option<String>>;

const LITERAL: &str = r#""((?:[^"\\]|\\.)*)""#;

/// The texts that Rust code shows, sorted.
fn rust_texts() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let calls = Regex::new(&format!(r"crate::tf?\(\s*{LITERAL}")).unwrap();
    let count = Regex::new(&format!(r"plural\([^,]+,\s*{LITERAL},\s*{LITERAL}")).unwrap();
    let literal = Regex::new(&format!(r"{LITERAL}(\s*=>)?")).unwrap();
    let mut out = std::collections::BTreeSet::new();
    for e in fs::read_dir(dir).unwrap().flatten() {
        let src = fs::read_to_string(e.path()).unwrap();
        out.extend(calls.captures_iter(&src).map(|c| c[1].to_string()));
        for c in count.captures_iter(&src) {
            out.extend([c[1].to_string(), c[2].to_string()]);
        }
        // `mod text { ... }` up to the first line that is only "}"
        if let Some(start) = src.find("\nmod text {") {
            let block = &src[start..];
            let block = &block[..block.find("\n}\n").unwrap_or(block.len())];
            for c in literal.captures_iter(block) {
                // match patterns ("restore" => ...) and format strings ("{n} {}") are no texts
                if c.get(2).is_none() && !c[1].contains('{') {
                    out.insert(c[1].to_string());
                }
            }
        }
    }
    out.into_iter().collect()
}

/// Slint nests each `? :` one level deeper and stops at 256 levels: the texts go in parts of 200, each part
/// passing what it doesn't know on to the next.
fn words(texts: &[String]) -> String {
    let mut out = String::from(
        "// Texts that Rust code shows, made translatable: Rust passes the English text and gets it in the chosen\n// language. Made by tests/translations.rs from the Rust sources; don't edit.\nexport global Words {\n    public pure function text(text: string) -> string {\n        return Words.part0(text);\n    }\n",
    );
    let parts: Vec<&[String]> = texts.chunks(200).collect();
    for (i, part) in parts.iter().enumerate() {
        out.push_str(&format!(
            "    public pure function part{i}(text: string) -> string {{\n        return false ? \"\"\n"
        ));
        for t in *part {
            // %0, %1 are filled in by Rust after translating
            out.push_str(&format!("            : text == \"{t}\" ? @tr(\"{t}\")\n"));
        }
        if i + 1 < parts.len() {
            out.push_str(&format!(
                "            : Words.part{}(text);\n    }}\n",
                i + 1
            ));
        } else {
            out.push_str("            : text;\n    }\n");
        }
    }
    if parts.is_empty() {
        out.push_str("    public pure function part0(text: string) -> string {\n        return text;\n    }\n");
    }
    out.push_str("}\n");
    out
}

#[test]
fn words_are_up_to_date() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui/words.slint");
    let want = words(&rust_texts());
    if std::env::var_os("NISSE_WRITE_PO").is_some() {
        fs::write(&file, &want).unwrap();
    }
    let have = fs::read_to_string(&file).unwrap_or_default();
    assert!(
        have == want,
        "texts in Rust changed: run NISSE_WRITE_PO=1 cargo test -p nisse-gui --test translations"
    );
}

#[test]
fn rust_texts_are_found() {
    let all = rust_texts();
    for t in [
        "Needs attention",
        "✓ Linux",
        "Restored saves",
        "%0 file",
        "%0 files",
        "%0 games copied",
        "last changed %0",
        "Kept by you. Never cleaned up.",
    ] {
        assert!(all.iter().any(|x| x == t), "{t}");
    }
    assert!(
        !all.iter().any(|x| x == "restore"),
        "a match pattern isn't a text"
    );
}

fn texts() -> Texts {
    let one = r#""((?:[^"\\]|\\.)*)""#;
    let re = Regex::new(&format!(r#"@tr\(\s*{one}(?:\s*\|\s*{one}\s*%)?"#)).unwrap();
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("ui");
    let mut out = Texts::new();
    let mut files: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "slint"))
        .collect();
    files.sort();
    for f in files {
        // the word list as it should be, not as it may be on disk while the other test writes it
        let text = if f.ends_with("words.slint") {
            words(&rust_texts())
        } else {
            fs::read_to_string(&f).unwrap()
        };
        for c in re.captures_iter(&text) {
            out.insert(c[1].to_string(), c.get(2).map(|p| p.as_str().to_string()));
        }
    }
    out
}

/// Accents on letters; placeholders ({0}, {n}) and escapes stay.
fn accented(text: &str) -> String {
    let mut out = String::from("[");
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '{' => {
                out.push(c);
                for d in chars.by_ref() {
                    out.push(d);
                    if d == '}' {
                        break;
                    }
                }
            }
            '\\' => {
                out.push(c);
                out.extend(chars.next());
            }
            c => out.push(match c {
                'a' => 'å',
                'e' => 'é',
                'i' => 'ï',
                'o' => 'ö',
                'u' => 'ü',
                'c' => 'ç',
                'n' => 'ñ',
                's' => 'š',
                'A' => 'Å',
                'E' => 'É',
                'O' => 'Ö',
                'S' => 'Š',
                c => c,
            }),
        }
    }
    out.push(']');
    out
}

fn po(all: &Texts) -> String {
    let mut out = String::from(
        "# Test language for Nisse: accented English. Made by tests/translations.rs; don't edit.\nmsgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\"Plural-Forms: nplurals=2; plural=(n != 1);\\n\"\n",
    );
    for (one, many) in all {
        out.push_str(&format!("\nmsgid \"{one}\"\n"));
        match many {
            None => out.push_str(&format!("msgstr \"{}\"\n", accented(one))),
            Some(many) => out.push_str(&format!(
                "msgid_plural \"{many}\"\nmsgstr[0] \"{}\"\nmsgstr[1] \"{}\"\n",
                accented(one),
                accented(many)
            )),
        }
    }
    out
}

#[test]
fn test_language_is_up_to_date() {
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("lang/qps-ploc/LC_MESSAGES/nisse-gui.po");
    let want = po(&texts());
    if std::env::var_os("NISSE_WRITE_PO").is_some() {
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, &want).unwrap();
    }
    let have = fs::read_to_string(&file).unwrap_or_default();
    assert!(
        have == want,
        "texts of the window changed: run NISSE_WRITE_PO=1 cargo test -p nisse-gui --test translations"
    );
}

/// Slint picks a bundled language whose first part ("en" of "en-XA") is the system's, so a test language
/// must not start like a real one.
#[test]
fn no_real_language_is_taken_for_the_test_language() {
    for name in languages() {
        let first = name.split(['-', '_', '@']).next().unwrap();
        assert!(first != "en", "{name}: English systems would get it");
    }
    assert!(languages().contains(&"qps-ploc".to_string()));
}

/// The real languages (all but the test language).
fn languages() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("lang");
    let mut out: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    out.sort();
    out
}

/// One entry of a .po file: msgid, msgid_plural and the translations.
#[derive(Debug, Default)]
struct Entry {
    one: String,
    many: Option<String>,
    said: Vec<String>,
}

/// Our own .po files: the header, then the entries (no comments or line breaks inside entries).
fn read_po(text: &str) -> (String, Vec<Entry>) {
    let quoted = |l: &str| {
        l.split_once(' ')
            .map(|x| x.1.trim().trim_matches('"').to_string())
    };
    let mut blocks = text.split("\n\n");
    let header = blocks.next().unwrap_or_default().to_string();
    let mut out = Vec::new();
    for b in blocks {
        let mut e = Entry::default();
        for l in b.lines() {
            if l.starts_with("msgid_plural ") {
                e.many = quoted(l);
            } else if l.starts_with("msgid ") {
                e.one = quoted(l).unwrap_or_default();
            } else if l.starts_with("msgstr") {
                e.said.push(quoted(l).unwrap_or_default());
            }
        }
        out.push(e);
    }
    (header, out)
}

/// A language's file with the texts as they are now; translations made before are kept, new texts get
/// an empty one (shown in English) until someone translates them.
fn synced(file: &str, texts: &Texts) -> String {
    let (header, old) = read_po(file);
    let plurals = header
        .split("nplurals=")
        .nth(1)
        .and_then(|r| r.split(';').next())
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(2usize);
    let mut out = header;
    out.push('\n');
    for (one, many) in texts {
        let said = old.iter().find(|e| e.one == *one).map(|e| e.said.clone());
        let said = said.unwrap_or_default();
        out.push_str(&format!("\nmsgid \"{one}\"\n"));
        match many {
            None => {
                let t = said.first().cloned().unwrap_or_default();
                out.push_str(&format!("msgstr \"{t}\"\n"));
            }
            Some(many) => {
                out.push_str(&format!("msgid_plural \"{many}\"\n"));
                for i in 0..plurals {
                    let t = said.get(i).cloned().unwrap_or_default();
                    out.push_str(&format!("msgstr[{i}] \"{t}\"\n"));
                }
            }
        }
    }
    out
}

#[test]
fn languages_are_in_sync() {
    let texts = texts();
    for lang in languages().iter().filter(|l| !l.starts_with("qps")) {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("lang")
            .join(lang)
            .join("LC_MESSAGES/nisse-gui.po");
        let have = fs::read_to_string(&file).unwrap();
        let want = synced(&have, &texts);
        if std::env::var_os("NISSE_WRITE_PO").is_some() {
            fs::write(&file, &want).unwrap();
        }
        assert!(
            have == want,
            "{lang}: texts changed: run NISSE_WRITE_PO=1 cargo test -p nisse-gui --test translations"
        );
    }
}

/// A translation that loses or adds {0}, {n} or %0 would show the wrong thing.
#[test]
fn translations_keep_placeholders() {
    let gaps = Regex::new(r"\{\w+\}|%\d").unwrap();
    let of = |t: &str| {
        let mut v: Vec<String> = gaps.find_iter(t).map(|m| m.as_str().to_string()).collect();
        v.sort();
        v
    };
    for lang in languages() {
        let file = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("lang")
            .join(&lang)
            .join("LC_MESSAGES/nisse-gui.po");
        let (_, entries) = read_po(&fs::read_to_string(file).unwrap());
        for e in entries {
            for (i, t) in e.said.iter().enumerate().filter(|(_, t)| !t.is_empty()) {
                // a plural form has the gaps of the plural text, the others those of the singular one
                let source = match (&e.many, i) {
                    (Some(many), i) if i > 0 => many,
                    _ => &e.one,
                };
                let source_gaps = of(source);
                let mine = of(t);
                // a language with one form may use {n} where English says "1"
                let ok = mine == source_gaps || e.many.as_ref().is_some_and(|m| mine == of(m));
                assert!(ok, "{lang}: \"{t}\" has other gaps than \"{source}\"");
            }
        }
    }
}

#[test]
fn accents_keep_placeholders() {
    assert_eq!(
        accented("Nisse {0} · {n} save\\\"s"),
        "[Nïššé {0} · {n} šåvé\\\"š]"
    );
}
