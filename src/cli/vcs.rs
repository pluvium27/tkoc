//! Built-in git support for `--vcs=git` (and `--vcs=auto`).
//!
//! # Why read `.git/index` instead of spawning `git ls-files`?
//!
//! tkoc is a single WASI command compiled into the same `tkoc.wasm` that the
//! browser instantiates.  WASI preview1 has no process spawning, and the
//! module must keep exactly the same set of imports for both hosts, so the
//! CLI cannot shell out to git.  Reading the index directly (format versions
//! 2, 3 and 4) reproduces `git ls-files` for a local work tree using only the
//! preopened filesystem that wasmer already provides.
//!
//! The reader intentionally handles only the parts needed to get tracked
//! paths and each entry's mode: object hashes are skipped, checksums are not
//! verified, and index extensions are ignored except for the split-index
//! `link` marker, which is reported as an error rather than silently missing
//! entries.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};

/// One tracked path with the three forms later stages need.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackedFile {
    /// Path shown in reports: the input path joined with the indexed path.
    pub display: String,
    /// Indexed path relative to the scanned input (used by directory filters).
    pub relative: String,
    /// Normalized absolute path in the work tree (used for stat and dedupe).
    pub abs: String,
}

/// Tracked files below one input path plus non-fatal diagnostics.
#[derive(Debug, Default)]
pub struct Listing {
    pub files: Vec<TrackedFile>,
    pub warnings: Vec<String>,
}

/// Lexically normalizes a path to an absolute path without resolving
/// symlinks.  Relative paths are resolved against the (guest) working
/// directory; `..` and `.` are removed.  WASI always has a root, so popping
/// past it is a no-op.
pub fn absolute_normalized(path: &str) -> PathBuf {
    let raw = Path::new(path);
    let joined = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        std::env::current_dir()
            .unwrap_or_else(|_| PathBuf::from("/"))
            .join(raw)
    };
    normalize(&joined)
}

fn normalize(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                // At the root `pop` fails; ignore that `..`.
                let _ = out.pop();
            }
            Component::Normal(part) => out.push(part),
        }
    }
    out
}

/// Finds the work tree containing `path` by walking up to the nearest
/// directory that has a `.git` entry (a directory, or a gitfile for linked
/// work trees and submodules).
pub fn find_worktree_root(path: &Path) -> Option<PathBuf> {
    let start = match fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => path.to_path_buf(),
        _ => path.parent()?.to_path_buf(),
    };
    let mut current = start;
    loop {
        if current.join(".git").exists() {
            return Some(current);
        }
        let parent = current.parent()?;
        if parent == current {
            return None;
        }
        current = parent.to_path_buf();
    }
}

/// Resolves `<worktree>/.git` to the git directory that holds the index.
fn resolve_gitdir(worktree: &Path) -> Result<PathBuf, String> {
    let dot = worktree.join(".git");
    let metadata =
        fs::metadata(&dot).map_err(|error| format!("cannot read {}: {error}", dot.display()))?;
    if metadata.is_dir() {
        return Ok(dot);
    }
    if metadata.is_file() {
        let text = fs::read_to_string(&dot)
            .map_err(|error| format!("cannot read {}: {error}", dot.display()))?;
        let rest = text
            .strip_prefix("gitdir:")
            .ok_or_else(|| format!("malformed .git file at {}", dot.display()))?;
        // Only trim the line ending and surrounding spaces; a path may
        // contain spaces in the middle.
        let target = rest.trim();
        if target.is_empty() {
            return Err(format!("empty gitdir in {}", dot.display()));
        }
        let resolved = if Path::new(target).is_absolute() {
            PathBuf::from(target)
        } else {
            worktree.join(target)
        };
        let resolved = normalize(&resolved);
        let metadata = fs::metadata(&resolved).map_err(|error| {
            format!(
                "cannot access git directory {}: {error}",
                resolved.display()
            )
        })?;
        if !metadata.is_dir() {
            return Err(format!("gitdir {} is not a directory", resolved.display()));
        }
        return Ok(resolved);
    }
    Err(format!(
        "{} is neither a git directory nor a gitfile",
        dot.display()
    ))
}

