//! Result data and output styles (cloc text, Markdown, HTML, CSV, JSON).
//!
//! All styles use the same summary values and the same language/file rows, so
//! switching styles only changes presentation, never information.

use super::args::{Format, VERSION};
use std::collections::BTreeMap;

/// Files that were seen but not counted, grouped by reason.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ignored {
    /// Text files with a NUL byte in their first 8192 bytes.
    pub binary: u64,
    /// Files larger than 32 MiB.
    pub too_large: u64,
    /// Files whose bytes could not be read (or whose metadata could not be read).
    pub read_failed: u64,
    /// Directory entries that the walker could not read.
    pub scan_errors: u64,
}

impl Ignored {
    pub fn total(&self) -> u64 {
        self.binary + self.too_large + self.read_failed + self.scan_errors
    }
}

/// One language row of the summary table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageRow {
    pub language: String,
    pub files: u64,
    /// Tokens per tokenizer, in the same order as [`Report::tokenizers`].
    pub tokens: Vec<u64>,
}

/// One file row of the `--by-file` report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRow {
    pub path: String,
    pub language: String,
    /// Tokens per tokenizer, in the same order as [`Report::tokenizers`].
    pub tokens: Vec<u64>,
}

/// Everything needed to render a result.  Rows are expected to be sorted by
/// the accumulator (first tokenizer's tokens descending, then language name),
/// and files by path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// Display names of the tokenizers, in argument order.
    pub tokenizers: Vec<String>,
    pub rows: Vec<LanguageRow>,
    /// Counted files in path order; only rendered by `--by-file`.
    pub files: Vec<FileRow>,
    pub ignored: Ignored,
}

impl Report {
    /// Number of counted (non-binary, within-size, readable) text files.
    pub fn text_files(&self) -> u64 {
        self.rows.iter().map(|row| row.files).sum()
    }

    /// Token totals per tokenizer, in tokenizer order.
    pub fn token_totals(&self) -> Vec<u64> {
        let mut totals = vec![0u64; self.tokenizers.len()];
        for row in &self.rows {
            for (index, total) in totals.iter_mut().enumerate() {
                *total += row.tokens.get(index).copied().unwrap_or(0);
            }
        }
        totals
    }
}

/// Which table(s) a report shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    /// Aggregated language rows (the default).
    ByLang,
    /// One row per file, sorted by path.
    ByFile,
    /// Both views, like cloc's `--by-file-by-lang`: the file table first
    /// (files grouped by language order, paths ascending inside a language),
    /// then the language summary table.  JSON uses `by_file` and `by_lang`.
    ByFileByLang,
}

/// Renders `report` in the chosen style, always ending with one newline.
/// When `by_file` is true the table lists files instead of languages.
#[allow(dead_code)] // boolean convenience wrapper kept for tests and callers
pub fn render(format: Format, report: &Report, by_file: bool) -> String {
    render_mode(
        format,
        report,
        if by_file {
            RenderMode::ByFile
        } else {
            RenderMode::ByLang
        },
    )
}

/// Renders `report` in the chosen style and report mode.
pub fn render_mode(format: Format, report: &Report, mode: RenderMode) -> String {
    let mut output = match format {
        Format::Cloc => render_cloc(report, mode),
        Format::Markdown => render_markdown(report, mode),
        Format::Html => render_html(report, mode),
        Format::Csv => render_csv(report, mode),
        Format::Json => render_json(report, mode),
    };
    if !output.ends_with('\n') {
        output.push('\n');
    }
    output
}

