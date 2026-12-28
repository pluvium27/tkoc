//! Directory walking and candidate file collection.
//!
//! The walker is single-threaded and uses the `ignore` crate with only the
//! `.gitignore` machinery enabled: no hidden-file filtering, no `.ignore`
//! files, no parent `.gitignore`, no global or `.git/info/exclude` ignores.
//! `.git` directories are skipped unless `--include-git` is given, and
//! `--exclude`/`--exclude-dir` names skip directories at any depth.
//!
//! `--vcs=git` bypasses this walk entirely (see `vcs.rs`); the same
//! extension, directory, language and exclude-list filters still apply to
//! the listed paths.

use super::args::{Options, Vcs, DEFAULT_MAX_FILE_BYTES, MIB};
use super::report::Ignored;
use super::vcs;
use ignore::WalkBuilder;
use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::Path;

/// Default largest file that is read and counted (32 MiB).  `--max-file-size`
/// can change the CLI threshold; the browser keeps using this default.
#[allow(dead_code)] // kept as the named default; CLI limits live in Options
pub const MAX_FILE_BYTES: u64 = DEFAULT_MAX_FILE_BYTES;

/// True when `len` is above the configured limit.  With no limit (from
/// `--max-file-size=0`) every size is accepted.
pub fn exceeds_file_limit(len: u64, options: &Options) -> bool {
    options.max_file_size.map_or(false, |limit| len > limit)
}

/// Human-readable form of the active limit, used in rare read-time warnings
/// when a file grows between the walker's stat and the read.
pub fn file_limit_label(options: &Options) -> String {
    match options.max_file_size {
        Some(bytes) if bytes % MIB == 0 => format!("{} MiB", bytes / MIB),
        Some(bytes) => format!("{bytes} bytes"),
        None => "the size limit".to_string(),
    }
}

/// Candidate files plus counters/warnings gathered while walking.
#[derive(Debug)]
pub struct Collection {
    /// Readable-size text candidates, sorted by their display path.
    pub files: Vec<String>,
    /// Files skipped while walking (oversize, metadata failures, scan errors).
    pub ignored: Ignored,
    /// Human-readable diagnostics to print on stderr.
    pub warnings: Vec<String>,
}

struct State {
    /// Normalized absolute paths already accepted (dedupe across inputs and
    /// across `--vcs=auto` sources; the same file may be reached twice).
    seen: BTreeSet<String>,
    files: Vec<String>,
    ignored: Ignored,
    warnings: Vec<String>,
}

/// Collects candidate files from every positional path (or from
/// `--list-file`).
///
/// A missing or inaccessible positional path is a fatal runtime error.
/// Errors below a directory (metadata or walk errors) are counted as ignored
/// and reported as warnings so one bad entry does not abort the whole run.
pub fn collect_files(options: &Options) -> Result<Collection, String> {
    // cloc's --list-file replaces the command-line inputs; with --vcs the
    // listed paths become VCS scopes, exactly like positional paths.
    let inputs = match &options.list_file {
        Some(file) => read_list_file(file)?,
        None => options.paths.clone(),
    };
    let exclude_list = ExcludeList::load(options.exclude_list_file.as_deref())?;
    let mut state = State {
        seen: BTreeSet::new(),
        files: Vec::new(),
        ignored: Ignored::default(),
        warnings: Vec::new(),
    };

    for root in &inputs {
        let metadata =
            fs::metadata(root).map_err(|error| format!("cannot access {root}: {error}"))?;
        let root_is_file = metadata.is_file();
        let root_is_dir = metadata.is_dir();
        let uses_vcs = match options.vcs {
            Vcs::None => false,
            Vcs::Git => true,
            Vcs::Auto => {
                if vcs::find_worktree_root(&vcs::absolute_normalized(root)).is_some() {
                    true
                } else {
                    state.warnings.push(format!(
                        "--vcs=auto: no git repository found for {root}; scanning it normally"
                    ));
                    false
                }
            }
        };
        if uses_vcs {
            // The normal walk applies --exclude to the walk root as well, so
            // mirror that for a directory given to --vcs.
            if root_is_dir && root_dir_excluded(root, &options.excludes) {
                continue;
            }
            let listing = vcs::tracked_files(root, options.include_submodules)?;
            state.warnings.extend(listing.warnings);
            for tracked in listing.files {
                consider_tracked(tracked, root_is_file, options, &exclude_list, &mut state);
            }
        } else if root_is_file {
            consider_explicit_file(root, metadata, options, &exclude_list, &mut state);
        } else if metadata.is_dir() {
            walk_directory(root, options, &exclude_list, &mut state);
        } else {
            return Err(format!("not a regular file or directory: {root}"));
        }
    }

    state.files.sort();
    Ok(Collection {
        files: state.files,
        ignored: state.ignored,
        warnings: state.warnings,
    })
}