/// SHA-1 object ids are the default; repositories created with
/// `--object-format=sha256` store 32-byte ids and announce it in
/// `extensions.objectFormat` in the common config.
fn object_id_len(gitdir: &Path) -> usize {
    let mut candidates = vec![gitdir.to_path_buf()];
    if let Ok(common) = fs::read_to_string(gitdir.join("commondir")) {
        let common = common.trim();
        if !common.is_empty() {
            let joined = if Path::new(common).is_absolute() {
                PathBuf::from(common)
            } else {
                gitdir.join(common)
            };
            candidates.push(normalize(&joined));
        }
    }
    for dir in candidates {
        if let Ok(config) = fs::read_to_string(dir.join("config")) {
            if config_uses_sha256(&config) {
                return 32;
            }
        }
    }
    20
}

fn config_uses_sha256(config: &str) -> bool {
    for raw_line in config.lines() {
        let line = raw_line.split(['#', ';']).next().unwrap_or("");
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim().trim_matches('"');
        let value = value.trim().trim_matches('"');
        let key_matches = key.eq_ignore_ascii_case("objectformat")
            || key.eq_ignore_ascii_case("extensions.objectformat");
        if key_matches && value.eq_ignore_ascii_case("sha256") {
            return true;
        }
    }
    false
}

/// Returns the tracked files below `root` (a file or directory).
///
/// `root` is the path exactly as the user wrote it; report paths keep that
/// spelling.  For a directory, only indexed paths below that directory are
/// returned.  For a file, the file is returned only when it is tracked; an
/// untracked explicit file produces a warning and no entry.
pub fn tracked_files(root: &str, include_submodules: bool) -> Result<Listing, String> {
    let root_abs = absolute_normalized(root);
    let metadata = fs::metadata(&root_abs)
        .map_err(|error| format!("--vcs=git: cannot access {root}: {error}"))?;
    let root_is_dir = metadata.is_dir();
    let worktree = find_worktree_root(&root_abs).ok_or_else(|| {
        format!(
            "--vcs=git: {root} is not inside a git repository (no .git directory or file found)"
        )
    })?;
    let scope_rel = relative_to(&worktree, &root_abs)?;
    let gitdir = resolve_gitdir(&worktree)?;
    let scope = if root_is_dir {
        if scope_rel.is_empty() {
            Scope::All
        } else {
            Scope::DirPrefix(format!("{scope_rel}/"))
        }
    } else {
        Scope::File(scope_rel.clone())
    };

    let mut raw = Vec::new();
    let mut warnings = Vec::new();
    let mut visited = BTreeSet::new();
    expand_repo(
        &worktree,
        &gitdir,
        "",
        &scope,
        include_submodules,
        &mut raw,
        &mut warnings,
        &mut visited,
        0,
    )?;

    let mut files = Vec::new();
    let mut seen = BTreeSet::new();
    let mut matched_file = false;
    for (full, abs) in raw {
        let relative = match &scope {
            Scope::All => full.clone(),
            Scope::DirPrefix(prefix) => match full.strip_prefix(prefix.as_str()) {
                Some(relative) => relative.to_string(),
                None => continue,
            },
            Scope::File(file) => {
                if full != *file {
                    continue;
                }
                matched_file = true;
                String::new()
            }
        };
        let display = join_display(root, &relative);
        let abs_string = abs.to_string_lossy().into_owned();
        if seen.insert(abs_string.clone()) {
            files.push(TrackedFile {
                display,
                relative,
                abs: abs_string,
            });
        }
    }
    if matches!(scope, Scope::File(_)) && !matched_file {
        warnings.push(format!("--vcs=git: {root} is not tracked; skipping"));
    }
    Ok(Listing { files, warnings })
}

/// True when a directory component of an indexed path is in the
/// `--exclude`/`--exclude-dir` list.  The final component is a file name and is
/// not treated as a directory (even if it has no extension).
pub fn path_has_excluded_dir(relative: &str, excludes: &[String]) -> bool {
    if excludes.is_empty() {
        return false;
    }
    let mut parts: Vec<&str> = relative.split('/').collect();
    parts.pop();
    parts
        .into_iter()
        .any(|part| excludes.iter().any(|excluded| excluded == part))
}

fn join_display(root: &str, relative: &str) -> String {
    if relative.is_empty() {
        return root.to_string();
    }
    let trimmed = root.trim_end_matches('/');
    if trimmed.is_empty() {
        format!("/{relative}")
    } else {
        format!("{trimmed}/{relative}")
    }
}