/// Control characters would break tables and HTML, so replace them with spaces.
fn sanitize(text: &str) -> String {
    text.chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

fn display_width(text: &str) -> usize {
    text.chars().map(char_width).sum()
}

/// Width in terminal cells; East Asian wide characters count as two.
fn char_width(character: char) -> usize {
    let code = character as u32;
    match code {
        0x1100..=0x115f
        | 0x2e80..=0xa4cf
        | 0xac00..=0xd7a3
        | 0xf900..=0xfaff
        | 0xfe30..=0xfe6f
        | 0xff00..=0xff60
        | 0xffe0..=0xffe6
        | 0x1f300..=0x1faff
        | 0x20000..=0x3fffd => 2,
        _ => 1,
    }
}

fn pad_cell(text: &str, width: usize, right_aligned: bool) -> String {
    let padding = width.saturating_sub(display_width(text));
    if right_aligned {
        format!("{}{text}", " ".repeat(padding))
    } else {
        format!("{text}{}", " ".repeat(padding))
    }
}

/// The two summary lines shared by the human-readable styles (un-escaped,
/// sanitized names).
fn summary_lines(report: &Report) -> (String, String) {
    let ignored = report.ignored;
    let files_line = format!(
        "Files: {} text, {} ignored (binary: {}, too large: {}, read failed: {}, scan errors: {})",
        report.text_files(),
        ignored.total(),
        ignored.binary,
        ignored.too_large,
        ignored.read_failed,
        ignored.scan_errors,
    );
    let totals = report.token_totals();
    let parts: Vec<String> = report
        .tokenizers
        .iter()
        .map(|name| sanitize(name))
        .zip(totals)
        .map(|(name, total)| format!("{name} {total}"))
        .collect();
    let tokens_line = if parts.is_empty() {
        "Tokens: (none)".to_string()
    } else {
        format!("Tokens: {}", parts.join(", "))
    };
    (files_line, tokens_line)
}

struct TableData {
    headers: Vec<String>,
    rows: Vec<Vec<String>>,
    sum: Vec<String>,
    numeric: Vec<bool>,
}

fn token_headers(names: &[String]) -> Vec<String> {
    names
        .iter()
        .map(|name| format!("tokens({})", sanitize(name)))
        .collect()
}

fn language_table(report: &Report) -> TableData {
    let names: Vec<String> = report
        .tokenizers
        .iter()
        .map(|name| sanitize(name))
        .collect();
    let mut headers = vec!["Language".to_string(), "files".to_string()];
    headers.extend(token_headers(&report.tokenizers));
    let mut numeric = vec![false, true];
    numeric.extend(std::iter::repeat(true).take(names.len()));
    let rows: Vec<Vec<String>> = report
        .rows
        .iter()
        .map(|row| {
            let mut cells = vec![sanitize(&row.language), row.files.to_string()];
            for index in 0..names.len() {
                cells.push(row.tokens.get(index).copied().unwrap_or(0).to_string());
            }
            cells
        })
        .collect();
    let totals = report.token_totals();
    let mut sum = vec!["SUM".to_string(), report.text_files().to_string()];
    sum.extend(totals.iter().map(|total| total.to_string()));
    TableData {
        headers,
        rows,
        sum,
        numeric,
    }
}

/// Files in the order used by `--by-file-by-lang`: language rows first (the
/// report's existing language order), then path ascending inside a language.
fn files_in_language_order(report: &Report) -> Vec<&FileRow> {
    let rank: BTreeMap<&str, usize> = report
        .rows
        .iter()
        .enumerate()
        .map(|(index, row)| (row.language.as_str(), index))
        .collect();
    let mut files: Vec<&FileRow> = report.files.iter().collect();
    files.sort_by(|left, right| {
        let left_rank = rank
            .get(left.language.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        let right_rank = rank
            .get(right.language.as_str())
            .copied()
            .unwrap_or(usize::MAX);
        left_rank
            .cmp(&right_rank)
            .then_with(|| left.path.cmp(&right.path))
    });
    files
}

fn file_table(report: &Report, grouped: bool) -> TableData {
    let names: Vec<String> = report
        .tokenizers
        .iter()
        .map(|name| sanitize(name))
        .collect();
    let mut headers = vec!["File".to_string(), "Language".to_string()];
    headers.extend(token_headers(&report.tokenizers));
    let mut numeric = vec![false, false];
    numeric.extend(std::iter::repeat(true).take(names.len()));
    let files: Vec<&FileRow> = if grouped {
        files_in_language_order(report)
    } else {
        report.files.iter().collect()
    };
    let rows: Vec<Vec<String>> = files
        .into_iter()
        .map(|file| {
            let mut cells = vec![sanitize(&file.path), sanitize(&file.language)];
            for index in 0..names.len() {
                cells.push(file.tokens.get(index).copied().unwrap_or(0).to_string());
            }
            cells
        })
        .collect();
    let totals = report.token_totals();
    let mut sum = vec!["SUM".to_string(), String::new()];
    sum.extend(totals.iter().map(|total| total.to_string()));
    TableData {
        headers,
        rows,
        sum,
        numeric,
    }
}

fn tables_for(report: &Report, mode: RenderMode) -> Vec<TableData> {
    match mode {
        RenderMode::ByLang => vec![language_table(report)],
        RenderMode::ByFile => vec![file_table(report, false)],
        RenderMode::ByFileByLang => {
            vec![file_table(report, true), language_table(report)]
        }
    }
}

fn cloc_table(table: &TableData) -> String {
    let widths: Vec<usize> = (0..table.headers.len())
        .map(|column| {
            let mut width = display_width(&table.headers[column]);
            for row in &table.rows {
                width = width.max(display_width(&row[column]));
            }
            width = width.max(display_width(&table.sum[column]));
            width
        })
        .collect();
    let format_row = |cells: &[String]| -> String {
        cells
            .iter()
            .enumerate()
            .map(|(column, cell)| pad_cell(cell, widths[column], table.numeric[column]))
            .collect::<Vec<String>>()
            .join("  ")
            .trim_end()
            .to_string()
    };
    let total_width = widths.iter().sum::<usize>() + 2 * widths.len().saturating_sub(1);
    let mut lines = Vec::new();
    lines.push(format_row(&table.headers));
    lines.push("-".repeat(total_width));
    for row in &table.rows {
        lines.push(format_row(row));
    }
    lines.push(format_row(&table.sum));
    lines.join("\n")
}

fn render_cloc(report: &Report, mode: RenderMode) -> String {
    let (files_line, tokens_line) = summary_lines(report);
    let tables = tables_for(report, mode);
    let rendered: Vec<String> = tables.iter().map(cloc_table).collect();
    let mut lines = vec![files_line, tokens_line, String::new()];
    lines.push(rendered.join("\n\n"));
    lines.join("\n")
}

fn markdown_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '|' => out.push_str("\\|"),
            '\\' => out.push_str("\\\\"),
            _ => out.push(character),
        }
    }
    out
}

fn markdown_row(cells: &[String]) -> String {
    format!(
        "| {} |",
        cells
            .iter()
            .map(|cell| markdown_escape(cell))
            .collect::<Vec<String>>()
            .join(" | ")
    )
}

