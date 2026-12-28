//! WASI CLI implementation (also the shared `_start` entry point).
//!
//! The CLI is single-threaded.  It walks the requested files/directories (or
//! reads the git index for `--vcs=git`), reads each candidate once, classifies
//! it with the shared core logic, counts it with every requested tokenizer,
//! and renders a language or per-file report.

mod args;
mod help;
mod info;
mod interactive;
mod mcp;
mod remote;
mod report;
mod scan;
mod vcs;

use crate::analyze;
use crate::tokenizer::{self, Tokenizer};
use args::{Command, Options, VERSION};
use report::{FileRow, Ignored, LanguageRow, Report};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

/// CLI entry point: returns the process exit code.
pub fn run() -> i32 {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args::parse_args(&args) {
        Ok(Command::Help) => {
            print!("{}", args::help_text());
            0
        }
        Ok(Command::Version) => {
            println!("tkoc v {VERSION}");
            0
        }
        Ok(Command::Info { lang, ext }) => {
            // cloc prints the extension table before the language table when
            // both switches are given.
            if let Some(filter) = &ext {
                print!("{}", info::show_ext(Some(filter)));
            }
            if let Some(filter) = &lang {
                print!("{}", info::show_lang(Some(filter)));
            }
            0
        }
        Ok(Command::Run(options)) => execute(&options),
        Ok(Command::Mcp) => mcp::run(),
        Err(error) => {
            eprintln!("tkoc: {error}");
            eprintln!();
            // cloc's brief_usage style: a short usage reminder plus the
            // pointer to --help, not the full long_usage text.
            eprint!("{}", args::brief_usage());
            2
        }
    }
}

/// Exit code for a parsed invocation.
fn execute(options: &Options) -> i32 {
    let tokenizers = match load_tokenizers(&options.tokenizers) {
        Ok(tokenizers) => tokenizers,
        Err(error) => {
            // Fatal errors are always shown, even with --quiet.
            eprintln!("tkoc: {error}");
            return 1;
        }
    };
    match run_with(options, &tokenizers) {
        Ok(output) => {
            if !options.quiet {
                for warning in &output.warnings {
                    eprintln!("tkoc: warning: {warning}");
                }
            }
            if let Some(path) = &options.out {
                if let Err(error) = fs::write(path, &output.rendered) {
                    eprintln!("tkoc: failed to write report file {path}: {error}");
                    return 1;
                }
            } else {
                print!("{}", output.rendered);
            }
            0
        }
        Err(error) => {
            eprintln!("tkoc: {error}");
            1
        }
    }
}

/// Tokenizer interface used for counting.  An abstraction point so the CLI flow
/// can be tested without loading real tokenizer files.
trait TokenCounter {
    fn count(&self, data: &[u8]) -> usize;
}

impl TokenCounter for Tokenizer {
    fn count(&self, data: &[u8]) -> usize {
        Tokenizer::count(self, data)
    }
}

/// A loaded tokenizer together with the column name shown in the table.
struct NamedTokenizer {
    name: String,
    counter: Box<dyn TokenCounter>,
}

/// Resolves a `--tokenizer` value to a readable file.
///
/// An existing path is used directly.  Otherwise the tokenizer file is looked
/// up under `alias_dir` (the CLI sets `./tokenizers`), preferring the
/// compressed `<spec>.json.gz` asset and accepting old `.json` aliases too.
fn resolve_tokenizer(spec: &str) -> Result<PathBuf, String> {
    resolve_tokenizer_in(spec, Path::new("tokenizers"))
}