fn consider_explicit_file(
    root: &str,
    metadata: fs::Metadata,
    options: &Options,
    exclude_list: &ExcludeList,
    state: &mut State,
) {
    let abs = key(root);
    if !extension_selected(root, options) || exclude_list.is_excluded(&abs) {
        return;
    }
    if !state.seen.insert(abs) {
        return;
    }
    if exceeds_file_limit(metadata.len(), options) {
        state.ignored.too_large += 1;
    } else {
        state.files.push(root.to_string());
    }
}

/// Considers one path from a VCS listing.  Indexed paths that no longer exist
/// are skipped silently: `git ls-files` keeps listing deleted files until the
/// deletion is staged, and cloc likewise counts only files that exist.
fn consider_tracked(
    tracked: vcs::TrackedFile,
    root_is_file: bool,
    options: &Options,
    exclude_list: &ExcludeList,
    state: &mut State,
) {
    if !root_is_file && vcs::path_has_excluded_dir(&tracked.relative, &options.excludes) {
        return;
    }
    if !extension_selected(&tracked.display, options) {
        return;
    }
    if exclude_list.is_excluded(&tracked.abs) {
        return;
    }
    let metadata = match fs::metadata(&tracked.abs) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return,
        Err(error) => {
            state.ignored.read_failed += 1;
            state
                .warnings
                .push(format!("failed to inspect {}: {error}", tracked.display));
            return;
        }
    };
    if !metadata.is_file() {
        return;
    }
    if !state.seen.insert(tracked.abs) {
        return;
    }
    if exceeds_file_limit(metadata.len(), options) {
        state.ignored.too_large += 1;
        return;
    }
    state.files.push(tracked.display);
}

fn walk_directory(root: &str, options: &Options, exclude_list: &ExcludeList, state: &mut State) {
    let mut builder = WalkBuilder::new(root);
    builder.hidden(false);
    builder.parents(false);
    builder.ignore(false);
    builder.git_global(false);
    builder.git_exclude(false);
    builder.git_ignore(!options.no_gitignore);
    builder.require_git(false);
    builder.follow_links(false);

    let include_git = options.include_git;
    let excludes = options.excludes.clone();
    let filter_list = exclude_list.clone();
    builder.filter_entry(move |entry| {
        let name = entry.file_name().to_string_lossy();
        // A linked worktree or submodule has a regular `.git` *file* rather
        // than a directory; it is repository metadata in either form, so
        // skip both unless --include-git was requested.
        if !include_git && name == ".git" {
            return false;
        }
        let is_dir = entry
            .file_type()
            .map(|file_type| file_type.is_dir())
            .unwrap_or(false);
        if !is_dir {
            return true;
        }
        if excludes.iter().any(|excluded| excluded == &name) {
            return false;
        }
        let abs = key(&entry.path().to_string_lossy());
        !filter_list.is_excluded(&abs)
    });

    for result in builder.build() {
        match result {
            Ok(entry) => {
                let is_dir = entry
                    .file_type()
                    .map(|file_type| file_type.is_dir())
                    .unwrap_or(false);
                if is_dir {
                    continue;
                }
                consider_entry(entry.path(), options, exclude_list, state);
            }
            Err(error) => {
                state.ignored.scan_errors += 1;
                state.warnings.push(format!("scan error: {error}"));
            }
        }
    }
}

