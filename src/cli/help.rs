//! Help text in cloc's long_usage / brief_usage style.
//!
//! The help is generated from option descriptions so that the option column
//! and the 80-column wrapping stay aligned as options are added.

const WIDTH: usize = 80;
const NAME_WIDTH: usize = 26;
const DESC_INDENT: usize = 3 + NAME_WIDTH + 1;

/// Formats one option: `   --name  description...` with the description
/// wrapped to 80 columns.  Overlong option names put the description on the
/// following line (as cloc's long_usage does).
fn option(name: &str, description: &str) -> String {
    let mut out = String::new();
    let chunks = wrap_words(description, WIDTH - DESC_INDENT);
    if name.chars().count() <= NAME_WIDTH {
        out.push_str(&format!(
            "   {:<width$} {}\n",
            name,
            chunks[0],
            width = NAME_WIDTH
        ));
        for line in &chunks[1..] {
            out.push_str(&" ".repeat(DESC_INDENT));
            out.push_str(line);
            out.push('\n');
        }
    } else {
        out.push_str("   ");
        out.push_str(name);
        out.push('\n');
        for line in &chunks {
            out.push_str(&" ".repeat(DESC_INDENT));
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// Wraps a prose paragraph with one leading space (cloc's long_usage style).
fn paragraph(text: &str) -> String {
    let mut out = String::new();
    for line in wrap_words(text, WIDTH - 1) {
        out.push(' ');
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn heading(title: &str) -> String {
    format!("\n {title}\n\n")
}

fn wrap_words(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut current = String::new();
    for word in text.split_whitespace() {
        if current.is_empty() {
            current.push_str(word);
        } else if current.chars().count() + 1 + word.chars().count() <= width {
            current.push(' ');
            current.push_str(word);
        } else {
            lines.push(std::mem::take(&mut current));
            current.push_str(word);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    if lines.is_empty() {
        lines.push(String::new());
    }
    lines
}

/// Full help text (`tkoc --help`), written to stdout with exit status 0.
pub fn help_text() -> String {
    let mut out = String::new();
    out.push_str("Usage: tkoc [options] --tokenizer=<name|path> <file(s)/dir(s)>\n\n");
    out.push_str(&paragraph(
        "Count LLM tokens in source files.  Given files are counted directly; directories are walked recursively.  Each --tokenizer adds one token column.  Counts cover the whole file (no BOS/EOS, no per-line split).",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "tkoc is a WASI command: the same wasm runs in the browser.  Under wasmer the guest working directory is / (not the host's): map the tree to scan with e.g. --mapdir /work:. and pass /work/... paths.  Tokenizers can be mapped with --mapdir /tokenizers:web/public/tokenizers, or fetched by name from the site; fetching needs wasmer's --net.",
    ));

    out.push_str(&heading("Input Options"));
    out.push_str(&option(
        "-t, --tokenizer=<NAME|PATH>",
        "Tokenizer to load; may be repeated, and at least one is required.  An existing path is read directly; otherwise <NAME>.json.gz (or a legacy <NAME>.json) is looked up in ./tokenizers under the guest working directory.  If it is not there, the file is downloaded from <site>/tokenizers/<NAME>.json.gz (site default https://tkoc.pluv27.top; set TKOC_SITE to override).  A spec starting with http:// or https:// is downloaded directly; remote tokenizer downloads show a progress bar on stderr.  Both gzip-compressed and plain tokenizer.json bytes are accepted.  Model aliases from the catalog can point to a shared tokenizer file; the report column keeps the selected model alias.  The special value interactive fetches the site catalog and asks on stderr (reading one line from stdin) which tokenizer(s) to use; an empty answer selects the catalog defaults.  Downloads need wasmer's --net.  The report column is labelled with the alias, or the file name for paths, without .json.gz/.json; repeated names get #2, #3 suffixes.",
    ));
    out.push_str(&option(
        "--list-file=<file>",
        "Read input paths from <file>, one per line, instead of the positional arguments.  Blank lines and lines whose first non-space character is # are skipped.  Relative paths are resolved from the guest working directory (under wasmer, write /work/...).  Set <file> to - to read the list from standard input.  With --vcs, each listed path is a VCS scope just like a positional path.",
    ));
    out.push_str(&option(
        "--vcs=<CMD>",
        "Use a version-control file list instead of walking the input paths.  Only 'git' and 'auto' are built in: tkoc is a single wasm module and cannot run host commands, so any other value is an error.  See 'Version control' below for the exact semantics.",
    ));
    out.push_str(&option("--files-from=<CMD>", "Synonym for --vcs=<CMD>."));
    out.push_str(&option(
        "--include-submodules",
        "With --vcs=git, include tracked files from submodules by reading each submodule's index recursively.  Submodules that are not initialized are skipped with a warning.  Without this switch submodule directories are not counted.",
    ));

    out.push_str(&heading("Filter Options"));
    out.push_str(&option(
        "--exclude=<DIR>[,<DIR>...]",
        "Skip directories with this name at any depth; repeatable and comma-separated.  Names are matched against single directory names, not paths.  This is tkoc's original spelling; --exclude-dir is the cloc-compatible alias.",
    ));
    out.push_str(&option(
        "--exclude-dir=<DIR>[,<DIR>...]",
        "Same as --exclude.  Unlike cloc, tkoc skips only .git by default; cloc always skips .bzr, .cvs, .hg, .svn, .snapshot, .config and .venv as well.",
    ));
    out.push_str(&option(
        "--exclude-ext=<ext>[,<ext>...]",
        "Do not count files with one of the given comma-separated extensions.  Extensions are case-insensitive and may be written with or without a leading dot.",
    ));
    out.push_str(&option(
        "--include-ext=<ext>[,<ext>...]",
        "Count only files with one of the given comma-separated extensions.  Matching is case-insensitive and a leading dot is optional.  Files without an extension are not counted when this option is present.",
    ));
    out.push_str(&option(
        "--exclude-lang=<lang>[,<lang>...]",
        "Do not count files whose detected language is in this comma-separated list.  Language names are case-insensitive; repeatable.",
    ));
    out.push_str(&option(
        "--include-lang=<lang>[,<lang>...]",
        "Count only files whose detected language is in this comma-separated list.  Language names are case-insensitive; repeatable.  Use Other for unrecognized text files.",
    ));
    out.push_str(&option(
        "--max-file-size=<MB>",
        "Skip files larger than <MB> megabytes (default 32).  Fractions are accepted (0.5 = 512 KiB) and 0 disables the size limit.  Applies to walked files, --vcs listings and files named on the command line; cloc exempts explicit files.  The browser build always uses 32 MiB.",
    ));
    out.push_str(&option(
        "--exclude-list-file=<file>",
        "Read literal file and directory paths to skip from <file>, one per line.  Blank lines and lines starting with # are skipped; relative paths are resolved from the guest working directory.  Entries must exist when the scan starts: an existing directory excludes everything below it, and an existing file excludes that path.  The list file itself is never counted.  Entries are literal paths, not regular expressions.  Set <file> to - to read standard input.",
    ));
    out.push_str(&option(
        "--no-gitignore",
        "Do not read .gitignore files while walking directories.  It has no effect with --vcs=git, whose file list is already the tracked set.",
    ));
    out.push_str(&option(
        "--include-git",
        "Count .git directories and .git gitfiles instead of skipping them.  It has no useful effect with --vcs=git because tracked files never live under .git.",
    ));

    out.push_str(&heading("Output Options"));
    out.push_str(&option(
        "--format=<STYLE>",
        "Output style: cloc (default), markdown, html, csv or json.  cloc is the plain-text table; markdown and html render the same table; csv and json are machine-readable.  The last style option on the command line wins.",
    ));
    out.push_str(&option(
        "--md",
        "Write the report as Markdown; same as --format=markdown.",
    ));
    out.push_str(&option(
        "--json",
        "Write the report as JSON; same as --format=json.  Language objects use cloc's nFiles/tokens naming with one token field per --tokenizer.  With --by-file, files are under a top-level files object; with --by-file-by-lang, top-level by_file and by_lang objects hold both views.",
    ));
    out.push_str(&option(
        "--csv",
        "Write the report as CSV; same as --format=csv.  Without --by-file the columns are files,language,tokens(<name>)...; with --by-file they are language,filename,tokens(<name>)....  With --by-file-by-lang both blocks are written, files first.",
    ));
    out.push_str(&option(
        "--by-file",
        "Report each counted file separately instead of aggregating by language.  Rows are sorted by path and show File, Language and one token column per tokenizer.  Works with every output style.  See --by-file-by-lang for both views at once.",
    ));
    out.push_str(&option(
        "--by-file-by-lang",
        "Report per-file rows and the language summary together, like cloc's --by-file-by-lang.  The file table comes first, with files grouped by the language order and ascending by path inside each language; the language table follows.  CSV writes both blocks; JSON uses top-level by_file and by_lang objects.  This wins over --by-file when both are given.  Works with every output style.",
    ));
    out.push_str(&option(
        "--out=<file>",
        "Write the final report to <file> instead of standard output.  Warnings and errors still go to standard error; creating the file is a runtime error.  Synonym: --report-file.",
    ));
    out.push_str(&option("--report-file=<file>", "Synonym for --out=<file>."));
    out.push_str(&option(
        "--quiet",
        "Suppress warnings on standard error.  The report and the exit status are unchanged.  Unlike cloc, fatal errors are still printed.",
    ));
    out.push_str(&option(
        "--hide-rate",
        "Accepted for cloc compatibility.  tkoc never prints elapsed time or processing rates, so its output is already deterministic and this switch changes nothing.",
    ));

    out.push_str(&heading("Other Options"));
    out.push_str(&option(
        "-h, --help",
        "Print this usage information and exit.",
    ));
    out.push_str(&option("--version", "Print the version and exit."));
    out.push_str(&option(
        "--mcp",
        "Run an MCP (Model Context Protocol) server on stdin/stdout instead of counting files.  Must be the only argument; see 'MCP mode' below.",
    ));
    out.push_str(&option(
        "--show-lang[=<lang>]",
        "Print the built-in language table (language and extensions) and exit.  With =<lang>, list only that language, matched case-insensitively.  No tokenizer or paths are needed.  The table is the same one path detection uses, including compound suffixes.",
    ));
    out.push_str(&option(
        "--show-ext[=<ext>]",
        "Print the built-in extension-to-language table and exit.  With =<ext>, list only extensions containing that case-insensitive substring.  No tokenizer or paths are needed.",
    ));

    out.push_str(&heading("MCP mode"));
    out.push_str(&paragraph(
        "--mcp starts a Model Context Protocol server on stdin/stdout, with one JSON-RPC message per line.  It supports both the legacy initialize handshake and the 2026-07-28 server/discover flow.  Tools: count_tokens for files/directories, count_text for a string, and list_tokenizers for the site catalog.  Only MCP messages go to stdout; diagnostics and tokenizer download progress go to stderr.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "Tool paths are in the WASI filesystem: map the workspace into the guest (e.g. --volume .:/cwd) and pass /cwd/... paths; count_tokens defaults to /cwd when paths is omitted.  Tokenizers default to deepseek-v4.1-flash; list_tokenizers and remote tokenizer fetching need wasmer's --net.  A typical client command is: wasmer run --net --env TKOC_SITE=<origin> --volume .:/cwd <tkoc.wasm or tkoc.webc> -- --mcp",
    ));

    out.push_str(&heading("Scanning rules"));
    out.push_str(&paragraph(
        "Without --vcs, directories are walked single-threaded in sorted path order.  Only .gitignore files inside the scanned trees are used: .ignore files, a global git exclude and .git/info/exclude are not.  Hidden files are included.  A .git directory or .git gitfile (linked worktrees and submodules) is skipped unless --include-git is given.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "Files larger than --max-file-size (32 MiB by default), binary files (a NUL byte in the first 8192 bytes), unreadable files and unreadable directory entries are reported as ignored instead of being counted.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "Language is detected from the file name: well-known names (Makefile, Dockerfile and similar), compound suffixes such as .d.ts and .blade.php, then the extension.  Files with no known extension fall back to a #! line; .m files are Objective-C unless MATLAB markers appear.  Unrecognized text files are reported as Other.  --show-lang and --show-ext print the built-in tables.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "Extension, language and exclude-list filters remove files silently: a filtered file is neither counted nor reported as ignored.  Language names used by --include-lang and --exclude-lang are the names shown in the report table.",
    ));

    out.push_str(&heading("Version control (--vcs)"));
    out.push_str(&paragraph(
        "tkoc is a single wasm module, and WASI preview1 cannot spawn processes.  --vcs=git therefore does not run 'git ls-files'; it reads the git index (.git/index, format versions 2, 3 and 4) directly from the preopened filesystem.  This is why it works under wasmer without git, and why arbitrary --vcs commands, svn, and git commit hashes are not available.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "--vcs=git finds the work tree by looking for a .git directory or gitfile at or above each input path, reads <gitdir>/index, and keeps the indexed paths below that input path.  A file input is counted only when it is tracked.  Untracked files are not listed.  Tracked files are counted even when they match .gitignore, because the index is authoritative.  Indexed paths that no longer exist in the work tree are skipped silently, as are other non-files; each path is counted once even when it has unmerged stages.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "Submodule entries (gitlinks) are skipped unless --include-submodules is given; then each initialized submodule's index is read recursively.  Uninitialized submodules produce a warning.  Split indexes (core.splitIndex) and sparse indexes (index.sparse, tree entries) are not supported and fail with a clear error; disable them in the repository before using --vcs=git.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "--vcs=auto looks for a work tree at or above each input path.  Paths inside one use git; other paths trigger a warning and are scanned normally.  cloc checks the current directory for .git or .svn; tkoc checks each input path because its guest working directory is / under wasmer, and it has no svn reader.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "Directory-name filters, extension/language filters and --exclude-list-file still apply to a --vcs=git list.  --no-gitignore and --include-git do not change it.  The .git directory itself is never counted.  Index paths with spaces and non-ASCII UTF-8 names are supported; index paths that are not valid UTF-8 are skipped with a warning.",
    ));

    out.push_str(&heading("Exit status"));
    out.push_str("   0  success\n");
    out.push_str("   1  runtime error: a missing or unreadable tokenizer, path or list file; a\n");
    out.push_str("      path given to --vcs=git that is not inside a git repository; an\n");
    out.push_str("      unsupported split or sparse index; or a report file that cannot be\n");
    out.push_str("      written\n");
    out.push_str("   2  invalid command line, including an unsupported --vcs command\n");

    out.push_str(&heading("Differences from cloc"));
    out.push_str(&paragraph(
        "tkoc counts LLM tokens, not lines.  Reports have token columns, not blank/comment/code columns.  tkoc has no --diff, archive extraction, --config, --read-lang-def/--write-lang-def, regex path filters (--match-f, --not-match-f, --match-d, --not-match-d), --unicode, --git, --sql, --xml or --yaml, and no svn reader.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "tkoc cannot run external commands: --vcs accepts only the built-in git and auto, and --files-from is the same built-in option (cloc runs any command).  tkoc skips only .git by default; cloc also skips .bzr, .cvs, .hg, .svn, .snapshot, .config and .venv.  Extension matching is case-insensitive in tkoc.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "--vcs=auto checks each input path and falls back to a scan with a warning; cloc checks the current directory and knows svn.  tkoc always requires at least one input path (or --list-file), while cloc's --vcs lets the current directory stand in for paths.  --quiet still prints fatal errors.  --hide-rate has no effect because tkoc prints no timing.  --out writes one report; cloc can write several formats to several files.  --by-file output includes a Language column and token columns, not cloc's blank/comment/code columns.  JSON and CSV use nFiles/tokens and files,language naming instead of blank/comment/code fields.",
    ));
    out.push('\n');
    out.push_str(&paragraph(
        "--max-file-size defaults to 32 (cloc uses 100), also applies to files named on the command line (cloc exempts them), and treats 0 as no limit.  --by-file-by-lang writes the file table before the language table, with files grouped by language; cloc sorts its file table independently.  --show-ext=<ext> is a case-insensitive substring match, not a regular expression.  tkoc's language table is built in and has no custom language definitions.",
    ));

    out.push_str(&heading("Examples"));
    out.push_str("  Under wasmer the guest cwd is /; map the source tree and let tkoc\n");
    out.push_str("  fetch the tokenizer:\n");
    out.push_str("    wasmer run --net --mapdir /work:. tkoc.wasm -- \\\n");
    out.push_str("      -t interactive /work/src\n");
    out.push_str("  Or keep tokenizers offline by mapping the tokenizer directory:\n");
    out.push_str("    wasmer run --mapdir /work:. --mapdir /tokenizers:web/public/tokenizers \\\n");
    out.push_str("      tkoc.wasm -- -t deepseek-v4.1-flash /work/src\n");
    for example in [
        "  tkoc --tokenizer deepseek-v4.1-flash ./src",
        "  tkoc -t deepseek-v4-flash -t qwen-4-35b-a3b --md --exclude build src",
        "  tkoc --tokenizer /path/to/tokenizer.json --format html main.go",
        "  tkoc -t deepseek-v4.1-flash --vcs=git --by-file /work",
        "  tkoc -t deepseek-v4.1-flash --by-file-by-lang --max-file-size=8 /work/src",
        "  tkoc -t deepseek-v4.1-flash --include-lang=Go,Python /work",
        "  tkoc -t deepseek-v4.1-flash --exclude-dir=vendor,node_modules /work",
        "  tkoc -t deepseek-v4.1-flash --list-file=inputs.txt --json --out=report.json",
        "  tkoc --show-lang",
        "  tkoc --show-ext=go",
    ] {
        out.push_str(example);
        out.push('\n');
    }
    out
}

/// Short usage printed to stderr on errors and when no arguments are given.
pub fn brief_usage() -> String {
    format!(
        "                       tkoc -- Count LLM Tokens in Source Files\n\nUsage:\n    tkoc [options] --tokenizer=<name|path> <file(s)/dir(s)>\n        Count LLM tokens in the given files and/or recursively below the\n        given directories.\n        Example:    tkoc -t deepseek-v4.1-flash src/ main.go\n\ntkoc --help  shows full documentation on the options.\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn help_is_wrapped_and_grouped() {
        let help = help_text();
        assert!(help.starts_with("Usage: tkoc [options]"));
        for heading in [
            "Input Options",
            "Filter Options",
            "Output Options",
            "Other Options",
            "Scanning rules",
            "Version control (--vcs)",
            "Exit status",
            "Differences from cloc",
            "Examples",
        ] {
            assert!(help.contains(heading), "missing section {heading}");
        }
        for line in help.lines() {
            assert!(
                line.chars().count() <= 80,
                "line exceeds 80 columns: {:?}",
                line
            );
        }
        assert!(help.contains("--by-file-by-lang"));
        assert!(help.contains("--show-lang"));
        assert!(help.contains("--show-ext"));
        assert!(help.contains("--max-file-size"));
        assert!(!help.contains("--sql\n"));
    }

    #[test]
    fn brief_usage_has_usage_and_help_hint() {
        let brief = brief_usage();
        assert!(brief.contains("Usage:"));
        assert!(brief.contains("tkoc --help"));
        for line in brief.lines() {
            assert!(line.chars().count() <= 80, "line too wide: {line:?}");
        }
    }
}
