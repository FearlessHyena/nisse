//! The test language: every text of the window, marked so that untranslated ones stand out ("accented
//! English": [Ŕéšţöŕé Šåṽéš]). It shows what a translation would change, and that long texts still fit.
//!
//! `NISSE_WRITE_PO=1 cargo test -p nisse-gui --test translations` writes it again after texts changed;
//! without it, this test fails if a text of the window isn't in it.

use regex::Regex;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

/// A text and, for "one"/"many" texts, its plural.
type Texts = BTreeMap<String, Option<String>>;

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
        let text = fs::read_to_string(&f).unwrap();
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
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("lang/en-XA/LC_MESSAGES/nisse-gui.po");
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

#[test]
fn accents_keep_placeholders() {
    assert_eq!(
        accented("Nisse {0} · {n} save\\\"s"),
        "[Nïššé {0} · {n} šåvé\\\"š]"
    );
}