/// Records one non-directory entry.  Symlinks are not followed by the walker,
/// but a symlink to a regular file is still a readable file and is included.
fn consider_entry(path: &Path, options: &Options, exclude_list: &ExcludeList, state: &mut State) {
    let display = path.to_string_lossy().into_owned();
    if !extension_selected(&display, options) {
        return;
    }
    let abs = key(&display);
    if exclude_list.is_excluded(&abs) {
        return;
    }
    if !state.seen.insert(abs) {
        return;
    }
    let metadata = match fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) => {
            state.ignored.read_failed += 1;
            state
                .warnings
                .push(format!("failed to inspect {display}: {error}"));
            return;
        }
    };
    if !metadata.is_file() {
        return;
    }
    if exceeds_file_limit(metadata.len(), options) {
        state.ignored.too_large += 1;
        return;
    }
    state.files.push(display);
}

/// True when the basename of a directory input itself is excluded.  The
/// normal walker applies --exclude to the walk root, so the VCS path mirrors
/// that for consistency.
fn root_dir_excluded(root: &str, excludes: &[String]) -> bool {
    if excludes.is_empty() {
        return false;
    }
    let base = root.trim_end_matches('/');
    match Path::new(base).file_name() {
        Some(name) => excludes
            .iter()
            .any(|excluded| excluded == name.to_string_lossy().as_ref()),
        None => false,
    }
}

/// Normalized absolute key for dedupe and exclude-list matching.
fn key(path: &str) -> String {
    vcs::absolute_normalized(path)
        .to_string_lossy()
        .into_owned()
}

/// Case-insensitive extension filter (specified extensions are stored
/// lowercase without a leading dot by the parser).
fn extension_selected(path: &str, options: &Options) -> bool {
    if options.include_exts.is_empty() && options.exclude_exts.is_empty() {
        return true;
    }
    let extension = file_extension(path);
    if !options.include_exts.is_empty()
        && !options
            .include_exts
            .iter()
            .any(|wanted| wanted == &extension)
    {
        return false;
    }
    !options
        .exclude_exts
        .iter()
        .any(|excluded| excluded == &extension)
}

/// Final extension without the dot, lowercase, or `""`.  Mirrors cloc's
/// `\.(\w+)$` idea (the suffix must consist of word characters) except that
/// matching is case-insensitive.
pub fn file_extension(path: &str) -> String {
    let base = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match base.rsplit_once('.') {
        Some((_, suffix))
            if !suffix.is_empty()
                && suffix
                    .chars()
                    .all(|character| character.is_alphanumeric() || character == '_') =>
        {
            suffix.to_lowercase()
        }
        _ => String::new(),
    }
}

/// Reads a list file: one path per line, skipping blank lines and lines whose
/// first non-space character is `#`.  `-` reads standard input.  Paths are
/// kept verbatim (no trimming) so names with leading/trailing spaces work;
/// they are resolved from the guest working directory by the caller.
fn read_list_file(file: &str) -> Result<Vec<String>, String> {
    let text = if file == "-" {
        let mut buffer = String::new();
        std::io::stdin()
            .read_to_string(&mut buffer)
            .map_err(|error| format!("failed to read list from standard input: {error}"))?;
        buffer
    } else {
        fs::read_to_string(file)
            .map_err(|error| format!("failed to read list file {file}: {error}"))?
    };
    Ok(parse_list(&text))
}

fn parse_list(text: &str) -> Vec<String> {
    // Windows editors often save UTF-8 list files with a byte-order mark;
    // without stripping it the first path would never exist.  `lines()`
    // already removes CRLF line endings, matching cloc's `s/\cM$//`.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    text.lines()
        .filter(|line| {
            let trimmed = line.trim_start();
            !trimmed.is_empty() && !trimmed.starts_with('#')
        })
        .map(|line| line.to_string())
        .collect()
}

/// `--exclude-list-file`: literal file and directory paths, resolved from the
/// guest working directory.  Entries are checked for existence at load time,
/// like cloc; directories exclude everything below them.  The list file
/// itself is never counted.
#[derive(Debug, Clone, Default)]
struct ExcludeList {
    files: BTreeSet<String>,
    dirs: BTreeSet<String>,
}