fn markdown_table(table: &TableData) -> String {
    let mut lines = vec![markdown_row(&table.headers)];
    lines.push(format!(
        "| {} |",
        table
            .numeric
            .iter()
            .map(|numeric| if *numeric { "---:" } else { "---" })
            .collect::<Vec<&str>>()
            .join(" | ")
    ));
    for row in &table.rows {
        lines.push(markdown_row(row));
    }
    lines.push(markdown_row(&table.sum));
    lines.join("\n")
}

fn render_markdown(report: &Report, mode: RenderMode) -> String {
    let (files_line, tokens_line) = summary_lines(report);
    let tables = tables_for(report, mode);
    let rendered: Vec<String> = tables.iter().map(markdown_table).collect();
    let mut lines = vec![
        markdown_escape(&files_line),
        String::new(),
        markdown_escape(&tokens_line),
        String::new(),
    ];
    lines.push(rendered.join("\n\n"));
    lines.join("\n")
}

fn html_escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(character),
        }
    }
    out
}

fn html_table(table: &TableData) -> String {
    let mut out = String::from("<table>\n<thead>\n<tr>");
    for (column, header) in table.headers.iter().enumerate() {
        out.push_str("<th");
        if table.numeric[column] {
            out.push_str(" style=\"text-align:right\"");
        }
        out.push('>');
        out.push_str(&html_escape(header));
        out.push_str("</th>");
    }
    out.push_str("</tr>\n</thead>\n<tbody>\n");
    for row in table.rows.iter().chain(std::iter::once(&table.sum)) {
        out.push_str("<tr>");
        for (column, cell) in row.iter().enumerate() {
            out.push_str("<td");
            if table.numeric.get(column).copied().unwrap_or(false) {
                out.push_str(" style=\"text-align:right\"");
            }
            out.push('>');
            out.push_str(&html_escape(cell));
            out.push_str("</td>");
        }
        out.push_str("</tr>\n");
    }
    out.push_str("</tbody>\n</table>");
    out
}

fn render_html(report: &Report, mode: RenderMode) -> String {
    let (files_line, tokens_line) = summary_lines(report);
    let tables = tables_for(report, mode);
    let mut out = String::new();
    out.push_str("<p>");
    out.push_str(&html_escape(&files_line));
    out.push_str("</p>\n<p>");
    out.push_str(&html_escape(&tokens_line));
    out.push_str("</p>");
    for table in &tables {
        out.push('\n');
        out.push_str(&html_table(table));
    }
    out
}

/// RFC 4180-style CSV field quoting.
fn csv_field(text: &str) -> String {
    let needs_quotes = text
        .chars()
        .any(|character| matches!(character, ',' | '"' | '\n' | '\r'));
    if needs_quotes {
        format!("\"{}\"", text.replace('"', "\"\""))
    } else {
        text.to_string()
    }
}

fn csv_line(cells: &[String]) -> String {
    cells
        .iter()
        .map(|cell| csv_field(cell))
        .collect::<Vec<String>>()
        .join(",")
}

fn csv_file_block(report: &Report, grouped: bool) -> Vec<String> {
    let names = &report.tokenizers;
    let mut lines = Vec::new();
    let mut header = vec!["language".to_string(), "filename".to_string()];
    header.extend(names.iter().map(|name| format!("tokens({name})")));
    lines.push(csv_line(&header));
    let files: Vec<&FileRow> = if grouped {
        files_in_language_order(report)
    } else {
        report.files.iter().collect()
    };
    for file in files {
        let mut cells = vec![file.language.clone(), file.path.clone()];
        for index in 0..names.len() {
            cells.push(file.tokens.get(index).copied().unwrap_or(0).to_string());
        }
        lines.push(csv_line(&cells));
    }
    let mut sum = vec!["SUM".to_string(), String::new()];
    sum.extend(report.token_totals().iter().map(|total| total.to_string()));
    lines.push(csv_line(&sum));
    lines
}

fn csv_language_block(report: &Report) -> Vec<String> {
    let names = &report.tokenizers;
    let mut lines = Vec::new();
    let mut header = vec!["files".to_string(), "language".to_string()];
    header.extend(names.iter().map(|name| format!("tokens({name})")));
    lines.push(csv_line(&header));
    for row in &report.rows {
        let mut cells = vec![row.files.to_string(), row.language.clone()];
        for index in 0..names.len() {
            cells.push(row.tokens.get(index).copied().unwrap_or(0).to_string());
        }
        lines.push(csv_line(&cells));
    }
    let mut sum = vec![report.text_files().to_string(), "SUM".to_string()];
    sum.extend(report.token_totals().iter().map(|total| total.to_string()));
    lines.push(csv_line(&sum));
    lines
}

fn render_csv(report: &Report, mode: RenderMode) -> String {
    let lines: Vec<String> = match mode {
        RenderMode::ByLang => csv_language_block(report),
        RenderMode::ByFile => csv_file_block(report, false),
        RenderMode::ByFileByLang => {
            let mut lines = csv_file_block(report, true);
            lines.extend(csv_language_block(report));
            lines
        }
    };
    lines.join("\n")
}

fn json_escape(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
}

