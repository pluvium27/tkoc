//! Command-line argument parsing and option model.
//!
//! Parsing is hand-written (no clap): a short option `-t`, long options with
//! either `--name value` or `--name=value`, `--` to end option parsing, and
//! positional paths.  Errors are parameter errors (exit code 2).

use super::help;

/// Package version, shown by `--version`, `--help`, and JSON output.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default maximum file size in MiB.  The browser build hard-codes the same
/// 32 MiB limit; `--max-file-size` only changes the CLI.
pub const DEFAULT_MAX_FILE_MIB: u64 = 32;

/// Bytes in one MiB, used to translate `--max-file-size=<MB>`.
pub const MIB: u64 = 1024 * 1024;

/// Default maximum file size in bytes.
pub const DEFAULT_MAX_FILE_BYTES: u64 = DEFAULT_MAX_FILE_MIB * MIB;

/// Output style.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Cloc,
    Markdown,
    Html,
    Csv,
    Json,
}

impl Format {
    /// Parses a `--format` value.  `md` is accepted as a synonym for
    /// `markdown`, matching cloc's `--md` switch.
    pub fn parse(value: &str) -> Option<Format> {
        match value {
            "cloc" => Some(Format::Cloc),
            "markdown" | "md" => Some(Format::Markdown),
            "html" => Some(Format::Html),
            "csv" => Some(Format::Csv),
            "json" => Some(Format::Json),
            _ => None,
        }
    }
}

/// Version-control file listing mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Vcs {
    /// Normal directory walking (no VCS).
    None,
    /// `--vcs=git`: read the git index directly.
    Git,
    /// `--vcs=auto`: use git for paths inside a work tree, else warn and
    /// fall back to a normal scan.  WASI has no reliable current directory
    /// (wasmer pins it to `/`), so auto checks every input path instead of
    /// the current directory like cloc does.
    Auto,
}

/// Fully parsed invocation options.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    /// Positional files or directories, in argument order (ignored when
    /// `list_file` is set).
    pub paths: Vec<String>,
    /// Raw `--tokenizer` values (names or paths), in argument order.
    pub tokenizers: Vec<String>,
    /// Selected output style (the last style option wins).
    pub format: Format,
    /// Disable `.gitignore` handling.
    pub no_gitignore: bool,
    /// Do not skip `.git` directories.
    pub include_git: bool,
    /// Directory names to skip at any depth (`--exclude` and `--exclude-dir`,
    /// both comma separated and repeatable).
    pub excludes: Vec<String>,
    /// Extensions to drop, normalized: lowercase, no leading dot.
    pub exclude_exts: Vec<String>,
    /// Extensions to keep when non-empty, normalized like `exclude_exts`.
    pub include_exts: Vec<String>,
    /// Language names to drop, lowercase.
    pub exclude_langs: Vec<String>,
    /// Language names to keep when non-empty, lowercase.
    pub include_langs: Vec<String>,
    /// File/directory paths to exclude, one per line (cloc's
    /// `--exclude-list-file`).  `-` reads standard input.
    pub exclude_list_file: Option<String>,
    /// File with input paths, one per line (replaces `paths`).  `-` reads
    /// standard input.
    pub list_file: Option<String>,
    /// With `--vcs=git`, recurse into submodules by reading their indexes.
    pub include_submodules: bool,
    /// Version-control file listing mode.
    pub vcs: Vcs,
    /// Write the rendered report to this file instead of stdout.
    pub out: Option<String>,
    /// Suppress warnings on stderr; fatal errors are still printed.
    pub quiet: bool,
    /// Report every file instead of aggregating by language.
    pub by_file: bool,
    /// Report per-file rows and the language summary together, like cloc's
    /// `--by-file-by-lang`.  Takes precedence over `by_file` when both are
    /// given.
    pub by_file_by_lang: bool,
    /// Largest file that is read and counted, in bytes.  `None` disables the
    /// limit (`--max-file-size=0`).
    pub max_file_size: Option<u64>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            paths: Vec::new(),
            tokenizers: Vec::new(),
            format: Format::Cloc,
            no_gitignore: false,
            include_git: false,
            excludes: Vec::new(),
            exclude_exts: Vec::new(),
            include_exts: Vec::new(),
            exclude_langs: Vec::new(),
            include_langs: Vec::new(),
            exclude_list_file: None,
            list_file: None,
            include_submodules: false,
            vcs: Vcs::None,
            out: None,
            quiet: false,
            by_file: false,
            by_file_by_lang: false,
            max_file_size: Some(DEFAULT_MAX_FILE_BYTES),
        }
    }
}