impl ExcludeList {
    fn load(spec: Option<&str>) -> Result<Self, String> {
        let Some(spec) = spec else {
            return Ok(ExcludeList::default());
        };
        let mut list = ExcludeList::default();
        list.files.insert(key(spec));
        for entry in read_list_file(spec)? {
            let abs = key(&entry);
            match fs::metadata(&abs) {
                Ok(metadata) if metadata.is_dir() => {
                    list.dirs.insert(abs);
                }
                Ok(metadata) if metadata.is_file() => {
                    list.files.insert(abs);
                }
                // Nonexistent entries are ignored, matching cloc's
                // `is_dir`/`is_file` checks.
                _ => {}
            }
        }
        Ok(list)
    }

    fn is_excluded(&self, abs: &str) -> bool {
        if self.files.contains(abs) {
            return true;
        }
        if self.dirs.is_empty() {
            return false;
        }
        let path = Path::new(abs);
        self.dirs.iter().any(|dir| path.starts_with(dir.as_str()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::args::Options;
    use std::fs::{self, File};
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(tag: &str) -> Self {
            let mut path = std::env::temp_dir();
            path.push(format!(
                "tkoc-scan-test-{tag}-{}-{}",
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

    fn options_for(paths: Vec<String>) -> Options {
        Options {
            paths,
            tokenizers: vec!["test".to_string()],
            ..Options::default()
        }
    }

    fn root_option(dir: &TempDir, extra: &[&str]) -> Options {
        let mut paths = vec![dir.path().to_string_lossy().into_owned()];
        paths.extend(extra.iter().map(|value| value.to_string()));
        options_for(paths)
    }

    fn relative(collection: &Collection, root: &Path) -> Vec<String> {
        collection
            .files
            .iter()
            .map(|path| {
                Path::new(path)
                    .strip_prefix(root)
                    .map(|relative| relative.to_string_lossy().replace('\\', "/"))
                    .unwrap_or_else(|_| path.clone())
            })
            .collect()
    }

    fn test_tree() -> TempDir {
        let dir = TempDir::new("tree");
        dir.write(".gitignore", b"ignored.go\nsecret/\n");
        dir.write("keep.go", b"package keep\n");
        dir.write("ignored.go", b"package ignored\n");
        dir.write("secret/hidden.go", b"package hidden\n");
        dir.write(".hidden.go", b"package hidden\n");
        dir.write(".ignore", b"keep.go\n");
        dir.write(".git/config", b"[core]\n");
        dir.write("normal.txt", b"text\n");
        dir
    }

    #[test]
    fn walks_with_only_gitignore_and_skips_git() {
        let dir = test_tree();
        let collection = collect_files(&root_option(&dir, &[])).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec![
                ".gitignore",
                ".hidden.go",
                ".ignore",
                "keep.go",
                "normal.txt"
            ]
        );
        assert_eq!(collection.ignored.total(), 0);
        assert!(collection.warnings.is_empty(), "{:?}", collection.warnings);
    }

    #[test]
    fn no_gitignore_includes_ignored_files_but_still_skips_git() {
        let dir = test_tree();
        let mut options = root_option(&dir, &[]);
        options.no_gitignore = true;
        let collection = collect_files(&options).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec![
                ".gitignore",
                ".hidden.go",
                ".ignore",
                "ignored.go",
                "keep.go",
                "normal.txt",
                "secret/hidden.go",
            ]
        );
    }

    #[test]
    fn include_git_includes_git_directory() {
        let dir = test_tree();
        let mut options = root_option(&dir, &[]);
        options.include_git = true;
        let collection = collect_files(&options).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec![
                ".git/config",
                ".gitignore",
                ".hidden.go",
                ".ignore",
                "keep.go",
                "normal.txt",
            ]
        );
    }

    #[test]
    fn git_gitfiles_in_worktrees_are_skipped_unless_include_git() {
        let dir = TempDir::new("gitfile");
        dir.write(".git", b"gitdir: /somewhere/else\n");
        dir.write("main.go", b"package main\n");
        let collection = collect_files(&root_option(&dir, &[])).expect("walk");
        assert_eq!(relative(&collection, dir.path()), vec!["main.go"]);

        let mut options = root_option(&dir, &[]);
        options.include_git = true;
        let collection = collect_files(&options).expect("walk with git");
        assert_eq!(relative(&collection, dir.path()), vec![".git", "main.go"]);
    }

    #[test]
    fn excludes_directory_names_at_any_depth() {
        let dir = TempDir::new("exclude");
        dir.write("keep.go", b"package keep\n");
        dir.write("build/a.go", b"package a\n");
        dir.write("sub/build/b.go", b"package b\n");
        dir.write("sub/keep.go", b"package keep\n");
        let mut options = root_option(&dir, &[]);
        options.excludes = vec!["build".to_string()];
        let collection = collect_files(&options).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec!["keep.go", "sub/keep.go"]
        );
    }

    #[test]
    fn explicit_files_sort_and_deduplicate_with_directory_files() {
        let dir = TempDir::new("dedupe");
        dir.write("a.go", b"package a\n");
        dir.write("b.go", b"package b\n");
        let mut options = root_option(
            &dir,
            &[
                &dir.join("b.go").to_string_lossy(),
                &dir.join("a.go").to_string_lossy(),
            ],
        );
        // b.go first, then the directory (a.go), then a.go again.
        options.paths.reverse();
        options.paths.rotate_left(1);
        let collection = collect_files(&options).expect("walk");
        assert_eq!(relative(&collection, dir.path()), vec!["a.go", "b.go"]);
    }

    #[test]
    fn missing_explicit_path_is_an_error() {
        let dir = TempDir::new("missing");
        let missing = dir.join("does-not-exist").to_string_lossy().into_owned();
        let error = collect_files(&options_for(vec![missing])).expect_err("error");
        assert!(error.contains("cannot access"), "{error:?}");
        assert!(error.contains("does-not-exist"), "{error:?}");
    }

    #[test]
    fn files_over_32_mib_are_ignored_and_exactly_32_mib_is_kept() {
        let dir = TempDir::new("size");
        dir.write("small.go", b"package small\n");
        File::create(dir.join("at-limit.bin"))
            .expect("create at-limit")
            .set_len(MAX_FILE_BYTES)
            .expect("set length");
        File::create(dir.join("too-big.bin"))
            .expect("create too-big")
            .set_len(MAX_FILE_BYTES + 1)
            .expect("set length");
        let collection = collect_files(&root_option(&dir, &[])).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec!["at-limit.bin", "small.go"]
        );
        assert_eq!(collection.ignored.too_large, 1);
    }

    #[test]
    fn custom_max_file_size_changes_the_limit_and_zero_disables_it() {
        let dir = TempDir::new("custom-size");
        dir.write("small.go", b"package small\n");
        File::create(dir.join("at-limit.go"))
            .expect("create at-limit")
            .set_len(MIB)
            .expect("set length");
        File::create(dir.join("over-limit.go"))
            .expect("create over-limit")
            .set_len(MIB + 1)
            .expect("set length");

        let mut options = root_option(&dir, &[]);
        options.max_file_size = Some(MIB);
        let collection = collect_files(&options).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec!["at-limit.go", "small.go"]
        );
        assert_eq!(collection.ignored.too_large, 1);

        let mut options = root_option(&dir, &[]);
        options.max_file_size = None;
        let collection = collect_files(&options).expect("walk unlimited");
        assert_eq!(
            relative(&collection, dir.path()),
            vec!["at-limit.go", "over-limit.go", "small.go"]
        );
        assert_eq!(collection.ignored.too_large, 0);

        // An explicit file argument obeys the same threshold, unlike cloc.
        let mut options = options_for(vec![dir
            .join("over-limit.go")
            .to_string_lossy()
            .into_owned()]);
        options.max_file_size = Some(MIB);
        let collection = collect_files(&options).expect("explicit over limit");
        assert!(collection.files.is_empty());
        assert_eq!(collection.ignored.too_large, 1);
    }