/// A `{ "name": count, ... }` object, with the closing brace at
/// `closing_indent`.
fn json_tokens(tokens: &[u64], names: &[String], closing_indent: &str) -> String {
    let mut out = String::from("{\n");
    let item_indent = format!("{closing_indent}  ");
    for (index, name) in names.iter().enumerate() {
        out.push_str(&item_indent);
        out.push_str(&json_escape(name));
        out.push_str(": ");
        out.push_str(&tokens.get(index).copied().unwrap_or(0).to_string());
        if index + 1 < names.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str(closing_indent);
    out.push('}');
    out
}

fn json_indent(parent: &str) -> String {
    format!("{parent}  ")
}

fn json_language_object(
    language: &str,
    files: u64,
    tokens: &[u64],
    names: &[String],
    parent: &str,
) -> String {
    let inner = json_indent(parent);
    let token_object = json_tokens(tokens, names, &inner);
    format!(
        "{parent}{}: {{\n{inner}\"nFiles\": {},\n{inner}\"tokens\": {}\n{parent}}}",
        json_escape(language),
        files,
        token_object
    )
}

fn json_sum_object(files: u64, totals: &[u64], names: &[String], parent: &str) -> String {
    let inner = json_indent(parent);
    let token_object = json_tokens(totals, names, &inner);
    format!(
        "{parent}\"SUM\": {{\n{inner}\"nFiles\": {},\n{inner}\"tokens\": {}\n{parent}}}",
        files, token_object
    )
}

fn json_file_object(file: &FileRow, names: &[String], parent: &str) -> String {
    let inner = json_indent(parent);
    let token_object = json_tokens(&file.tokens, names, &inner);
    format!(
        "{parent}{}: {{\n{inner}\"language\": {},\n{inner}\"tokens\": {}\n{parent}}}",
        json_escape(&file.path),
        json_escape(&file.language),
        token_object
    )
}

fn json_header(report: &Report) -> String {
    let names = &report.tokenizers;
    let mut out = String::from("{\n  \"header\": {\n");
    out.push_str(&format!(
        "    \"tkoc_version\": {},\n",
        json_escape(VERSION)
    ));
    out.push_str("    \"tokenizers\": [");
    for (index, name) in names.iter().enumerate() {
        if index > 0 {
            out.push_str(", ");
        }
        out.push_str(&json_escape(name));
    }
    out.push_str("],\n");
    out.push_str(&format!("    \"n_files\": {},\n", report.text_files()));
    out.push_str(&format!("    \"n_ignored\": {},\n", report.ignored.total()));
    out.push_str("    \"ignored\": {\n");
    out.push_str(&format!("      \"binary\": {},\n", report.ignored.binary));
    out.push_str(&format!(
        "      \"too_large\": {},\n",
        report.ignored.too_large
    ));
    out.push_str(&format!(
        "      \"read_failed\": {},\n",
        report.ignored.read_failed
    ));
    out.push_str(&format!(
        "      \"scan_errors\": {}\n",
        report.ignored.scan_errors
    ));
    out.push_str("    }\n  },\n");
    out
}

fn render_json(report: &Report, mode: RenderMode) -> String {
    let names = &report.tokenizers;
    let mut out = json_header(report);

    let totals = report.token_totals();
    match mode {
        RenderMode::ByFile => {
            out.push_str("  \"files\": {");
            if report.files.is_empty() {
                out.push_str("},\n");
            } else {
                out.push('\n');
                for (index, file) in report.files.iter().enumerate() {
                    out.push_str(&json_file_object(file, names, "    "));
                    if index + 1 < report.files.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str("  },\n");
            }
            out.push_str(&json_sum_object(report.text_files(), &totals, names, "  "));
        }
        RenderMode::ByLang => {
            for row in &report.rows {
                out.push_str(&json_language_object(
                    &row.language,
                    row.files,
                    &row.tokens,
                    names,
                    "  ",
                ));
                out.push_str(",\n");
            }
            out.push_str(&json_sum_object(report.text_files(), &totals, names, "  "));
        }
        RenderMode::ByFileByLang => {
            let files = files_in_language_order(report);
            out.push_str("  \"by_file\": {");
            if files.is_empty() {
                out.push_str("},\n");
            } else {
                out.push('\n');
                for (index, file) in files.iter().enumerate() {
                    out.push_str(&json_file_object(file, names, "    "));
                    if index + 1 < files.len() {
                        out.push(',');
                    }
                    out.push('\n');
                }
                out.push_str("  },\n");
            }
            out.push_str("  \"by_lang\": {\n");
            for row in &report.rows {
                out.push_str(&json_language_object(
                    &row.language,
                    row.files,
                    &row.tokens,
                    names,
                    "    ",
                ));
                out.push_str(",\n");
            }
            out.push_str(&json_sum_object(
                report.text_files(),
                &totals,
                names,
                "    ",
            ));
            out.push_str("\n  }");
        }
    }
    out.push_str("\n}\n");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_report() -> Report {
        Report {
            tokenizers: vec!["alpha".to_string(), "beta".to_string()],
            rows: vec![
                LanguageRow {
                    language: "Go".to_string(),
                    files: 2,
                    tokens: vec![100, 200],
                },
                LanguageRow {
                    language: "Rust".to_string(),
                    files: 1,
                    tokens: vec![100, 50],
                },
                LanguageRow {
                    language: "C".to_string(),
                    files: 1,
                    tokens: vec![10, 20],
                },
            ],
            files: vec![
                FileRow {
                    path: "src/a.go".to_string(),
                    language: "Go".to_string(),
                    tokens: vec![40, 80],
                },
                FileRow {
                    path: "src/b.go".to_string(),
                    language: "Go".to_string(),
                    tokens: vec![60, 120],
                },
                FileRow {
                    path: "src/c.rs".to_string(),
                    language: "Rust".to_string(),
                    tokens: vec![100, 50],
                },
                FileRow {
                    path: "src/d.c".to_string(),
                    language: "C".to_string(),
                    tokens: vec![10, 20],
                },
            ],
            ignored: Ignored {
                binary: 1,
                too_large: 1,
                read_failed: 0,
                scan_errors: 0,
            },
        }
    }

    const FILES_LINE: &str =
        "Files: 4 text, 2 ignored (binary: 1, too large: 1, read failed: 0, scan errors: 0)";
    const TOKENS_LINE: &str = "Tokens: alpha 210, beta 270";

    #[test]
    fn report_totals_add_up() {
        let report = sample_report();
        assert_eq!(report.text_files(), 4);
        assert_eq!(report.token_totals(), vec![210, 270]);
        assert_eq!(report.ignored.total(), 2);
    }

    #[test]
    fn cloc_output_is_an_aligned_plain_text_table() {
        let output = render(Format::Cloc, &sample_report(), false);
        assert!(output.ends_with('\n'));
        let lines: Vec<&str> = output.trim_end_matches('\n').split('\n').collect();
        assert_eq!(lines[0], FILES_LINE);
        assert_eq!(lines[1], TOKENS_LINE);
        assert_eq!(lines[2], "");
        assert_eq!(lines[3], "Language  files  tokens(alpha)  tokens(beta)");
        let width = lines[3].chars().count();
        assert_eq!(lines[4], "-".repeat(width));
        for line in &lines[3..] {
            assert_eq!(
                line.chars().count(),
                width,
                "line {line:?} should align to the table width"
            );
        }
        let cells = |line: &str| {
            line.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(cells(lines[5]), vec!["Go", "2", "100", "200"]);
        assert_eq!(cells(lines[6]), vec!["Rust", "1", "100", "50"]);
        assert_eq!(cells(lines[7]), vec!["C", "1", "10", "20"]);
        assert_eq!(cells(lines[8]), vec!["SUM", "4", "210", "270"]);
        assert!(!output.contains('\u{1b}'), "no ANSI escapes");
    }

    #[test]
    fn cloc_numeric_columns_are_right_aligned() {
        let output = render(Format::Cloc, &sample_report(), false);
        let lines: Vec<&str> = output.lines().collect();
        // SUM ends at the right edge of the table.
        let sum = lines.last().expect("SUM line");
        let header = lines[3];
        assert_eq!(sum.chars().count(), header.chars().count());
        assert!(sum.ends_with("270"));
        let go = lines
            .iter()
            .find(|line| line.starts_with("Go"))
            .expect("Go row");
        assert!(go.ends_with("200"));
        assert!(
            go.starts_with("Go      "),
            "language column pads to width 8"
        );
    }

    #[test]
    fn cloc_by_file_lists_each_file_and_a_language_column() {
        let output = render(Format::Cloc, &sample_report(), true);
        let lines: Vec<&str> = output.trim_end_matches('\n').split('\n').collect();
        assert_eq!(lines[0], FILES_LINE);
        assert_eq!(lines[1], TOKENS_LINE);
        assert_eq!(lines[2], "");
        assert!(lines[3].starts_with("File"), "header: {:?}", lines[3]);
        assert!(lines[3].contains("Language"));
        assert!(lines[3].ends_with("tokens(alpha)  tokens(beta)"));
        let width = lines[3].chars().count();
        for line in &lines[3..] {
            assert_eq!(line.chars().count(), width, "line: {line:?}");
        }
        let cells = |line: &str| {
            line.split_whitespace()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(cells(lines[5]), vec!["src/a.go", "Go", "40", "80"]);
        assert_eq!(cells(lines[6]), vec!["src/b.go", "Go", "60", "120"]);
        assert_eq!(cells(lines[7]), vec!["src/c.rs", "Rust", "100", "50"]);
        assert_eq!(cells(lines[8]), vec!["src/d.c", "C", "10", "20"]);
        assert_eq!(cells(lines[9]), vec!["SUM", "210", "270"]);
        assert!(output.contains("Go") && output.contains("Language"));
    }

    #[test]
    fn markdown_output_has_pipe_table_and_same_summary() {
        let output = render(Format::Markdown, &sample_report(), false);
        assert!(output.contains(&format!("{FILES_LINE}\n\n{TOKENS_LINE}\n\n")));
        assert!(output.contains("| Language | files | tokens(alpha) | tokens(beta) |"));
        assert!(output.contains("| --- | ---: | ---: | ---: |"));
        assert!(output.contains("| Go | 2 | 100 | 200 |"));
        assert!(output.contains("| Rust | 1 | 100 | 50 |"));
        assert!(output.contains("| C | 1 | 10 | 20 |"));
        assert!(output.contains("| SUM | 4 | 210 | 270 |"));
        assert!(output.ends_with('\n'));
    }

    #[test]
    fn markdown_by_file_has_file_and_language_columns() {
        let output = render(Format::Markdown, &sample_report(), true);
        assert!(output.contains("| File | Language | tokens(alpha) | tokens(beta) |"));
        assert!(output.contains("| --- | --- | ---: | ---: |"));
        assert!(output.contains("| src/a.go | Go | 40 | 80 |"));
        assert!(output.contains("| src/c.rs | Rust | 100 | 50 |"));
        assert!(output.contains("| SUM |  | 210 | 270 |"));
        assert!(output.ends_with('\n'));
    }

    #[test]
    fn html_output_is_a_simple_table_with_same_summary() {
        let output = render(Format::Html, &sample_report(), false);
        assert!(output.contains(&format!("<p>{FILES_LINE}</p>")));
        assert!(output.contains(&format!("<p>{TOKENS_LINE}</p>")));
        assert!(output.starts_with("<p>Files: 4 text"));
        assert!(output.contains("<table>\n<thead>\n<tr><th>Language</th>"));
        assert!(output.contains("<th style=\"text-align:right\">files</th>"));
        assert!(output.contains("<th style=\"text-align:right\">tokens(alpha)</th>"));
        assert!(output.contains(
            "<td>Go</td><td style=\"text-align:right\">2</td><td style=\"text-align:right\">100</td><td style=\"text-align:right\">200</td>"
        ));
        assert!(output.contains(
            "<td>SUM</td><td style=\"text-align:right\">4</td><td style=\"text-align:right\">210</td><td style=\"text-align:right\">270</td>"
        ));
        assert!(output.contains("</tbody>\n</table>"));
        assert!(output.ends_with('\n'));
    }

    #[test]
    fn html_by_file_has_file_and_language_columns() {
        let output = render(Format::Html, &sample_report(), true);
        assert!(output.contains("<th>File</th><th>Language</th>"));
        assert!(output.contains(
            "<td>src/a.go</td><td>Go</td><td style=\"text-align:right\">40</td><td style=\"text-align:right\">80</td>"
        ));
        assert!(output.contains(
            "<td>SUM</td><td></td><td style=\"text-align:right\">210</td><td style=\"text-align:right\">270</td>"
        ));
    }

    #[test]
    fn csv_output_has_cloc_style_columns_and_sum() {
        let output = render(Format::Csv, &sample_report(), false);
        assert_eq!(
            output.lines().next(),
            Some("files,language,tokens(alpha),tokens(beta)")
        );
        assert!(output.contains("2,Go,100,200\n"));
        assert!(output.contains("1,Rust,100,50\n"));
        assert!(output.contains("4,SUM,210,270\n"));
        assert!(output.ends_with('\n'));

        let by_file = render(Format::Csv, &sample_report(), true);
        assert_eq!(
            by_file.lines().next(),
            Some("language,filename,tokens(alpha),tokens(beta)")
        );
        assert!(by_file.contains("Go,src/a.go,40,80\n"));
        assert!(by_file.contains("Rust,src/c.rs,100,50\n"));
        assert!(by_file.contains("SUM,,210,270\n"));
    }

    #[test]
    fn csv_quotes_commas_quotes_and_newlines() {
        let report = Report {
            tokenizers: vec!["a,b".to_string()],
            rows: vec![LanguageRow {
                language: "Lang,\"x\"".to_string(),
                files: 1,
                tokens: vec![7],
            }],
            files: vec![FileRow {
                path: "a,b\"c.go".to_string(),
                language: "Go".to_string(),
                tokens: vec![7],
            }],
            ignored: Ignored::default(),
        };
        let language = render(Format::Csv, &report, false);
        assert!(
            language.starts_with("files,language,\"tokens(a,b)\"\n"),
            "{language:?}"
        );
        assert!(
            language.contains("1,\"Lang,\"\"x\"\"\",7\n"),
            "{language:?}"
        );
        let by_file = render(Format::Csv, &report, true);
        assert!(by_file.contains("Go,\"a,b\"\"c.go\",7\n"), "{by_file:?}");
    }

    #[test]
    fn json_output_uses_header_languages_and_sum() {
        let output = render(Format::Json, &sample_report(), false);
        assert!(output.starts_with("{\n  \"header\": {\n"), "{output}");
        let value: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(value["header"]["tkoc_version"], VERSION);
        assert_eq!(value["header"]["n_files"], 4);
        assert_eq!(value["header"]["n_ignored"], 2);
        assert_eq!(value["header"]["tokenizers"][0], "alpha");
        assert_eq!(value["Go"]["nFiles"], 2);
        assert_eq!(value["Go"]["tokens"]["alpha"], 100);
        assert_eq!(value["Go"]["tokens"]["beta"], 200);
        assert_eq!(value["SUM"]["nFiles"], 4);
        assert_eq!(value["SUM"]["tokens"]["alpha"], 210);
        assert!(value.get("files").is_none());
        assert!(output.ends_with("\n"));
    }

    #[test]
    fn json_by_file_has_files_object_and_sum() {
        let output = render(Format::Json, &sample_report(), true);
        let value: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(value["files"]["src/a.go"]["language"], "Go");
        assert_eq!(value["files"]["src/a.go"]["tokens"]["alpha"], 40);
        assert_eq!(value["files"]["src/b.go"]["tokens"]["beta"], 120);
        assert_eq!(value["SUM"]["nFiles"], 4);
        assert_eq!(value["SUM"]["tokens"]["beta"], 270);
        assert!(value.get("Go").is_none());
    }

    fn grouped_sample_report() -> Report {
        Report {
            tokenizers: vec!["alpha".to_string(), "beta".to_string()],
            // Go sorts before C by the language order used in reports.
            rows: vec![
                LanguageRow {
                    language: "Go".to_string(),
                    files: 1,
                    tokens: vec![40, 80],
                },
                LanguageRow {
                    language: "C".to_string(),
                    files: 1,
                    tokens: vec![10, 20],
                },
            ],
            // By-file order is global path order, which puts C first.
            files: vec![
                FileRow {
                    path: "a.c".to_string(),
                    language: "C".to_string(),
                    tokens: vec![10, 20],
                },
                FileRow {
                    path: "b.go".to_string(),
                    language: "Go".to_string(),
                    tokens: vec![40, 80],
                },
            ],
            ignored: Ignored::default(),
        }
    }

    #[test]
    fn by_file_by_lang_cloc_outputs_grouped_files_then_languages() {
        let output = render_mode(
            Format::Cloc,
            &grouped_sample_report(),
            RenderMode::ByFileByLang,
        );
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(
            lines[0],
            "Files: 2 text, 0 ignored (binary: 0, too large: 0, read failed: 0, scan errors: 0)"
        );
        assert_eq!(lines[1], "Tokens: alpha 50, beta 100");
        assert_eq!(lines[2], "");
        assert!(lines[3].starts_with("File"), "{:?}", lines[3]);
        let file_header = output.find("File ").expect("file table");
        let b_go = output.find("b.go").expect("b.go");
        let a_c = output.find("a.c").expect("a.c");
        let language_header = output.find("Language  files").expect("language table");
        assert!(
            file_header < b_go && b_go < a_c,
            "files follow language order"
        );
        assert!(
            a_c < language_header,
            "language table follows the file table"
        );
        assert_eq!(output.matches("\nSUM").count(), 2, "a SUM row per table");
    }

    #[test]
    fn by_file_by_lang_markdown_and_html_contain_both_tables() {
        let report = grouped_sample_report();
        let markdown = render_mode(Format::Markdown, &report, RenderMode::ByFileByLang);
        assert!(markdown.contains("| File | Language | tokens(alpha) | tokens(beta) |"));
        assert!(markdown.contains("| Language | files | tokens(alpha) | tokens(beta) |"));
        let b_go = markdown.find("| b.go | Go | 40 | 80 |").expect("file row");
        let a_c = markdown.find("| a.c | C | 10 | 20 |").expect("file row");
        assert!(b_go < a_c, "markdown files follow language order");
        assert!(markdown.contains("| Go | 1 | 40 | 80 |"));
        assert!(markdown.contains("| C | 1 | 10 | 20 |"));

        let html = render_mode(Format::Html, &report, RenderMode::ByFileByLang);
        assert_eq!(html.matches("<table>").count(), 2);
        assert_eq!(html.matches("<thead>").count(), 2);
        assert!(html.contains("<th>File</th><th>Language</th>"));
        assert!(html.contains("<th>Language</th><th style=\"text-align:right\">files</th>"));
        assert!(html.find("<td>b.go</td>").unwrap() < html.find("<td>a.c</td>").unwrap());
    }

    #[test]
    fn by_file_by_lang_csv_has_file_block_then_language_block() {
        let output = render_mode(
            Format::Csv,
            &grouped_sample_report(),
            RenderMode::ByFileByLang,
        );
        let lines: Vec<&str> = output.lines().collect();
        assert_eq!(lines[0], "language,filename,tokens(alpha),tokens(beta)");
        assert_eq!(lines[1], "Go,b.go,40,80");
        assert_eq!(lines[2], "C,a.c,10,20");
        assert_eq!(lines[3], "SUM,,50,100");
        assert_eq!(lines[4], "files,language,tokens(alpha),tokens(beta)");
        assert_eq!(lines[5], "1,Go,40,80");
        assert_eq!(lines[6], "1,C,10,20");
        assert_eq!(lines[7], "2,SUM,50,100");
        assert!(output.ends_with('\n'));
    }

    #[test]
    fn by_file_by_lang_json_has_by_file_and_by_lang_objects() {
        let report = grouped_sample_report();
        let output = render_mode(Format::Json, &report, RenderMode::ByFileByLang);
        let value: serde_json::Value = serde_json::from_str(&output).expect("valid JSON");
        assert_eq!(value["by_file"]["b.go"]["language"], "Go");
        assert_eq!(value["by_file"]["b.go"]["tokens"]["alpha"], 40);
        assert_eq!(value["by_file"]["a.c"]["tokens"]["beta"], 20);
        assert_eq!(value["by_lang"]["Go"]["nFiles"], 1);
        assert_eq!(value["by_lang"]["Go"]["tokens"]["beta"], 80);
        assert_eq!(value["by_lang"]["C"]["tokens"]["alpha"], 10);
        assert_eq!(value["by_lang"]["SUM"]["nFiles"], 2);
        assert_eq!(value["by_lang"]["SUM"]["tokens"]["alpha"], 50);
        assert!(value.get("files").is_none());
        assert!(value.get("Go").is_none());
        // Raw text order: b.go before a.c in by_file, Go before C, SUM last.
        let by_file = output.find("\"by_file\"").unwrap();
        let by_lang = output.find("\"by_lang\"").unwrap();
        let b_go = output.find("\"b.go\"").unwrap();
        let a_c = output.find("\"a.c\"").unwrap();
        assert!(by_file < b_go && b_go < a_c && a_c < by_lang);
        let go = output[by_lang..].find("\"Go\":").unwrap() + by_lang;
        let c = output[by_lang..].find("\"C\":").unwrap() + by_lang;
        let sum = output[by_lang..].find("\"SUM\":").unwrap() + by_lang;
        assert!(go < c && c < sum);
        assert!(output.ends_with('\n'));
    }

    #[test]
    fn by_file_by_lang_handles_an_empty_report() {
        let report = Report {
            tokenizers: vec!["alpha".to_string()],
            rows: Vec::new(),
            files: Vec::new(),
            ignored: Ignored::default(),
        };
        let json: serde_json::Value = serde_json::from_str(&render_mode(
            Format::Json,
            &report,
            RenderMode::ByFileByLang,
        ))
        .expect("JSON");
        assert!(json["by_file"].as_object().expect("object").is_empty());
        assert_eq!(json["by_lang"]["SUM"]["nFiles"], 0);
        let csv = render_mode(Format::Csv, &report, RenderMode::ByFileByLang);
        assert_eq!(
            csv,
            "language,filename,tokens(alpha)\nSUM,,0\nfiles,language,tokens(alpha)\n0,SUM,0\n"
        );
    }

    #[test]
    fn empty_json_and_csv_still_render_sum() {
        let report = Report {
            tokenizers: vec!["alpha".to_string()],
            rows: Vec::new(),
            files: Vec::new(),
            ignored: Ignored {
                binary: 2,
                ..Ignored::default()
            },
        };
        let json: serde_json::Value =
            serde_json::from_str(&render(Format::Json, &report, false)).expect("JSON");
        assert_eq!(json["header"]["n_files"], 0);
        assert_eq!(json["header"]["n_ignored"], 2);
        assert_eq!(json["SUM"]["nFiles"], 0);
        assert_eq!(json["SUM"]["tokens"]["alpha"], 0);
        let by_file_json: serde_json::Value =
            serde_json::from_str(&render(Format::Json, &report, true)).expect("JSON");
        assert!(by_file_json["files"]
            .as_object()
            .expect("files object")
            .is_empty());
        let csv = render(Format::Csv, &report, false);
        assert_eq!(csv, "files,language,tokens(alpha)\n0,SUM,0\n");
    }

    #[test]
    fn markdown_and_html_escape_tokenizer_names_and_languages() {
        let report = Report {
            tokenizers: vec!["a|b<c>&d".to_string()],
            rows: vec![LanguageRow {
                language: "X<Y".to_string(),
                files: 1,
                tokens: vec![7],
            }],
            files: Vec::new(),
            ignored: Ignored::default(),
        };
        let markdown = render(Format::Markdown, &report, false);
        assert!(markdown.contains("tokens(a\\|b&lt;c&gt;&amp;d)"));
        assert!(markdown.contains("| X&lt;Y | 1 | 7 |"));
        assert!(markdown.contains("Tokens: a\\|b&lt;c&gt;&amp;d 7"));
        let html = render(Format::Html, &report, false);
        assert!(html.contains("tokens(a|b&lt;c&gt;&amp;d)"));
        assert!(html.contains("<td>X&lt;Y</td>"));
        assert!(html.contains("Tokens: a|b&lt;c&gt;&amp;d 7"));
    }

    #[test]
    fn control_characters_in_names_do_not_break_rows() {
        let report = Report {
            tokenizers: vec!["a\nb\tc".to_string()],
            rows: vec![LanguageRow {
                language: "Lang\nX".to_string(),
                files: 1,
                tokens: vec![3],
            }],
            files: vec![FileRow {
                path: "file\nname.go".to_string(),
                language: "Lang\nX".to_string(),
                tokens: vec![3],
            }],
            ignored: Ignored::default(),
        };
        let cloc = render(Format::Cloc, &report, false);
        assert!(cloc.contains("tokens(a b c)"));
        assert!(!cloc.contains("Lang\nX"));
        let rows: Vec<&str> = cloc.lines().skip(4).collect();
        assert!(rows.iter().all(|line| !line.is_empty()));
        let markdown = render(Format::Markdown, &report, false);
        assert!(markdown.contains("| Lang X | 1 | 3 |"));
        let by_file = render(Format::Cloc, &report, true);
        assert!(by_file.contains("file name.go"));
        assert!(!by_file.contains("file\nname.go"));
    }

    #[test]
    fn empty_language_table_still_renders_sum_and_summary() {
        let report = Report {
            tokenizers: vec!["alpha".to_string()],
            rows: Vec::new(),
            files: Vec::new(),
            ignored: Ignored {
                binary: 2,
                ..Ignored::default()
            },
        };
        let cloc = render(Format::Cloc, &report, false);
        assert!(cloc.contains("Files: 0 text, 2 ignored"));
        assert!(cloc.contains("Tokens: alpha 0"));
        assert!(cloc.contains("Language  files  tokens(alpha)"));
        assert!(cloc.contains("SUM           0              0"));
        let markdown = render(Format::Markdown, &report, false);
        assert!(markdown.contains("| SUM | 0 | 0 |"));
        let html = render(Format::Html, &report, false);
        assert!(html.contains("<td>SUM</td><td style=\"text-align:right\">0</td>"));
    }
}