/// Result of parsing an argv slice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Help,
    Version,
    /// `--mcp`: run as a Model Context Protocol server over stdin/stdout.
    Mcp,
    /// `--show-lang` and/or `--show-ext`.  `None` means the switch was not
    /// given; `Some("")` means it was given without a filter.
    Info {
        lang: Option<String>,
        ext: Option<String>,
    },
    Run(Options),
}

/// Parses arguments after the program name.
pub fn parse_args(args: &[String]) -> Result<Command, String> {
    let mut options = Options::default();
    let mut show_lang: Option<String> = None;
    let mut show_ext: Option<String> = None;
    let mut mcp = false;
    let mut index = 0;
    let mut positional_only = false;
    while index < args.len() {
        let arg = args[index].as_str();
        if positional_only {
            options.paths.push(arg.to_string());
            index += 1;
            continue;
        }
        if arg == "--" {
            positional_only = true;
            index += 1;
            continue;
        }
        if arg == "-" || !arg.starts_with('-') {
            options.paths.push(arg.to_string());
            index += 1;
            continue;
        }
        // Long options accept both `--name value` and `--name=value`; short
        // options also accept `-t=value` for convenience.
        let (name, inline) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (arg, None),
        };
        match name {
            "-h" | "--help" => {
                reject_value(name, inline)?;
                return Ok(Command::Help);
            }
            "--version" => {
                reject_value(name, inline)?;
                return Ok(Command::Version);
            }
            "--mcp" => {
                reject_value(name, inline)?;
                mcp = true;
                index += 1;
            }
            "--no-gitignore" => {
                reject_value(name, inline)?;
                options.no_gitignore = true;
                index += 1;
            }
            "--include-git" => {
                reject_value(name, inline)?;
                options.include_git = true;
                index += 1;
            }
            "--include-submodules" => {
                reject_value(name, inline)?;
                options.include_submodules = true;
                index += 1;
            }
            "--quiet" => {
                reject_value(name, inline)?;
                options.quiet = true;
                index += 1;
            }
            "--hide-rate" => {
                // tkoc never prints timing or processing rates, so output is
                // already deterministic; the switch is accepted so cloc
                // command lines keep working.
                reject_value(name, inline)?;
                index += 1;
            }
            "--by-file" => {
                reject_value(name, inline)?;
                options.by_file = true;
                index += 1;
            }
            "--by-file-by-lang" => {
                reject_value(name, inline)?;
                options.by_file_by_lang = true;
                index += 1;
            }
            "--show-lang" => {
                // cloc's --show-lang accepts an optional language filter as
                // an inline value; without one every language is listed.
                show_lang = Some(inline.unwrap_or("").to_string());
                index += 1;
            }
            "--show-ext" => {
                show_ext = Some(inline.unwrap_or("").to_string());
                index += 1;
            }
            "--md" => {
                reject_value(name, inline)?;
                options.format = Format::Markdown;
                index += 1;
            }
            "--json" => {
                reject_value(name, inline)?;
                options.format = Format::Json;
                index += 1;
            }
            "--csv" => {
                reject_value(name, inline)?;
                options.format = Format::Csv;
                index += 1;
            }
            "-t" | "--tokenizer" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.tokenizers.push(value);
            }
            "--format" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.format = parse_format(&value)?;
            }
            "--exclude" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.excludes.extend(comma_values(&value, name)?);
            }
            "--exclude-dir" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.excludes.extend(comma_values(&value, name)?);
            }
            "--exclude-ext" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.exclude_exts.extend(comma_extensions(&value, name)?);
            }
            "--include-ext" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.include_exts.extend(comma_extensions(&value, name)?);
            }
            "--exclude-lang" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.exclude_langs.extend(
                    comma_values(&value, name)?
                        .into_iter()
                        .map(|v| v.to_lowercase()),
                );
            }
            "--include-lang" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.include_langs.extend(
                    comma_values(&value, name)?
                        .into_iter()
                        .map(|v| v.to_lowercase()),
                );
            }
            "--exclude-list-file" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.exclude_list_file = Some(value);
            }
            "--list-file" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.list_file = Some(value);
            }
            "--vcs" | "--files-from" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.vcs = parse_vcs(name, &value)?;
            }
            "--out" | "--report-file" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.out = Some(value);
            }
            "--max-file-size" => {
                let value = option_value(args, &mut index, name, inline)?;
                options.max_file_size = parse_max_file_size(name, &value)?;
            }
            _ => return Err(format!("unknown option: {arg}")),
        }
    }

    if mcp {
        if args.len() != 1 {
            return Err("--mcp cannot be combined with other arguments".to_string());
        }
        return Ok(Command::Mcp);
    }

    if show_lang.is_some() || show_ext.is_some() {
        // Information switches do not count anything and, like cloc, exit
        // before the tokenizer/path requirements are checked.
        return Ok(Command::Info {
            lang: show_lang,
            ext: show_ext,
        });
    }

    let has_list_file = options.list_file.is_some();
    if options.tokenizers.is_empty() {
        if options.paths.is_empty() && !has_list_file {
            return Err("at least one --tokenizer and one path are required".to_string());
        }
        return Err("at least one --tokenizer is required".to_string());
    }
    if options.paths.is_empty() && !has_list_file {
        return Err("at least one path is required (or use --list-file)".to_string());
    }
    if options.list_file.as_deref() == Some("-")
        && options.exclude_list_file.as_deref() == Some("-")
    {
        return Err(
            "--list-file and --exclude-list-file cannot both read from standard input".to_string(),
        );
    }
    Ok(Command::Run(options))
}