    #[test]
    fn parse_list_strips_a_utf8_bom_and_crlf_line_endings() {
        assert_eq!(
            parse_list("\u{feff}one\r\ntwo\r\n# comment\r\n\r\n  three  \r\n"),
            vec!["one", "two", "  three  "]
        );
    }

    #[test]
    fn list_files_saved_with_a_bom_and_crlf_still_resolve() {
        let dir = TempDir::new("list-bom");
        dir.write("a.go", b"package a\n");
        dir.write("b.go", b"package b\n");
        let list = dir.join("inputs.txt");
        let body = format!(
            "{}\r\n{}\r\n",
            dir.join("a.go").display(),
            dir.join("b.go").display()
        );
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(body.as_bytes());
        fs::write(&list, bytes).expect("write list");
        let mut options = root_option(&dir, &[]);
        options.list_file = Some(list.to_string_lossy().into_owned());
        let collection = collect_files(&options).expect("list with BOM");
        assert_eq!(relative(&collection, dir.path()), vec!["a.go", "b.go"]);
    }

    #[test]
    fn exclude_list_files_saved_with_a_bom_and_crlf_still_exclude() {
        let dir = TempDir::new("exclude-bom");
        dir.write("keep.go", b"package keep\n");
        dir.write("drop.go", b"package drop\n");
        let list = dir.join("exclude.txt");
        let body = format!("{}\r\n", dir.join("drop.go").display());
        let mut bytes = vec![0xEF, 0xBB, 0xBF];
        bytes.extend_from_slice(body.as_bytes());
        fs::write(&list, bytes).expect("write list");
        let mut options = root_option(&dir, &[]);
        options.exclude_list_file = Some(list.to_string_lossy().into_owned());
        let collection = collect_files(&options).expect("exclude list with BOM");
        assert_eq!(relative(&collection, dir.path()), vec!["keep.go"]);
    }