/// Path of `path` below `root`, with `/` separators and no leading slash.
fn relative_to(root: &Path, path: &Path) -> Result<String, String> {
    let relative = path.strip_prefix(root).map_err(|_| {
        format!(
            "{} is not below the git work tree {}",
            path.display(),
            root.display()
        )
    })?;
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => return Err(format!("unsupported path component in {}", path.display())),
        }
    }
    Ok(parts.join("/"))
}

/// Which indexed paths belong to the requested input.
enum Scope {
    /// The whole work tree.
    All,
    /// A directory inside the work tree; the prefix ends in `/`.
    DirPrefix(String),
    /// A single file path inside the work tree.
    File(String),
}

impl Scope {
    fn allows(&self, path: &str) -> bool {
        match self {
            Scope::All => true,
            Scope::DirPrefix(prefix) => path.starts_with(prefix.as_str()),
            Scope::File(file) => path == file,
        }
    }
}

/// Reads one repository's index, recursing into initialized submodules when
/// requested.  `prefix` is the path of `worktree` relative to the original
/// top-level work tree, so every entry gets its full top-level-relative path.
#[allow(clippy::too_many_arguments)]
fn expand_repo(
    worktree: &Path,
    gitdir: &Path,
    prefix: &str,
    scope: &Scope,
    include_submodules: bool,
    out: &mut Vec<(String, PathBuf)>,
    warnings: &mut Vec<String>,
    visited: &mut BTreeSet<String>,
    depth: usize,
) -> Result<(), String> {
    if depth > 32 {
        return Err("--vcs=git: submodule nesting is deeper than 32 levels".to_string());
    }
    if !visited.insert(worktree.to_string_lossy().into_owned()) {
        return Ok(());
    }
    let index_path = gitdir.join("index");
    let data = match fs::read(&index_path) {
        Ok(data) => data,
        // A freshly initialized repository has no index yet; so does an
        // un-checked-out submodule.  `git ls-files` prints nothing for both.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(format!(
                "--vcs=git: failed to read {}: {error}",
                index_path.display()
            ))
        }
    };
    let oid_len = object_id_len(gitdir);
    let entries = parse_index(&data, oid_len)
        .map_err(|error| format!("--vcs=git: {}: {error}", index_path.display()))?;
    for entry in entries {
        let path = match String::from_utf8(entry.path) {
            Ok(path) => path,
            Err(_) => {
                warnings.push(format!(
                    "--vcs=git: skipping a non-UTF-8 index path in {}",
                    gitdir.display()
                ));
                continue;
            }
        };
        if let Err(reason) = validate_index_path(&path) {
            warnings.push(format!(
                "--vcs=git: skipping index entry {:?}: {reason}",
                path
            ));
            continue;
        }
        let full = format!("{prefix}{path}");
        let in_scope = scope.allows(&full);
        match entry.mode & 0o170000 {
            0o160000 => {
                // Gitlink / submodule: only the directory itself is in the
                // superproject index, never its files.
                if !include_submodules || !in_scope {
                    continue;
                }
                let sub_dir = worktree.join(&path);
                if !sub_dir.join(".git").exists() {
                    warnings.push(format!(
                        "--vcs=git: submodule {full} is not initialized; skipping"
                    ));
                    continue;
                }
                let sub_gitdir = resolve_gitdir(&sub_dir)?;
                let sub_prefix = format!("{full}/");
                expand_repo(
                    &sub_dir,
                    &sub_gitdir,
                    &sub_prefix,
                    scope,
                    include_submodules,
                    out,
                    warnings,
                    visited,
                    depth + 1,
                )?;
            }
            0o040000 => {
                // A tree entry appears when the sparse index is enabled.
                // Expanding it would require reading git objects; fail
                // loudly instead of silently missing the files below it.
                if in_scope {
                    return Err(format!(
                        "--vcs=git: sparse index entries are not supported ({} in {}); disable index.sparse in that repository",
                        full,
                        gitdir.display()
                    ));
                }
            }
            _ => {
                if in_scope {
                    out.push((full, worktree.join(&path)));
                }
            }
        }
    }
    Ok(())
}