/// Consumes an option value either inline (`--name=value`) or from the next
/// argument (`--name value`), and advances the cursor.
fn option_value(
    args: &[String],
    index: &mut usize,
    name: &str,
    inline: Option<&str>,
) -> Result<String, String> {
    if let Some(value) = inline {
        if value.is_empty() {
            return Err(format!("option {name} requires a non-empty value"));
        }
        *index += 1;
        return Ok(value.to_string());
    }
    let value = args
        .get(*index + 1)
        .ok_or_else(|| format!("option {name} requires a value"))?;
    if value.is_empty() {
        return Err(format!("option {name} requires a non-empty value"));
    }
    *index += 2;
    Ok(value.clone())
}

fn reject_value(name: &str, inline: Option<&str>) -> Result<(), String> {
    if inline.is_some() {
        return Err(format!("option {name} does not take a value"));
    }
    Ok(())
}

/// Splits a comma-separated list, trimming items and dropping empties.  At
/// least one non-empty item is required.
fn comma_values(value: &str, name: &str) -> Result<Vec<String>, String> {
    let values: Vec<String> = value
        .split(',')
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect();
    if values.is_empty() {
        return Err(format!("option {name} requires a non-empty value"));
    }
    Ok(values)
}

/// Normalizes a comma-separated extension list: no leading dots, lowercase.
fn comma_extensions(value: &str, name: &str) -> Result<Vec<String>, String> {
    let values: Vec<String> = comma_values(value, name)?
        .into_iter()
        .map(|part| part.trim_start_matches('.').to_ascii_lowercase())
        .filter(|part| !part.is_empty())
        .collect();
    if values.is_empty() {
        return Err(format!("option {name} requires a non-empty value"));
    }
    Ok(values)
}

fn parse_format(value: &str) -> Result<Format, String> {
    Format::parse(value).ok_or_else(|| {
        format!("unknown format {value:?} (expected cloc, markdown, html, csv, or json)")
    })
}

/// Parses `--max-file-size=<MB>`.  Fractional megabytes are accepted; zero
/// means no limit.  The result is a byte threshold.
fn parse_max_file_size(name: &str, value: &str) -> Result<Option<u64>, String> {
    let text = value.trim();
    let megabytes: f64 = text.parse().map_err(|_| {
        format!("invalid value for {name}: {value:?} (expected a non-negative number of megabytes)")
    })?;
    if !megabytes.is_finite() || megabytes < 0.0 {
        return Err(format!(
            "invalid value for {name}: {value:?} (expected a non-negative number of megabytes)"
        ));
    }
    if megabytes == 0.0 {
        return Ok(None);
    }
    let bytes = megabytes * MIB as f64;
    if bytes >= u64::MAX as f64 {
        return Ok(Some(u64::MAX));
    }
    // A positive but very small value still has to allow non-empty files;
    // rounding it down to zero would skip everything.
    Ok(Some((bytes.floor() as u64).max(1)))
}

