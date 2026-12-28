//! `--show-lang` and `--show-ext` tables.
//!
//! Both read the same built-in tables that path detection uses
//! (`lang_data::EXTENSIONS` plus compound suffixes), so the listing can
//! never drift from what the scanner actually recognizes.

use crate::lang_data::{COMPOUND_SUFFIXES, EXTENSIONS};
use std::collections::{BTreeMap, BTreeSet};

/// Empty filters (from a bare `--show-lang=` or `--show-ext=`) mean "all",
/// matching cloc's behavior for an empty optional value.
fn effective_filter(filter: Option<&str>) -> Option<String> {
    filter
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

/// `--show-ext[=<ext>]`: one row per recognized extension, sorted by
/// extension.  The optional filter matches a case-insensitive substring,
/// mirroring cloc's case-insensitive extension search.
pub fn show_ext(filter: Option<&str>) -> String {
    let needle = effective_filter(filter).map(|value| value.to_ascii_lowercase());
    let mut rows: Vec<(String, &'static str)> = Vec::new();
    for &(extension, language) in EXTENSIONS.iter().chain(COMPOUND_SUFFIXES.iter()) {
        let name = extension.trim_start_matches('.');
        if let Some(needle) = &needle {
            if !name.to_ascii_lowercase().contains(needle.as_str()) {
                continue;
            }
        }
        rows.push((name.to_string(), language));
    }
    rows.sort_by(|left, right| {
        left.0
            .to_ascii_lowercase()
            .cmp(&right.0.to_ascii_lowercase())
            .then_with(|| left.0.cmp(&right.0))
    });
    let mut out = String::new();
    out.push_str(&format!("{:<15} {}\n", "Extension", "Language"));
    out.push_str(&format!("{:<15} {}\n", "---------", "-".repeat(20)));
    for (extension, language) in rows {
        out.push_str(&format!("{extension:<15} {language}\n"));
    }
    out
}

/// `--show-lang[=<lang>]`: one row per language with its comma-separated
/// extensions, sorted case-insensitively by language.  The optional filter
/// matches a language name case-insensitively.
pub fn show_lang(filter: Option<&str>) -> String {
    let wanted = effective_filter(filter).map(|value| value.to_ascii_lowercase());
    let mut languages: BTreeMap<&'static str, BTreeSet<String>> = BTreeMap::new();
    for &(extension, language) in EXTENSIONS.iter().chain(COMPOUND_SUFFIXES.iter()) {
        if let Some(wanted) = &wanted {
            if language.to_ascii_lowercase() != *wanted {
                continue;
            }
        }
        languages
            .entry(language)
            .or_default()
            .insert(extension.trim_start_matches('.').to_string());
    }
    let mut rows: Vec<(&'static str, Vec<String>)> = languages
        .into_iter()
        .map(|(language, extensions)| (language, extensions.into_iter().collect()))
        .collect();
    rows.sort_by(|left, right| {
        left.0
            .to_ascii_lowercase()
            .cmp(&right.0.to_ascii_lowercase())
            .then_with(|| left.0.cmp(right.0))
    });
    let mut out = String::new();
    out.push_str(&format!("{:<26} {}\n", "Language", "Extension(s)"));
    out.push_str(&format!("{:<26} {}\n", "-".repeat(20), "-".repeat(40)));
    for (language, extensions) in rows {
        out.push_str(&format!("{language:<26} ({})\n", extensions.join(", ")));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extension_table_is_sorted_and_uses_two_columns() {
        let output = show_ext(None);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], format!("{:<15} {}", "Extension", "Language"));
        assert!(lines[1].starts_with("---------"));
        assert!(lines
            .iter()
            .any(|line| line.starts_with("go ") && line.ends_with("Go")));
        assert!(lines
            .iter()
            .any(|line| line.starts_with("blade.php ") && line.ends_with("Blade")));
        assert!(lines
            .iter()
            .any(|line| line.starts_with("d.ts ") && line.ends_with("TypeScript")));
        assert!(
            lines[2..].iter().all(|line| !line.starts_with('.')),
            "extensions are shown without the leading dot"
        );
        let mut sorted: Vec<String> = lines[2..]
            .iter()
            .map(|line| line.split_whitespace().next().unwrap_or("").to_string())
            .collect();
        let original = sorted.clone();
        sorted.sort_by_key(|value| value.to_ascii_lowercase());
        assert_eq!(original, sorted);
    }

    #[test]
    fn extension_filter_is_case_insensitive_substring() {
        let output = show_ext(Some("GO"));
        let rows: Vec<&str> = output.lines().skip(2).collect();
        assert!(!rows.is_empty());
        assert!(rows.iter().all(|line| {
            let extension = line.split_whitespace().next().unwrap_or("");
            extension.to_ascii_lowercase().contains("go")
        }));
        assert!(show_ext(Some("")).contains("Extension"));
        assert_eq!(show_ext(Some("no-such-extension")).lines().count(), 2);
    }

    #[test]
    fn language_table_covers_every_mapped_language() {
        let output = show_lang(None);
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], format!("{:<26} {}", "Language", "Extension(s)"));
        assert!(lines[1].starts_with("--------------------"));
        let mut languages: BTreeSet<&str> = BTreeSet::new();
        for &(_, language) in EXTENSIONS.iter().chain(COMPOUND_SUFFIXES.iter()) {
            languages.insert(language);
        }
        assert_eq!(lines.len() - 2, languages.len());
        assert!(lines
            .iter()
            .any(|line| line.starts_with("Go ") && line.contains("(go)")));
        let typescript = lines
            .iter()
            .find(|line| line.starts_with("TypeScript "))
            .expect("TypeScript row");
        assert!(
            typescript.contains("(cts, d.cts, d.mts, d.ts, mts, ts, tsx)"),
            "{typescript}"
        );
    }

    #[test]
    fn language_filter_is_case_insensitive_exact() {
        let output = show_lang(Some("go"));
        let rows: Vec<&str> = output.lines().skip(2).collect();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].starts_with("Go ") && rows[0].contains("(go)"));
        assert_eq!(show_lang(Some("NoSuchLanguage")).lines().count(), 2);
        assert!(show_lang(Some("")).contains("Python"));
    }
}