fn validate_index_path(path: &str) -> Result<(), &'static str> {
    if path.is_empty() {
        return Err("empty path");
    }
    if path.starts_with('/') {
        return Err("absolute path");
    }
    if path.contains('\0') {
        return Err("NUL byte");
    }
    for part in path.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err("invalid path component");
        }
    }
    Ok(())
}

#[derive(Debug)]
struct RawEntry {
    path: Vec<u8>,
    mode: u32,
}

/// Parses an index file.  Versions 2, 3 and 4 are supported.  The trailing
/// hash is not verified (tkoc has no SHA-1/SHA-256 verifier and every entry
/// offset is bounds-checked), but extensions are walked to detect the
/// split-index `link` marker.
fn parse_index(data: &[u8], oid_len: usize) -> Result<Vec<RawEntry>, String> {
    let hash_len = oid_len;
    if data.len() < 12 + hash_len {
        return Err("index is too short".to_string());
    }
    if &data[..4] != b"DIRC" {
        return Err("not a git index (missing DIRC signature)".to_string());
    }
    let version = read_u32(data, 4)?;
    if !(2..=4).contains(&version) {
        return Err(format!(
            "unsupported git index version {version} (expected 2, 3 or 4)"
        ));
    }
    let count = read_u32(data, 8)? as usize;
    let mut pos = 12usize;
    let mut previous: Vec<u8> = Vec::new();
    let mut entries = Vec::new();
    for _ in 0..count {
        let entry_start = pos;
        let fixed_end = pos
            .checked_add(40)
            .ok_or_else(|| "index offset overflow".to_string())?;
        if fixed_end > data.len() {
            return Err("truncated index entry".to_string());
        }
        let mode = read_u32(data, pos + 24)?;
        pos = fixed_end;
        pos = pos
            .checked_add(oid_len)
            .ok_or_else(|| "index offset overflow".to_string())?;
        let flags_end = pos
            .checked_add(2)
            .ok_or_else(|| "index offset overflow".to_string())?;
        if flags_end > data.len() {
            return Err("truncated index entry".to_string());
        }
        let flags = u16::from_be_bytes([data[pos], data[pos + 1]]);
        pos = flags_end;
        // Fixed part = 10 stat fields + object id + flags (16 bits).
        let mut fixed_len = 42 + oid_len;
        if flags & 0x4000 != 0 {
            if version < 3 {
                return Err("extended flags are only valid in index version 3 or later".to_string());
            }
            let extended_end = pos
                .checked_add(2)
                .ok_or_else(|| "index offset overflow".to_string())?;
            if extended_end > data.len() {
                return Err("truncated index entry".to_string());
            }
            pos = extended_end;
            fixed_len += 2;
        }
        if version == 4 {
            let strip = decode_varint(data, &mut pos)?;
            let nul = find_nul(data, pos)?;
            let suffix = &data[pos..nul];
            pos = nul + 1;
            if strip > previous.len() {
                return Err("invalid prefix compression in index version 4".to_string());
            }
            let mut path = Vec::with_capacity(previous.len() - strip + suffix.len());
            path.extend_from_slice(&previous[..previous.len() - strip]);
            path.extend_from_slice(suffix);
            previous = path.clone();
            entries.push(RawEntry { path, mode });
        } else {
            let name_len = (flags & 0x0fff) as usize;
            let path = if name_len < 0x0fff {
                let end = pos
                    .checked_add(name_len)
                    .ok_or_else(|| "index offset overflow".to_string())?;
                if end > data.len() {
                    return Err("truncated index entry name".to_string());
                }
                data[pos..end].to_vec()
            } else {
                // 0xFFF means the name is at least 4095 bytes long and is
                // NUL-terminated; its real length is discovered below.
                let nul = find_nul(data, pos)?;
                data[pos..nul].to_vec()
            };
            // Every v2/v3 entry has at least one NUL after the name and is
            // then padded so the whole entry is a multiple of 8 bytes.
            let entry_len = fixed_len
                .checked_add(path.len())
                .and_then(|value| value.checked_add(1))
                .and_then(align8)
                .ok_or_else(|| "index entry is too long".to_string())?;
            let next = entry_start
                .checked_add(entry_len)
                .ok_or_else(|| "index offset overflow".to_string())?;
            if next > data.len() {
                return Err("truncated index entry".to_string());
            }
            previous = path.clone();
            pos = next;
            entries.push(RawEntry { path, mode });
        }
    }
    let end = data.len() - hash_len;
    if pos > end {
        return Err("index entries overrun the trailing checksum".to_string());
    }
    let mut ext = pos;
    while ext + 8 <= end {
        let signature = &data[ext..ext + 4];
        let size = read_u32(data, ext + 4)? as usize;
        let data_start = ext + 8;
        let data_end = data_start
            .checked_add(size)
            .ok_or_else(|| "index extension size overflow".to_string())?;
        if data_end > end {
            return Err("index extension overruns the trailing checksum".to_string());
        }
        if signature == b"link" {
            return Err(
                "split index (core.splitIndex) is not supported; run 'git update-index --no-split-index' in that repository"
                    .to_string(),
            );
        }
        ext = data_end;
    }
    Ok(entries)
}