/// Only the built-in git reader is available: tkoc is a wasm module and
/// cannot spawn host commands, so any other `--vcs` value is an error rather
/// than a command to execute.
fn parse_vcs(name: &str, value: &str) -> Result<Vcs, String> {
    match value.to_ascii_lowercase().as_str() {
        "git" => Ok(Vcs::Git),
        "auto" => Ok(Vcs::Auto),
        _ => Err(format!(
            "{name}={value:?} is not supported: only the built-in 'git' and 'auto' modes are available (tkoc cannot run host commands); see --help"
        )),
    }
}

/// Complete `--help` text, in cloc's long_usage style.
pub fn help_text() -> String {
    help::help_text()
}

/// Short usage printed to stderr on command-line errors and when no
/// arguments are given (cloc's brief_usage style).
pub fn brief_usage() -> String {
    help::brief_usage()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn run(values: &[&str]) -> Options {
        match parse_args(&args(values)).expect("parse") {
            Command::Run(options) => options,
            other => panic!("expected Run, got {other:?}"),
        }
    }

    #[test]
    fn help_and_version_are_recognized() {
        assert_eq!(parse_args(&args(&["--help"])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&["-h"])), Ok(Command::Help));
        assert_eq!(parse_args(&args(&["--version"])), Ok(Command::Version));
        let help = help_text();
        assert!(help.starts_with("Usage: tkoc "), "help starts with Usage");
        assert!(help.contains("Input Options"), "help has cloc-style groups");
        assert!(help.contains("Filter Options"));
        assert!(help.contains("Output Options"));
        assert!(help.contains("Exit status"));
        assert!(help.contains("--tokenizer"));
        assert!(help.contains("--vcs"));
        assert!(help.contains("--by-file"));
        assert!(help.contains("--exclude-lang"));
        assert!(help.contains("--out"));
        assert!(help.contains("Differences from cloc"));
        assert!(help.contains("ignored"));
        for line in help.lines() {
            assert!(
                line.chars().count() <= 80,
                "line wider than 80 columns: {line:?}"
            );
        }
        let brief = brief_usage();
        assert!(brief.contains("Usage:"));
        assert!(brief.contains("--help"));
    }

    #[test]
    fn parses_defaults() {
        let options = run(&["--tokenizer", "deepseek-v4-flash", "src"]);
        assert_eq!(options.paths, vec!["src"]);
        assert_eq!(options.tokenizers, vec!["deepseek-v4-flash"]);
        assert_eq!(options.format, Format::Cloc);
        assert!(!options.no_gitignore);
        assert!(!options.include_git);
        assert!(options.excludes.is_empty());
        assert_eq!(options.vcs, Vcs::None);
        assert!(options.exclude_exts.is_empty());
        assert!(options.include_exts.is_empty());
        assert!(options.exclude_langs.is_empty());
        assert!(options.include_langs.is_empty());
        assert!(options.exclude_list_file.is_none());
        assert!(options.list_file.is_none());
        assert!(!options.include_submodules);
        assert!(options.out.is_none());
        assert!(!options.quiet);
        assert!(!options.by_file);
        assert!(!options.by_file_by_lang);
        assert_eq!(options.max_file_size, Some(DEFAULT_MAX_FILE_BYTES));
    }

    #[test]
    fn supports_all_legacy_options_and_repetition() {
        let options = run(&[
            "--tokenizer=alpha",
            "-t",
            "beta.json",
            "--format",
            "markdown",
            "--no-gitignore",
            "--include-git",
            "--exclude",
            "build",
            "--exclude=vendor",
            "src",
            "--format=html",
            "main.go",
        ]);
        assert_eq!(options.paths, vec!["src", "main.go"]);
        assert_eq!(options.tokenizers, vec!["alpha", "beta.json"]);
        assert_eq!(options.format, Format::Html);
        assert!(options.no_gitignore);
        assert!(options.include_git);
        assert_eq!(options.excludes, vec!["build", "vendor"]);
    }

    #[test]
    fn supports_cloc_filters_outputs_and_vcs() {
        let options = run(&[
            "-t",
            "alpha",
            "--exclude-dir=dist, node_modules",
            "--exclude-dir=cache",
            "--exclude-ext=JSON,.Map",
            "--include-ext=rs,go",
            "--exclude-lang=Rust",
            "--include-lang=go,Python",
            "--vcs=git",
            "--include-submodules",
            "--by-file",
            "--json",
            "--out=report.json",
            "--quiet",
            "--hide-rate",
            "work",
        ]);
        assert_eq!(options.paths, vec!["work"]);
        assert_eq!(options.format, Format::Json);
        assert_eq!(options.excludes, vec!["dist", "node_modules", "cache"]);
        assert_eq!(options.exclude_exts, vec!["json", "map"]);
        assert_eq!(options.include_exts, vec!["rs", "go"]);
        assert_eq!(options.exclude_langs, vec!["rust"]);
        assert_eq!(options.include_langs, vec!["go", "python"]);
        assert_eq!(options.vcs, Vcs::Git);
        assert!(options.include_submodules);
        assert!(options.out.as_deref() == Some("report.json"));
        assert!(options.quiet);
    }

    #[test]
    fn output_aliases_select_the_last_style() {
        assert_eq!(run(&["-t", "a", "--md", "src"]).format, Format::Markdown);
        assert_eq!(run(&["-t", "a", "--csv", "src"]).format, Format::Csv);
        assert_eq!(run(&["-t", "a", "--json", "src"]).format, Format::Json);
        assert_eq!(
            run(&["-t", "a", "--json", "--format", "markdown", "src"]).format,
            Format::Markdown
        );
        assert_eq!(
            run(&["-t", "a", "--format", "md", "src"]).format,
            Format::Markdown
        );
        assert_eq!(
            run(&["-t", "a", "--report-file=out.txt", "src"])
                .out
                .as_deref(),
            Some("out.txt")
        );
    }

    #[test]
    fn list_file_replaces_positional_paths_and_works_alone() {
        let options = run(&["-t", "a", "--list-file", "inputs.txt"]);
        assert!(options.paths.is_empty());
        assert_eq!(options.list_file.as_deref(), Some("inputs.txt"));
        let options = run(&["-t", "a", "--list-file=inputs.txt", "ignored-path"]);
        assert_eq!(options.paths, vec!["ignored-path"]);
        assert_eq!(options.list_file.as_deref(), Some("inputs.txt"));
    }

    #[test]
    fn vcs_and_files_from_accept_git_and_auto_only() {
        assert_eq!(run(&["-t", "a", "--vcs=git", "src"]).vcs, Vcs::Git);
        assert_eq!(run(&["-t", "a", "--files-from=auto", "src"]).vcs, Vcs::Auto);
        assert_eq!(run(&["-t", "a", "--vcs=GIT", "src"]).vcs, Vcs::Git);
        let error = parse_args(&args(&["-t", "a", "--vcs=svn", "src"])).expect_err("svn");
        assert!(error.contains("not supported"), "{error:?}");
        assert!(error.contains("git"), "{error:?}");
        let error = parse_args(&args(&["-t", "a", "--files-from=find .", "src"])).expect_err("cmd");
        assert!(error.contains("--files-from"), "{error:?}");
        assert!(error.contains("cannot run host commands"), "{error:?}");
    }

    #[test]
    fn double_dash_ends_option_parsing() {
        let options = run(&["-t", "alpha", "--", "-weird", "--format", "html"]);
        assert_eq!(options.paths, vec!["-weird", "--format", "html"]);
        assert_eq!(options.format, Format::Cloc);
    }

    #[test]
    fn reports_parameter_errors() {
        let cases: &[(&[&str], &str)] = &[
            (&[], "at least one --tokenizer and one path"),
            (&["src"], "at least one --tokenizer"),
            (&["-t", "alpha"], "at least one path"),
            (&["-t", "alpha", "--format", "xml", "src"], "unknown format"),
            (&["-t", "alpha", "--format"], "requires a value"),
            (&["-t"], "requires a value"),
            (&["-t", "alpha", "--unknown", "src"], "unknown option"),
            (&["-t", "alpha", "--tokenizer=", "src"], "non-empty"),
            (&["-t", "alpha", "--exclude=", "src"], "non-empty"),
            (&["-t", "alpha", "--exclude-dir=,,", "src"], "non-empty"),
            (&["-t", "alpha", "--exclude-ext=.", "src"], "non-empty"),
            (
                &["-t", "alpha", "--by-file=yes", "src"],
                "does not take a value",
            ),
            (&["-t", "", "src"], "non-empty"),
            (&["-t", "alpha", "--exclude"], "requires a value"),
            (
                &[
                    "-t",
                    "alpha",
                    "--list-file=-",
                    "--exclude-list-file=-",
                    "src",
                ],
                "cannot both read from standard input",
            ),
        ];
        for (argv, needle) in cases {
            let error = parse_args(&args(argv)).expect_err("expected an error");
            assert!(
                error.contains(needle),
                "{error:?} should contain {needle:?}"
            );
        }
    }

    #[test]
    fn format_parsing() {
        assert_eq!(Format::parse("cloc"), Some(Format::Cloc));
        assert_eq!(Format::parse("markdown"), Some(Format::Markdown));
        assert_eq!(Format::parse("md"), Some(Format::Markdown));
        assert_eq!(Format::parse("html"), Some(Format::Html));
        assert_eq!(Format::parse("csv"), Some(Format::Csv));
        assert_eq!(Format::parse("json"), Some(Format::Json));
        assert_eq!(Format::parse("HTML"), None);
        assert_eq!(Format::parse("yaml"), None);
    }

    #[test]
    fn parses_max_file_size_as_megabytes_and_zero_as_unlimited() {
        assert_eq!(
            run(&["-t", "a", "--max-file-size=1", "src"]).max_file_size,
            Some(MIB)
        );
        assert_eq!(
            run(&["-t", "a", "--max-file-size", "0.5", "src"]).max_file_size,
            Some(MIB / 2)
        );
        assert_eq!(
            run(&["-t", "a", "--max-file-size=0", "src"]).max_file_size,
            None
        );
        assert_eq!(
            run(&["-t", "a", "src"]).max_file_size,
            Some(DEFAULT_MAX_FILE_BYTES)
        );
        let cases: &[(&[&str], &str)] = &[
            (&["-t", "a", "--max-file-size=abc", "src"], "invalid value"),
            (&["-t", "a", "--max-file-size=-1", "src"], "invalid value"),
            (&["-t", "a", "--max-file-size=inf", "src"], "invalid value"),
            (&["-t", "a", "--max-file-size=NaN", "src"], "invalid value"),
            (&["-t", "a", "--max-file-size", "src"], "invalid value"),
            (&["-t", "a", "--max-file-size=", "src"], "non-empty"),
            (&["-t", "a", "--max-file-size"], "requires a value"),
        ];
        for (argv, needle) in cases {
            let error = parse_args(&args(argv)).expect_err("expected an error");
            assert!(
                error.contains(needle),
                "{error:?} should contain {needle:?}"
            );
        }
    }

    #[test]
    fn by_file_by_lang_is_a_flag_independent_of_by_file() {
        let options = run(&["-t", "a", "--by-file-by-lang", "src"]);
        assert!(options.by_file_by_lang);
        assert!(!options.by_file);
        let options = run(&["-t", "a", "--by-file", "--by-file-by-lang", "src"]);
        assert!(options.by_file);
        assert!(options.by_file_by_lang);
        let error = parse_args(&args(&["-t", "a", "--by-file-by-lang=1", "src"]))
            .expect_err("by-file-by-lang takes no value");
        assert!(error.contains("does not take a value"), "{error:?}");
    }

    #[test]
    fn show_switches_work_without_tokenizer_or_paths() {
        assert_eq!(
            parse_args(&args(&["--show-lang"])),
            Ok(Command::Info {
                lang: Some(String::new()),
                ext: None
            })
        );
        assert_eq!(
            parse_args(&args(&["--show-ext"])),
            Ok(Command::Info {
                lang: None,
                ext: Some(String::new())
            })
        );
        assert_eq!(
            parse_args(&args(&["--show-lang=Go"])),
            Ok(Command::Info {
                lang: Some("Go".to_string()),
                ext: None
            })
        );
        assert_eq!(
            parse_args(&args(&["--show-lang=Go", "--show-ext=go", "ignored-path"])),
            Ok(Command::Info {
                lang: Some("Go".to_string()),
                ext: Some("go".to_string())
            })
        );
        // Normal counting still works when no info switch is present.
        assert!(matches!(
            parse_args(&args(&["-t", "a", "src"])),
            Ok(Command::Run(_))
        ));
    }
}
