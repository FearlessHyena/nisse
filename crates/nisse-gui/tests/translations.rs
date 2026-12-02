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
    let count = Regex::new(&format!(r"text::count\([^,]+,\s*{LITERAL},\s*{LITERAL}")).unwrap();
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

fn words(texts: &[String]) -> String {
    let mut out = String::from(
        "// Texts that Rust code shows, made translatable: Rust passes the English text and gets it in the chosen\n// language. Made by tests/translations.rs from the Rust sources; don't edit.\nexport global Words {\n    public pure function text(text: string) -> string {\n        return false ? \"\"\n",
    );
    for t in texts {
        // %0, %1 are filled in by Rust after translating
        out.push_str(&format!("            : text == \"{t}\" ? @tr(\"{t}\")\n"));
    }
    out.push_str("            : text;\n    }\n}\n");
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
        "file",
        "files",
        "last changed %0",
        "Kept - never cleaned up",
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
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("lang");
    for e in fs::read_dir(dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let first = name.split(['-', '_', '@']).next().unwrap();
        assert!(
            first == "qps",
            "{name}: only test languages are bundled so far"
        );
    }
}

#[test]
fn accents_keep_placeholders() {
    assert_eq!(
        accented("Nisse {0} · {n} save\\\"s"),
        "[Nïššé {0} · {n} šåvé\\\"š]"
    );
}