fn align8(value: usize) -> Option<usize> {
    value.checked_add(7).map(|rounded| rounded & !7)
}

fn find_nul(data: &[u8], from: usize) -> Result<usize, String> {
    data.get(from..)
        .and_then(|rest| rest.iter().position(|byte| *byte == 0))
        .map(|offset| from + offset)
        .ok_or_else(|| "unterminated path in git index".to_string())
}

fn read_u32(data: &[u8], at: usize) -> Result<u32, String> {
    let end = at
        .checked_add(4)
        .ok_or_else(|| "index offset overflow".to_string())?;
    let bytes = data
        .get(at..end)
        .ok_or_else(|| "truncated git index".to_string())?;
    Ok(u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// git's offset varint (cache.h decode_varint), used by index version 4 for
/// the number of bytes to strip from the previous path.
fn decode_varint(data: &[u8], pos: &mut usize) -> Result<usize, String> {
    let mut byte = *data
        .get(*pos)
        .ok_or_else(|| "truncated index entry".to_string())?;
    *pos += 1;
    let mut value = (byte & 0x7f) as usize;
    while byte & 0x80 != 0 {
        value = value
            .checked_add(1)
            .ok_or_else(|| "invalid index varint".to_string())?;
        if value > (usize::MAX >> 7) {
            return Err("invalid index varint".to_string());
        }
        byte = *data
            .get(*pos)
            .ok_or_else(|| "truncated index entry".to_string())?;
        *pos += 1;
        value = (value << 7) | ((byte & 0x7f) as usize);
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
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
                "tkoc-vcs-test-{tag}-{}-{}",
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

    fn git_ok(dir: &Path, arguments: &[&str]) {
        let output = git(dir, arguments);
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            arguments,
            String::from_utf8_lossy(&output.stderr)
        );
    }

    /// Runs `git -c core.quotepath=false ls-files -z` so spaces and non-ASCII
    /// names come back verbatim (git would otherwise octal-escape them).
    fn git_ls_files(dir: &Path, extra: &[&str]) -> Vec<String> {
        let mut arguments = vec!["-c", "core.quotepath=false", "ls-files", "-z"];
        arguments.extend_from_slice(extra);
        let output = git(dir, &arguments);
        assert!(
            output.status.success(),
            "git ls-files failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        output
            .stdout
            .split(|byte| *byte == 0)
            .filter(|path| !path.is_empty())
            .map(|path| String::from_utf8(path.to_vec()).expect("UTF-8 path"))
            .collect()
    }

    fn sorted_listing(listing: &Listing, root: &str) -> Vec<String> {
        let prefix = format!("{}/", root.trim_end_matches('/'));
        let mut values: Vec<String> = listing
            .files
            .iter()
            .map(|file| {
                file.display
                    .strip_prefix(&prefix)
                    .map(str::to_string)
                    .unwrap_or_else(|| file.display.clone())
            })
            .collect();
        values.sort();
        values
    }

    fn sorted(mut values: Vec<String>) -> Vec<String> {
        values.sort();
        values
    }

    fn init_repo(dir: &Path) {
        git_ok(dir, &["init", "-q", "."]);
        git_ok(dir, &["config", "user.email", "tkoc@example.invalid"]);
        git_ok(dir, &["config", "user.name", "tkoc test"]);
    }

    #[test]
    fn malformed_indexes_are_errors_not_panics() {
        assert!(parse_index(&[], 20).is_err());
        assert!(parse_index(b"DIRC", 20).is_err());
        let mut data = vec![0u8; 12 + 20];
        data[..4].copy_from_slice(b"DIRC");
        data[4..8].copy_from_slice(&5u32.to_be_bytes());
        let error = parse_index(&data, 20).expect_err("version 5");
        assert!(error.contains("version 5"), "{error}");
        data[4..8].copy_from_slice(&2u32.to_be_bytes());
        data[8..12].copy_from_slice(&1u32.to_be_bytes());
        let error = parse_index(&data, 20).expect_err("truncated entry");
        assert!(error.contains("truncated"), "{error}");
    }

    #[test]
    fn index_versions_extended_flags_and_scopes_match_git_ls_files() {
        if !git_available() {
            return;
        }
        let dir = TempDir::new("formats");
        dir.write(".gitignore", b"ignored.go\n");
        dir.write("main.go", b"package main\n");
        dir.write("sub dir/中文 文件.go", b"package cn\n");
        dir.write("ignored.go", b"package ignored\n");
        dir.write("gone.go", b"package gone\n");
        init_repo(dir.path());
        git_ok(
            dir.path(),
            &[
                "add",
                ".gitignore",
                "main.go",
                "sub dir/中文 文件.go",
                "gone.go",
            ],
        );
        // ignored.go matches .gitignore but is tracked explicitly.
        git_ok(dir.path(), &["add", "-f", "ignored.go"]);
        // A tracked file that has been deleted from the work tree stays in
        // the index (and in git ls-files) until the deletion is staged.
        fs::remove_file(dir.join("gone.go")).expect("delete tracked file");
        // An untracked file next to the tracked ones must not appear.
        dir.write("untracked.go", b"package untracked\n");

        let root = dir.path().to_string_lossy().into_owned();
        let expected = sorted(git_ls_files(dir.path(), &[]));
        assert!(expected.contains(&"sub dir/中文 文件.go".to_string()));
        assert!(expected.contains(&"gone.go".to_string()));
        assert!(!expected.contains(&"untracked.go".to_string()));
        assert_eq!(expected.len(), 5, "{expected:?}");

        for version in ["2", "3", "4"] {
            git_ok(dir.path(), &["update-index", "--index-version", version]);
            if version == "3" {
                // Version 3 plus an extended flag (skip-worktree) exercises
                // the 64-byte entry header.
                git_ok(dir.path(), &["update-index", "--skip-worktree", "main.go"]);
            }
            let listing = tracked_files(&root, false).expect("listing");
            assert_eq!(
                sorted_listing(&listing, &root),
                expected,
                "index version {version}"
            );
            if version == "3" {
                git_ok(
                    dir.path(),
                    &["update-index", "--no-skip-worktree", "main.go"],
                );
            }
        }

        // A subdirectory input is limited to tracked paths below it, like
        // running git ls-files from that directory.
        let sub = dir.join("sub dir");
        let sub_root = sub.to_string_lossy().into_owned();
        let listing = tracked_files(&sub_root, false).expect("subdir listing");
        assert_eq!(
            sorted_listing(&listing, &sub_root),
            sorted(git_ls_files(&sub, &[]))
        );

        // An untracked explicit file produces a warning and no entry.
        let untracked = dir.join("untracked.go");
        let listing = tracked_files(&untracked.to_string_lossy(), false).expect("file listing");
        assert!(listing.files.is_empty());
        assert!(listing.warnings.iter().any(|w| w.contains("not tracked")));
    }

    #[test]
    fn sha256_repository_index_is_read() {
        if !git_available() {
            return;
        }
        let dir = TempDir::new("sha256");
        if !git(dir.path(), &["init", "-q", "--object-format=sha256", "."])
            .status
            .success()
        {
            return; // old git without SHA-256 repositories
        }
        dir.write("main.go", b"package main\n");
        git_ok(dir.path(), &["add", "main.go"]);
        assert!(fs::read_to_string(dir.join(".git/config"))
            .expect("config")
            .contains("sha256"));
        let root = dir.path().to_string_lossy().into_owned();
        assert_eq!(object_id_len(&dir.join(".git")), 32);
        let listing = tracked_files(&root, false).expect("sha256 listing");
        assert_eq!(sorted_listing(&listing, &root), vec!["main.go"]);
    }

    #[test]
    fn gitfile_worktree_index_is_read() {
        if !git_available() {
            return;
        }
        let repo = TempDir::new("worktree repo");
        repo.write("main.go", b"package main\n");
        repo.write("sub dir/中文 文件.go", b"package cn\n");
        init_repo(repo.path());
        git_ok(repo.path(), &["add", "."]);
        let commit = git(
            repo.path(),
            &["-c", "commit.gpgsign=false", "commit", "-qm", "init"],
        );
        if !commit.status.success() {
            return;
        }
        // Use a holder whose path contains a space: the .git file then points
        // at a gitdir path containing a space.
        let holder = TempDir::new("worktree holder");
        let worktree = holder.join("checkout");
        let add = git(
            repo.path(),
            &[
                "worktree",
                "add",
                "-q",
                "--detach",
                worktree.to_string_lossy().as_ref(),
                "HEAD",
            ],
        );
        if !add.status.success() {
            return;
        }
        let dot_git = fs::read_to_string(worktree.join(".git")).expect("gitfile");
        assert!(dot_git.starts_with("gitdir:"), "{dot_git:?}");
        let root = worktree.to_string_lossy().into_owned();
        let listing = tracked_files(&root, false).expect("worktree listing");
        assert_eq!(
            sorted_listing(&listing, &root),
            sorted(git_ls_files(&worktree, &[]))
        );
    }

    #[test]
    fn submodules_are_read_only_with_include_submodules() {
        if !git_available() {
            return;
        }
        let source = TempDir::new("submodule source");
        source.write("lib.go", b"package lib\n");
        source.write("中文.go", b"package cn\n");
        init_repo(source.path());
        git_ok(source.path(), &["add", "."]);
        if !git(
            source.path(),
            &["-c", "commit.gpgsign=false", "commit", "-qm", "sub"],
        )
        .status
        .success()
        {
            return;
        }

        let superproject = TempDir::new("superproject");
        superproject.write("main.go", b"package main\n");
        init_repo(superproject.path());
        git_ok(superproject.path(), &["add", "main.go"]);
        if !git(
            superproject.path(),
            &["-c", "commit.gpgsign=false", "commit", "-qm", "super"],
        )
        .status
        .success()
        {
            return;
        }
        let add = git(
            superproject.path(),
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                source.path().to_string_lossy().as_ref(),
                "libs/sub",
            ],
        );
        if !add.status.success() {
            return;
        }
        git_ok(
            superproject.path(),
            &["-c", "commit.gpgsign=false", "commit", "-qm", "submodule"],
        );
        let root = superproject.path().to_string_lossy().into_owned();

        let without = tracked_files(&root, false).expect("without submodules");
        let without_paths = sorted_listing(&without, &root);
        assert!(
            without_paths.contains(&"main.go".to_string()),
            "{without_paths:?}"
        );
        assert!(without_paths.contains(&".gitmodules".to_string()));
        assert!(!without_paths
            .iter()
            .any(|path| path.starts_with("libs/sub/")));

        let with = tracked_files(&root, true).expect("with submodules");
        assert_eq!(
            sorted_listing(&with, &root),
            sorted(git_ls_files(superproject.path(), &["--recurse-submodules"]))
        );

        // After deinitialization the submodule has no .git pointer: the
        // superproject's files are still listed and the submodule is skipped
        // with a warning.
        let deinit = git(
            superproject.path(),
            &["submodule", "deinit", "-f", "libs/sub"],
        );
        if deinit.status.success() {
            let listing = tracked_files(&root, true).expect("deinitialized submodule");
            assert!(
                listing
                    .warnings
                    .iter()
                    .any(|warning| warning.contains("not initialized")),
                "{:?}",
                listing.warnings
            );
            assert!(!sorted_listing(&listing, &root)
                .iter()
                .any(|path| path.starts_with("libs/sub/")));
        }
    }

    #[test]
    fn unusual_index_entries_match_git_ls_files() {
        if !git_available() {
            return;
        }
        let dir = TempDir::new("unusual");
        init_repo(dir.path());
        dir.write("main.go", b"package main\n");
        dir.write("conflict.go", b"package base\n");
        dir.write("-dash.go", b"package dash\n");
        dir.write("unchanged.go", b"package unchanged\n");
        dir.write("intent.go", b"package intent\n");
        #[cfg(unix)]
        std::os::unix::fs::symlink("main.go", dir.join("link.go")).expect("symlink");
        let mut add = vec![
            "add",
            "--",
            "main.go",
            "conflict.go",
            "-dash.go",
            "unchanged.go",
        ];
        #[cfg(unix)]
        add.push("link.go");
        git_ok(dir.path(), &add);
        git_ok(
            dir.path(),
            &["-c", "commit.gpgsign=false", "commit", "-qm", "base"],
        );
        git_ok(
            dir.path(),
            &["update-index", "--assume-unchanged", "unchanged.go"],
        );
        // Two branches edit the same file; merging leaves three unmerged
        // stages for conflict.go while intent.go stays intent-to-add.
        git_ok(dir.path(), &["checkout", "-q", "-b", "side"]);
        dir.write("conflict.go", b"package side\n");
        git_ok(
            dir.path(),
            &["-c", "commit.gpgsign=false", "commit", "-qam", "side"],
        );
        git_ok(dir.path(), &["checkout", "-q", "-"]);
        dir.write("conflict.go", b"package main\n");
        git_ok(
            dir.path(),
            &["-c", "commit.gpgsign=false", "commit", "-qam", "main"],
        );
        let merge = git(dir.path(), &["merge", "side"]);
        assert!(!merge.status.success(), "expected a merge conflict");
        git_ok(dir.path(), &["add", "-N", "intent.go"]);

        let root = dir.path().to_string_lossy().into_owned();
        let listing = tracked_files(&root, false).expect("listing");
        let mut expected = git_ls_files(dir.path(), &[]);
        expected.sort();
        expected.dedup();
        let listed = sorted_listing(&listing, &root);
        assert_eq!(listed, expected);
        for path in [
            "main.go",
            "conflict.go",
            "unchanged.go",
            "intent.go",
            "-dash.go",
        ] {
            assert!(
                listed.contains(&path.to_string()),
                "{path} missing from {listed:?}"
            );
        }
        assert_eq!(
            listed.iter().filter(|path| *path == "conflict.go").count(),
            1,
            "unmerged stages are counted once"
        );
        #[cfg(unix)]
        assert!(listed.contains(&"link.go".to_string()));
    }

    #[cfg(unix)]
    #[test]
    fn non_utf8_index_paths_are_skipped_with_a_warning() {
        use std::ffi::OsStr;
        use std::os::unix::ffi::OsStrExt;
        if !git_available() {
            return;
        }
        let dir = TempDir::new("nonutf8");
        init_repo(dir.path());
        dir.write("main.go", b"package main\n");
        let weird = OsStr::from_bytes(b"bad-\xff.go");
        fs::write(dir.path().join(weird), b"package bad\n").expect("write non-UTF-8 file");
        git_ok(dir.path(), &["add", "-A"]);
        let root = dir.path().to_string_lossy().into_owned();
        let listing = tracked_files(&root, false).expect("listing");
        assert_eq!(sorted_listing(&listing, &root), vec!["main.go"]);
        assert!(
            listing
                .warnings
                .iter()
                .any(|warning| warning.contains("non-UTF-8")),
            "{:?}",
            listing.warnings
        );
    }

    #[test]
    fn split_index_is_reported_and_missing_index_is_empty() {
        if !git_available() {
            return;
        }
        let dir = TempDir::new("split");
        init_repo(dir.path());
        let root = dir.path().to_string_lossy().into_owned();
        // No index yet: git ls-files prints nothing, and so does tkoc.
        let fresh = tracked_files(&root, false).expect("fresh repository");
        assert!(fresh.files.is_empty());

        dir.write("main.go", b"package main\n");
        git_ok(dir.path(), &["add", "main.go"]);
        git_ok(dir.path(), &["update-index", "--split-index"]);
        let error = tracked_files(&root, false).expect_err("split index");
        assert!(error.contains("split index"), "{error}");
        assert!(error.contains("no-split-index"), "{error}");

        git_ok(dir.path(), &["update-index", "--no-split-index"]);
        let listing = tracked_files(&root, false).expect("after no-split-index");
        assert_eq!(sorted_listing(&listing, &root), vec!["main.go"]);
    }
}