    #[test]
    fn parent_gitignore_is_not_read() {
        let dir = TempDir::new("parents");
        dir.write(".gitignore", b"child/ignored.go\n");
        dir.write("child/keep.go", b"package keep\n");
        dir.write("child/ignored.go", b"package ignored\n");
        let child = dir.join("child");
        let options = options_for(vec![child.to_string_lossy().into_owned()]);
        let collection = collect_files(&options).expect("walk");
        assert_eq!(relative(&collection, &child), vec!["ignored.go", "keep.go"]);
    }

    #[test]
    fn extension_filters_apply_to_walked_and_explicit_files() {
        let dir = TempDir::new("ext");
        dir.write("main.go", b"package main\n");
        dir.write("UPPER.GO", b"package upper\n");
        dir.write("notes.txt", b"text\n");
        dir.write("Makefile", b"all:\n");
        let mut options = root_option(&dir, &[]);
        options.include_exts = vec!["go".to_string(), "txt".to_string()];
        let collection = collect_files(&options).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec!["UPPER.GO", "main.go", "notes.txt"]
        );

        let mut options = root_option(&dir, &[]);
        options.exclude_exts = vec!["txt".to_string(), "go".to_string()];
        let collection = collect_files(&options).expect("walk");
        assert_eq!(relative(&collection, dir.path()), vec!["Makefile"]);