fn resolve_tokenizer_in(spec: &str, alias_dir: &Path) -> Result<PathBuf, String> {
    let direct = Path::new(spec);
    if direct.exists() {
        let metadata = fs::metadata(direct)
            .map_err(|error| format!("cannot access tokenizer {spec}: {error}"))?;
        if !metadata.is_file() {
            return Err(format!("tokenizer path is not a file: {spec}"));
        }
        return Ok(direct.to_path_buf());
    }
    let names: Vec<String> = if spec.ends_with(".json.gz") {
        vec![spec.to_string()]
    } else if spec.ends_with(".json") {
        vec![spec.to_string(), format!("{spec}.gz")]
    } else {
        vec![format!("{spec}.json.gz"), format!("{spec}.json")]
    };
    let candidates: Vec<PathBuf> = names.iter().map(|name| alias_dir.join(name)).collect();
    if let Some(alias) = candidates.iter().find(|path| path.is_file()) {
        return Ok(alias.clone());
    }
    if let Some(alias) = catalog_alias(spec, alias_dir) {
        return Ok(alias);
    }
    Err(format!(
        "tokenizer not found: {spec} (also looked for {})",
        candidates
            .iter()
            .map(|path| path.display().to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// Resolve a model id that shares its tokenizer file with another catalog
/// entry. The catalog next to the tokenizer files is authoritative for this.
fn catalog_alias(spec: &str, alias_dir: &Path) -> Option<PathBuf> {
    let data = fs::read(alias_dir.join("catalog.json")).ok()?;
    let catalog: remote::Catalog = serde_json::from_slice(&data).ok()?;
    let model = catalog.model_for_alias(spec)?;
    let file = Path::new(&model.path).file_name()?;
    let candidate = alias_dir.join(file);
    candidate.is_file().then_some(candidate)
}

/// Column label for a tokenizer: the alias the user asked for (with the
/// `.json.gz`/`.json` suffix stripped), or the file name for a path. This keeps
/// model entries that share a file distinct in reports. The resolved path is
/// only a fallback when the spec has no usable file name.
fn tokenizer_display_name(path: &Path, spec: &str) -> String {
    let spec_file = Path::new(spec)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let spec_name = spec_file
        .strip_suffix(".json.gz")
        .or_else(|| spec_file.strip_suffix(".json"))
        .unwrap_or(&spec_file);
    if !spec_name.is_empty() {
        return spec_name.to_string();
    }
    let file = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = file
        .strip_suffix(".json.gz")
        .or_else(|| file.strip_suffix(".json"))
        .unwrap_or(&file);
    if name.is_empty() {
        spec.to_string()
    } else {
        name.to_string()
    }
}

/// Makes repeated display names unique (`name`, `name#2`, ...) so JSON token
/// objects and table columns never collide when two tokenizer files share a
/// stem.
fn unique_display_name(base: &str, used: &mut BTreeSet<String>) -> String {
    if used.insert(base.to_string()) {
        return base.to_string();
    }
    let mut suffix = 2u64;
    loop {
        let candidate = format!("{base}#{suffix}");
        if used.insert(candidate.clone()) {
            return candidate;
        }
        suffix += 1;
    }
}

fn load_tokenizers(specs: &[String]) -> Result<Vec<NamedTokenizer>, String> {
    let specs = interactive::expand(specs)?;
    let mut loaded = Vec::with_capacity(specs.len());
    let mut used_names = BTreeSet::new();
    for spec in &specs {
        // Local files win (direct paths and the ./tokenizers alias, which also
        // keeps offline/mapped setups working). A missing alias falls back to
        // the site; a direct path that exists but is invalid is reported as-is.
        let (label, base, data) = if remote::is_url(spec) {
            let url = spec.clone();
            let base = remote::display_name(spec, &url);
            let data = remote::fetch_with_progress(&url, &base).map_err(|error| {
                format!("failed to download tokenizer {url}: {error}")
            })?;
            (url.clone(), base, data)
        } else {
            match resolve_tokenizer(spec) {
                Ok(path) => {
                    let data = fs::read(&path).map_err(|error| {
                        format!("failed to read tokenizer {}: {error}", path.display())
                    })?;
                    (
                        path.display().to_string(),
                        tokenizer_display_name(&path, spec),
                        data,
                    )
                }
                Err(local_error) => {
                    if Path::new(spec).exists() {
                        return Err(local_error);
                    }
                    let url = remote::resolved_tokenizer_url(spec);
                    let base = remote::display_name(spec, &url);
                    let data = remote::fetch_with_progress(&url, &base).map_err(|remote_error| {
                        format!("{local_error}; remote fetch from {url} failed: {remote_error}")
                    })?;
                    (url, base, data)
                }
            }
        };
        let name = unique_display_name(&base, &mut used_names);
        let tokenizer = tokenizer::load(&name, &data)
            .map_err(|error| format!("failed to load tokenizer {label}: {error}"))?;
        loaded.push(NamedTokenizer {
            name,
            counter: Box::new(tokenizer),
        });
    }
    Ok(loaded)
}

struct RunOutput {
    rendered: String,
    warnings: Vec<String>,
}

fn run_with(options: &Options, tokenizers: &[NamedTokenizer]) -> Result<RunOutput, String> {
    let (report, warnings) = build_report(options, tokenizers)?;
    Ok(RunOutput {
        rendered: report::render_mode(options.format, &report, report_mode(options)),
        warnings,
    })
}

/// `--by-file-by-lang` wins when both report switches are present, matching
/// cloc's branch order.
fn report_mode(options: &Options) -> report::RenderMode {
    if options.by_file_by_lang {
        report::RenderMode::ByFileByLang
    } else if options.by_file {
        report::RenderMode::ByFile
    } else {
        report::RenderMode::ByLang
    }
}

/// Counts candidate files with every tokenizer and builds the sorted report.
fn build_report(
    options: &Options,
    tokenizers: &[NamedTokenizer],
) -> Result<(Report, Vec<String>), String> {
    let collection = scan::collect_files(options)?;
    let mut ignored = collection.ignored;
    let mut warnings = collection.warnings;
    let names: Vec<String> = tokenizers
        .iter()
        .map(|tokenizer| tokenizer.name.clone())
        .collect();
    let mut accumulator = Accumulator::new(names);

    for path in &collection.files {
        let data = match fs::read(path) {
            Ok(data) => data,
            Err(error) => {
                ignored.read_failed += 1;
                warnings.push(format!("failed to read {path}: {error}"));
                continue;
            }
        };
        if scan::exceeds_file_limit(data.len() as u64, options) {
            ignored.too_large += 1;
            warnings.push(format!(
                "skipped {path}: larger than {}",
                scan::file_limit_label(options)
            ));
            continue;
        }
        let classification = analyze::classify(path, &data);
        if classification.binary {
            ignored.binary += 1;
            continue;
        }
        // Language filters need the detected language, so they run here
        // rather than in the walker.  Filtered files are excluded silently.
        if !language_selected(&classification.language, options) {
            continue;
        }
        let counts: Vec<u64> = tokenizers
            .iter()
            .map(|tokenizer| tokenizer.counter.count(&data) as u64)
            .collect();
        accumulator.add(path, &classification.language, &counts);
    }

    let report = accumulator.finish(ignored);
    Ok((report, warnings))
}

/// cloc treats --include-lang and --exclude-lang as case-insensitive; the
/// parser stores the requested names lowercase.  A language present in both
/// lists is excluded (cloc checks include first, then exclude).
fn language_selected(language: &str, options: &Options) -> bool {
    if options.include_langs.is_empty() && options.exclude_langs.is_empty() {
        return true;
    }
    let lower = language.to_lowercase();
    if !options.include_langs.is_empty()
        && !options.include_langs.iter().any(|wanted| wanted == &lower)
    {
        return false;
    }
    !options
        .exclude_langs
        .iter()
        .any(|excluded| excluded == &lower)
}

struct Accumulator {
    names: Vec<String>,
    rows: BTreeMap<String, LanguageRow>,
    files: Vec<FileRow>,
}

impl Accumulator {
    fn new(names: Vec<String>) -> Self {
        Accumulator {
            names,
            rows: BTreeMap::new(),
            files: Vec::new(),
        }
    }

    fn add(&mut self, path: &str, language: &str, counts: &[u64]) {
        let tokenizer_count = self.names.len();
        let row = self
            .rows
            .entry(language.to_string())
            .or_insert_with(|| LanguageRow {
                language: language.to_string(),
                files: 0,
                tokens: vec![0; tokenizer_count],
            });
        row.files += 1;
        for (slot, value) in row.tokens.iter_mut().zip(counts.iter()) {
            *slot += *value;
        }
        self.files.push(FileRow {
            path: path.to_string(),
            language: language.to_string(),
            tokens: counts.to_vec(),
        });
    }

    fn finish(mut self, ignored: Ignored) -> Report {
        let mut rows: Vec<LanguageRow> = self.rows.into_values().collect();
        // Deterministic order: tokens under the first tokenizer descending,
        // then language name ascending.  Ties therefore resolve the same way
        // on every run and host.
        rows.sort_by(|left, right| {
            let left_tokens = left.tokens.first().copied().unwrap_or(0);
            let right_tokens = right.tokens.first().copied().unwrap_or(0);
            right_tokens
                .cmp(&left_tokens)
                .then_with(|| left.language.cmp(&right.language))
        });
        // --by-file order: path ascending (byte order), independent of the
        // language sort and of the tokenizer totals.
        self.files.sort_by(|left, right| left.path.cmp(&right.path));
        Report {
            tokenizers: self.names,
            rows,
            files: self.files,
            ignored,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::args::Format;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let mut path = std::env::temp_dir();
            path.push(format!(
                "tkoc-cli-test-{tag}-{}-{}",
                std::process::id(),
                NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).expect("create temp dir");
            TempDir { path }
        }

        fn path(&self) -> &Path {
            &self.path
        }

        fn join(&self, relative: &str) -> PathBuf {
            self.path.join(relative)
        }

        fn write(&self, relative: &str, contents: &[u8]) {
            let path = self.join(relative);
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).expect("create parent");
            }
            fs::write(path, contents).expect("write file");
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    struct FakeCounter {
        factor: usize,
    }

    impl TokenCounter for FakeCounter {
        fn count(&self, data: &[u8]) -> usize {
            data.len() * self.factor
        }
    }

    fn fake(name: &str, factor: usize) -> NamedTokenizer {
        NamedTokenizer {
            name: name.to_string(),
            counter: Box::new(FakeCounter { factor }),
        }
    }

    fn options(paths: Vec<String>) -> Options {
        Options {
            paths,
            tokenizers: vec!["alpha".to_string(), "beta".to_string()],
            ..Options::default()
        }
    }

    /// A tree with gitignored, binary, hidden and nested files.
    fn counting_tree() -> TempDir {
        let dir = TempDir::new("counting");
        dir.write(".gitignore", b"skip.go\n");
        dir.write("main.go", b"package main\n");
        dir.write("notes.txt", b"hello");
        dir.write("skip.go", b"package skip\n");
        dir.write("dir/doc.md", b"docs");
        dir.write("bin.dat", b"abc\0def");
        dir
    }

    #[test]
    fn counts_text_per_tokenizer_and_aggregates_by_language() {
        let dir = counting_tree();
        let options = options(vec![dir.path().to_string_lossy().into_owned()]);
        let tokenizers = vec![fake("alpha", 1), fake("beta", 2)];
        let (report, warnings) = build_report(&options, &tokenizers).expect("report");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(report.tokenizers, vec!["alpha", "beta"]);
        assert_eq!(report.text_files(), 4);
        assert_eq!(report.token_totals(), vec![30, 60]);
        assert_eq!(report.ignored.binary, 1);
        assert_eq!(report.ignored.total(), 1);
        assert_eq!(
            report.rows,
            vec![
                LanguageRow {
                    language: "Go".to_string(),
                    files: 1,
                    tokens: vec![13, 26],
                },
                LanguageRow {
                    language: "Other".to_string(),
                    files: 2,
                    tokens: vec![13, 26],
                },
                LanguageRow {
                    language: "Markdown".to_string(),
                    files: 1,
                    tokens: vec![4, 8],
                },
            ]
        );
        let file_paths: Vec<&str> = report.files.iter().map(|file| file.path.as_str()).collect();
        let root = dir.path().to_string_lossy();
        assert_eq!(
            file_paths,
            vec![
                format!("{root}/.gitignore"),
                format!("{root}/dir/doc.md"),
                format!("{root}/main.go"),
                format!("{root}/notes.txt"),
            ]
        );
    }

    #[test]
    fn run_with_renders_summary_and_table() {
        let dir = counting_tree();
        let options = options(vec![dir.path().to_string_lossy().into_owned()]);
        let tokenizers = vec![fake("alpha", 1), fake("beta", 2)];
        let output = run_with(&options, &tokenizers).expect("run");
        assert!(output.warnings.is_empty(), "{:?}", output.warnings);
        assert!(output.rendered.starts_with(
            "Files: 4 text, 1 ignored (binary: 1, too large: 0, read failed: 0, scan errors: 0)\n"
        ));
        assert!(output.rendered.contains("Tokens: alpha 30, beta 60\n"));
        assert!(output.rendered.contains("Go"));
        assert!(output.rendered.contains("SUM"));
        assert!(output.rendered.ends_with('\n'));
    }

    #[test]
    fn by_file_rendering_lists_every_counted_file_sorted_by_path() {
        let dir = counting_tree();
        let mut options = options(vec![dir.path().to_string_lossy().into_owned()]);
        options.by_file = true;
        let tokenizers = vec![fake("alpha", 1), fake("beta", 2)];
        let output = run_with(&options, &tokenizers).expect("run");
        let root = dir.path().to_string_lossy();
        let rows: Vec<&str> = output
            .rendered
            .lines()
            .filter(|line| {
                line.contains(".go")
                    || line.contains(".txt")
                    || line.contains(".md")
                    || line.contains(".gitignore")
            })
            .collect();
        assert_eq!(rows.len(), 4, "header/four rows expected: {rows:?}");
        let positions: Vec<usize> = [
            format!("{root}/.gitignore"),
            format!("{root}/dir/doc.md"),
            format!("{root}/main.go"),
            format!("{root}/notes.txt"),
        ]
        .iter()
        .map(|path| output.rendered.find(path).expect("path in output"))
        .collect();
        assert!(
            positions.windows(2).all(|pair| pair[0] < pair[1]),
            "{positions:?}"
        );
        assert!(output.rendered.contains("File"));
        assert!(output.rendered.contains("Language"));
        assert!(output.rendered.contains("tokens(alpha)"));
        assert!(output.rendered.contains("SUM"));
    }

    #[test]
    fn by_file_by_lang_renders_the_file_table_then_the_language_table() {
        let dir = counting_tree();
        let mut options = options(vec![dir.path().to_string_lossy().into_owned()]);
        options.by_file = true;
        options.by_file_by_lang = true;
        let tokenizers = vec![fake("alpha", 1), fake("beta", 2)];
        let output = run_with(&options, &tokenizers).expect("run");
        assert!(output.rendered.contains("File"));
        assert!(output.rendered.contains("Language  files"));
        let file_header = output.rendered.find("File").expect("file table");
        let language_header = output
            .rendered
            .find("Language  files")
            .expect("language table");
        assert!(
            file_header < language_header,
            "by-file-by-lang must start with the file table"
        );
        assert!(output.rendered.ends_with('\n'));
    }

    #[test]
    fn language_filters_are_case_insensitive_and_after_detection() {
        let dir = counting_tree();
        let tokenizers = vec![fake("alpha", 1)];
        let mut opts = options(vec![dir.path().to_string_lossy().into_owned()]);
        opts.include_langs = vec!["go".to_string(), "markdown".to_string()];
        let (report, _) = build_report(&opts, &tokenizers).expect("report");
        assert_eq!(report.text_files(), 2);
        assert_eq!(report.ignored.binary, 1, "binary is still ignored");
        let languages: Vec<&str> = report
            .rows
            .iter()
            .map(|row| row.language.as_str())
            .collect();
        assert_eq!(languages, vec!["Go", "Markdown"]);

        let mut opts = options(vec![dir.path().to_string_lossy().into_owned()]);
        opts.exclude_langs = vec!["go".to_string()];
        let (report, _) = build_report(&opts, &tokenizers).expect("report");
        assert_eq!(report.text_files(), 3);
        assert!(report.rows.iter().all(|row| row.language != "Go"));

        let mut opts = options(vec![dir.path().to_string_lossy().into_owned()]);
        opts.include_langs = vec!["go".to_string()];
        opts.exclude_langs = vec!["go".to_string()];
        let (report, _) = build_report(&opts, &tokenizers).expect("report");
        assert_eq!(report.text_files(), 0, "exclude wins over include");
        assert!(report.files.is_empty());
    }

    #[test]
    fn missing_path_is_a_runtime_error() {
        let dir = TempDir::new("missing-path");
        let missing = dir.join("nope").to_string_lossy().into_owned();
        let error =
            build_report(&options(vec![missing]), &[fake("alpha", 1)]).expect_err("expected error");
        assert!(error.contains("cannot access"), "{error:?}");
    }

    #[test]
    fn resolves_direct_paths_and_tokenizers_alias() {
        let dir = TempDir::new("resolve");
        dir.write("tokenizers/alias.json.gz", b"{}");
        dir.write("tokenizers/legacy.json", b"{}");
        dir.write("tokenizers/with.ext.json", b"{}");
        dir.write("tokenizers/shared-tokenizer.json.gz", b"{}");
        dir.write(
            "tokenizers/catalog.json",
            br#"{"providers":[{"models":[{"id":"shared-model","name":"shared-model","path":"tokenizers/shared-tokenizer.json.gz"}]}]}"#,
        );
        dir.write("custom.json", b"{}");
        let alias_dir = dir.join("tokenizers");
        assert_eq!(
            resolve_tokenizer_in("alias", &alias_dir).expect("alias"),
            alias_dir.join("alias.json.gz")
        );
        assert_eq!(
            resolve_tokenizer_in("alias.json", &alias_dir).expect("alias with ext"),
            alias_dir.join("alias.json.gz")
        );
        assert_eq!(
            resolve_tokenizer_in("legacy", &alias_dir).expect("legacy alias"),
            alias_dir.join("legacy.json")
        );
        assert_eq!(
            resolve_tokenizer_in("shared-model", &alias_dir).expect("catalog shared alias"),
            alias_dir.join("shared-tokenizer.json.gz")
        );
        assert_eq!(
            resolve_tokenizer_in("shared-model.json.gz", &alias_dir)
                .expect("catalog shared alias with extension"),
            alias_dir.join("shared-tokenizer.json.gz")
        );
        assert_eq!(
            resolve_tokenizer_in("with.ext.json", &alias_dir).expect("alias with dot"),
            alias_dir.join("with.ext.json")
        );
        let custom = dir.join("custom.json");
        assert_eq!(
            resolve_tokenizer_in(&custom.to_string_lossy(), &alias_dir).expect("direct"),
            custom
        );
        let error = resolve_tokenizer_in("absent", &alias_dir).expect_err("missing alias");
        assert!(error.contains("tokenizer not found"), "{error:?}");
        let error = resolve_tokenizer_in(&dir.path().to_string_lossy(), &alias_dir)
            .expect_err("directory is not a tokenizer");
        assert!(error.contains("not a file"), "{error:?}");
    }

    #[test]
    fn display_name_uses_alias_or_path_and_repeats_get_suffixes() {
        assert_eq!(
            tokenizer_display_name(
                Path::new("tokenizers/deepseek-v4.1-flash.json"),
                "tokenizers/deepseek-v4.1-flash.json"
            ),
            "deepseek-v4.1-flash"
        );
        assert_eq!(
            tokenizer_display_name(
                Path::new("tokenizers/deepseek-v4.1-flash.json.gz"),
                "deepseek-v4.1-flash.json.gz"
            ),
            "deepseek-v4.1-flash"
        );
        assert_eq!(
            tokenizer_display_name(
                Path::new("tokenizers/with.ext.json"),
                "with.ext.json"
            ),
            "with.ext"
        );
        assert_eq!(
            tokenizer_display_name(
                Path::new("tokenizers/gemma-4-26b-a4b+31b.json.gz"),
                "gemma-4-31b"
            ),
            "gemma-4-31b"
        );
        assert_eq!(
            tokenizer_display_name(Path::new("tokenizers/fallback.json.gz"), ""),
            "fallback"
        );
        let mut used = BTreeSet::new();
        assert_eq!(unique_display_name("alpha", &mut used), "alpha");
        assert_eq!(unique_display_name("alpha", &mut used), "alpha#2");
        assert_eq!(unique_display_name("alpha", &mut used), "alpha#3");
        assert_eq!(unique_display_name("beta", &mut used), "beta");
    }

    #[test]
    fn real_builtin_tokenizer_counts_a_go_file() {
        let dir = TempDir::new("real-tokenizer");
        dir.write(
            "main.go",
            b"package main\n\nfunc main() { println!(\"hello\") }\n",
        );
        let tokenizer_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("web/public/tokenizers/deepseek-v4.1-flash.json.gz");
        let specs = vec![tokenizer_path.to_string_lossy().into_owned()];
        let tokenizers = load_tokenizers(&specs).expect("load built-in tokenizer");
        assert_eq!(tokenizers.len(), 1);
        assert_eq!(tokenizers[0].name, "deepseek-v4.1-flash");

        let options = options(vec![dir.path().to_string_lossy().into_owned()]);
        let output = run_with(&options, &tokenizers).expect("run");
        assert!(output.warnings.is_empty(), "{:?}", output.warnings);
        assert!(output.rendered.contains("Files: 1 text, 0 ignored"));
        assert!(output.rendered.contains("Tokens: deepseek-v4.1-flash 12"));
        assert!(output.rendered.contains("Go"));
        assert!(output.rendered.ends_with('\n'));
    }

    #[test]
    fn invalid_tokenizer_file_is_reported_by_loader() {
        let dir = TempDir::new("invalid-tokenizer");
        dir.write("broken.json", b"not a tokenizer");
        let spec = dir.join("broken.json").to_string_lossy().into_owned();
        let error = match load_tokenizers(&[spec]) {
            Ok(_) => panic!("expected load error"),
            Err(error) => error,
        };
        assert!(error.contains("failed to load tokenizer"), "{error:?}");
    }

    #[test]
    fn json_and_csv_formats_are_usable_from_the_cli_flow() {
        let dir = counting_tree();
        let tokenizers = vec![fake("alpha", 1), fake("beta", 2)];
        let mut options = options(vec![dir.path().to_string_lossy().into_owned()]);
        options.format = Format::Json;
        let output = run_with(&options, &tokenizers).expect("json");
        let value: serde_json::Value = serde_json::from_str(&output.rendered).expect("JSON");
        assert_eq!(value["header"]["n_files"], 4);
        assert_eq!(value["SUM"]["tokens"]["beta"], 60);
        options.format = Format::Csv;
        options.by_file = true;
        let output = run_with(&options, &tokenizers).expect("csv");
        assert!(output
            .rendered
            .starts_with("language,filename,tokens(alpha),tokens(beta)\n"));
        let root = dir.path().to_string_lossy();
        assert!(output
            .rendered
            .contains(&format!("Go,{root}/main.go,13,26\n")));
    }
}