        // Explicit files are filtered too.
        let mut options = root_option(&dir, &[&dir.join("notes.txt").to_string_lossy()]);
        options.include_exts = vec!["go".to_string()];
        let collection = collect_files(&options).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec!["UPPER.GO", "main.go"]
        );
        assert_eq!(
            collection.ignored.total(),
            0,
            "filtered files are not ignored"
        );
    }

    #[test]
    fn exclude_list_file_rejects_literal_file_and_directory_paths() {
        let dir = TempDir::new("exclude-list");
        dir.write("keep.go", b"package keep\n");
        dir.write("drop.go", b"package drop\n");
        dir.write("vendor/a.go", b"package a\n");
        dir.write("vendor/nested/b.go", b"package b\n");
        dir.write("sub/keep.go", b"package keep\n");
        let list = dir.join("exclude.txt");
        fs::write(
            &list,
            format!(
                "# comment\n\n{}\n{}\n",
                dir.join("drop.go").display(),
                dir.join("vendor").display()
            ),
        )
        .expect("write list");
        let mut options = root_option(&dir, &[]);
        options.exclude_list_file = Some(list.to_string_lossy().into_owned());
        let collection = collect_files(&options).expect("walk");
        assert_eq!(
            relative(&collection, dir.path()),
            vec!["keep.go", "sub/keep.go"]
        );
    }

    #[test]
    fn list_file_replaces_positional_inputs() {
        let dir = TempDir::new("list-file");
        dir.write("a.go", b"package a\n");
        dir.write("b.go", b"package b\n");
        let list = dir.join("inputs.txt");
        // Use an absolute entry so the test does not depend on (or mutate)
        // the process-wide working directory; the positional directory from
        // root_option must be ignored because --list-file replaces it.
        fs::write(
            &list,
            format!("# comment\n\n{}\n", dir.join("a.go").display()),
        )
        .expect("write list");
        let mut options = root_option(&dir, &[]);
        options.list_file = Some(list.to_string_lossy().into_owned());
        let collection = collect_files(&options).expect("list");
        assert_eq!(relative(&collection, dir.path()), vec!["a.go"]);
    }

    #[test]
    fn vcs_auto_without_git_warns_and_scans_normally() {
        let dir = TempDir::new("auto");
        dir.write("a.go", b"package a\n");
        let mut options = root_option(&dir, &[]);
        options.vcs = Vcs::Auto;
        let collection = collect_files(&options).expect("walk");
        assert_eq!(relative(&collection, dir.path()), vec!["a.go"]);
        assert!(
            collection
                .warnings
                .iter()
                .any(|warning| warning.contains("--vcs=auto: no git repository")),
            "{:?}",
            collection.warnings
        );
    }

    #[test]
    fn vcs_git_outside_a_repository_is_an_error() {
        let dir = TempDir::new("no-git");
        dir.write("a.go", b"package a\n");
        let mut options = root_option(&dir, &[]);
        options.vcs = Vcs::Git;
        let error = collect_files(&options).expect_err("not a repo");
        assert!(error.contains("not inside a git repository"), "{error:?}");
    }

    fn git_available() -> bool {
        Command::new("git")
            .arg("--version")
            .output()
            .map(|output| output.status.success())
            .unwrap_or(false)
    }

    fn git(dir: &Path, arguments: &[&str]) -> std::process::Output {
        Command::new("git")
            .current_dir(dir)
            .args(arguments)
            .output()
            .expect("run git")
    }

    #[test]
    fn vcs_git_uses_tracked_files_and_bypasses_gitignore() {
        if !git_available() {
            return;
        }
        let dir = TempDir::new("vcs-git");
        dir.write(".gitignore", b"ignored.go\n");
        dir.write("main.go", b"package main\n");
        dir.write("ignored.go", b"package ignored\n");
        dir.write("gone.go", b"package gone\n");
        dir.write("untracked.go", b"package untracked\n");
        assert!(git(dir.path(), &["init", "-q", "."]).status.success());
        assert!(
            git(dir.path(), &["add", ".gitignore", "main.go", "gone.go"])
                .status
                .success()
        );
        // ignored.go matches .gitignore but is tracked explicitly.
        assert!(git(dir.path(), &["add", "-f", "ignored.go"])
            .status
            .success());
        fs::remove_file(dir.join("gone.go")).expect("delete tracked file");

        let mut options = root_option(&dir, &[]);
        options.vcs = Vcs::Git;
        let collection = collect_files(&options).expect("vcs");
        assert_eq!(
            relative(&collection, dir.path()),
            vec![".gitignore", "ignored.go", "main.go"]
        );
        assert_eq!(
            collection.ignored.total(),
            0,
            "deleted tracked files are not ignored"
        );

        // A subdirectory input is limited to tracked paths below it.
        let sub = TempDir::new("vcs-git-unused");
        drop(sub);
        dir.write("sub/inner.go", b"package inner\n");
        assert!(git(dir.path(), &["add", "sub/inner.go"]).status.success());
        let mut options = options_for(vec![dir.join("sub").to_string_lossy().into_owned()]);
        options.vcs = Vcs::Git;
        let collection = collect_files(&options).expect("vcs subdir");
        assert_eq!(relative(&collection, &dir.join("sub")), vec!["inner.go"]);
    }
}
