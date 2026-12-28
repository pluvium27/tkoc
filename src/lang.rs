//! Path -> language display name.
//!
//! This is a direct port of tkoc v1's `internal/lang` package. Detection order:
//! well-known file names, compound suffixes, the `.m` Objective-C/MATLAB rule,
//! extension lookup, then a shebang when the extension is unknown. Unknown
//! files are `Other`; the engine still counts their tokens.

use crate::lang_data::{COMPOUND_SUFFIXES, EXTENSIONS, OBJECTIVE_C_MARKERS, SHEBANG_LANGUAGES};

const OTHER_LANGUAGE: &str = "Other";
const UTF8_BOM: &[u8] = &[0xEF, 0xBB, 0xBF];

/// Returns a display language name; unknown text is `"Other"`.
///
/// `head` is the first bytes of the file (normally up to 1024). It is only
/// consulted to resolve `.m` files and to read a shebang when the path does
/// not yield a language. This function never panics.
pub fn detect(path: &str, head: &[u8]) -> &'static str {
    let base = base_name(path);
    if let Some(name) = detect_special_name(base) {
        return name;
    }
    let lower = base.to_ascii_lowercase();
    if let Some(name) = detect_compound_suffix(&lower) {
        return name;
    }
    let ext = extension_of(&lower);
    if ext == ".m" {
        return detect_m(head);
    }
    if let Some(name) = lookup_extension(ext) {
        return name;
    }
    if let Some(name) = detect_shebang(head) {
        return name;
    }
    OTHER_LANGUAGE
}

/// Final path element, accepting both `/` and `\` separators.
fn base_name(path: &str) -> &str {
    match path.rfind(|c| c == '/' || c == '\\') {
        Some(i) => &path[i + 1..],
        None => path,
    }
}

/// Lower-case final extension including the leading dot, or `""`.
/// Dotfiles such as `.editorconfig` therefore yield the whole name.
fn extension_of(lower_base: &str) -> &str {
    match lower_base.rfind('.') {
        Some(i) => &lower_base[i..],
        None => "",
    }
}

/// Resolves suffixes whose final component is a less specific language.
fn detect_compound_suffix(lower_base: &str) -> Option<&'static str> {
    for &(suffix, language) in COMPOUND_SUFFIXES {
        if lower_base.ends_with(suffix) {
            return Some(language);
        }
    }
    None
}

/// Resolves well-known file names that are not driven by their extension.
/// Most names are matched case-insensitively; the Bazel names are matched
/// case-sensitively by convention.
fn detect_special_name(base: &str) -> Option<&'static str> {
    if base.is_empty() {
        return None;
    }

    // Bazel/Buck workspace files are upper-case by convention. Matching these
    // exactly keeps an ordinary lower-case build script out of the Bazel bucket.
    match base {
        "BUILD" | "BUILD.bazel" | "WORKSPACE" | "WORKSPACE.bazel" | "MODULE.bazel" | "BUCK"
        | "TARGETS" => return Some("Bazel"),
        _ => {}
    }

    let lower = base.to_ascii_lowercase();
    let lower = lower.as_str();
    match lower {
        "makefile" | "gnumakefile" | "bsdmakefile" => return Some("Makefile"),
        "dockerfile" | "containerfile" => return Some("Dockerfile"),
        "cmakelists.txt" => return Some("CMake"),
        "jenkinsfile" => return Some("Groovy"),
        "gemfile" | "gemfile.lock" | "rakefile" | "vagrantfile" | "guardfile" | "podfile"
        | "fastfile" | "appfile" | "berksfile" | "brewfile" | "capfile" | "puppetfile"
        | "thorfile" | "dangerfile" | "deliverfile" | "snapfile" | "scanfile" | "buildfile"
        | "podspec" => return Some("Ruby"),
        "meson.build" | "meson_options.txt" | "meson.options" => return Some("Meson"),
        "sconstruct" | "sconscript" | "snakefile" => return Some("Python"),
        ".vimrc" | ".gvimrc" | "vimrc" | "gvimrc" | "_vimrc" => return Some("Vim Script"),
        ".bashrc" | ".bash_profile" | ".bash_login" | ".bash_logout" | ".bash_aliases" => {
            return Some("Bourne Again Shell")
        }
        ".profile" | ".kshrc" | ".ashrc" => return Some("Bourne Shell"),
        ".zshrc" | ".zprofile" | ".zlogin" | ".zlogout" | ".zshenv" => return Some("zsh"),
        ".cshrc" | ".tcshrc" => return Some("C Shell"),
        _ => {}
    }

    if lower == "makefile.pl" {
        // ExtUtils::MakeMaker: a Perl build script, not a makefile.
        return Some("Perl");
    }
    for &(prefix, language) in &[
        ("makefile.", "Makefile"),
        ("gnumakefile.", "Makefile"),
        ("bsdmakefile.", "Makefile"),
        ("dockerfile.", "Dockerfile"),
        ("containerfile.", "Dockerfile"),
        ("jenkinsfile.", "Groovy"),
    ] {
        if lower.starts_with(prefix) {
            return Some(language);
        }
    }
    None
}

fn lookup_extension(ext: &str) -> Option<&'static str> {
    EXTENSIONS
        .binary_search_by(|(key, _)| (*key).cmp(ext))
        .ok()
        .map(|index| EXTENSIONS[index].1)
}

fn lookup_shebang(interpreter: &str) -> Option<&'static str> {
    SHEBANG_LANGUAGES
        .binary_search_by(|(key, _)| (*key).cmp(interpreter))
        .ok()
        .map(|index| SHEBANG_LANGUAGES[index].1)
}

fn strip_utf8_bom(head: &[u8]) -> &[u8] {
    head.strip_prefix(UTF8_BOM).unwrap_or(head)
}

/// Resolves the Objective-C/MATLAB ambiguity for `.m` files.
///
/// MATLAB wins on a line starting with `%` or with the keyword
/// `function`/`classdef`; Objective-C wins on any of its unmistakable markers
/// and is the default.
fn detect_m(head: &[u8]) -> &'static str {
    let head = strip_utf8_bom(head);
    for marker in OBJECTIVE_C_MARKERS {
        if contains_bytes(head, marker.as_bytes()) {
            return "Objective-C";
        }
    }
    for raw_line in head.split(|&byte| byte == b'\n') {
        let line = trim_line_start(raw_line);
        if line.is_empty() {
            continue;
        }
        if line[0] == b'%' {
            return "MATLAB";
        }
        if has_keyword_at_start(line, b"function") || has_keyword_at_start(line, b"classdef") {
            return "MATLAB";
        }
    }
    "Objective-C"
}

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.len() < needle.len() {
        return false;
    }
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

/// Mirrors `bytes.TrimLeft(line, " \t\r")` from v1.
fn trim_line_start(mut line: &[u8]) -> &[u8] {
    while let Some((&first, rest)) = line.split_first() {
        if first == b' ' || first == b'\t' || first == b'\r' {
            line = rest;
        } else {
            break;
        }
    }
    line
}

/// True when `line` starts with the ASCII keyword `kw` and the next byte (if
/// any) cannot continue an identifier.
fn has_keyword_at_start(line: &[u8], kw: &[u8]) -> bool {
    if line.len() < kw.len() || &line[..kw.len()] != kw {
        return false;
    }
    match line.get(kw.len()) {
        None => true,
        Some(&next) => !(next == b'_' || next.is_ascii_alphanumeric()),
    }
}

/// Reads a `#!` line from `head` when no known extension applied.
fn detect_shebang(head: &[u8]) -> Option<&'static str> {
    let head = strip_utf8_bom(head);
    if head.len() < 2 || head[0] != b'#' || head[1] != b'!' {
        return None;
    }
    let mut line = &head[2..];
    if let Some(index) = line.iter().position(|&byte| byte == b'\n') {
        line = &line[..index];
    }
    while line.last() == Some(&b'\r') {
        line = &line[..line.len() - 1];
    }
    let line = String::from_utf8_lossy(line);
    let fields: Vec<&str> = line.split_whitespace().collect();
    let first = *fields.first()?;
    let mut interpreter = interpreter_name(first);
    if interpreter == "env" {
        interpreter = env_interpreter(&fields[1..]);
    }
    if interpreter.is_empty() {
        return None;
    }
    lookup_shebang(&interpreter)
}

/// Canonicalizes an interpreter path or basename: strips quotes, directories
/// (both separators), an `.exe` suffix, and a trailing version number.
fn interpreter_name(field: &str) -> String {
    let field = field.trim_matches(|c| c == '"' || c == '\'');
    let normalized = field.replace('\\', "/");
    let base = normalized.rsplit('/').next().unwrap_or(&normalized);
    let mut lower = base.to_ascii_lowercase();
    if let Some(stripped) = lower.strip_suffix(".exe") {
        lower = stripped.to_string();
    }
    strip_version(&lower)
}

/// Removes a trailing run of digits and dots (`python3.11` -> `python`,
/// `lua5.4` -> `lua`, `tclsh8.6` -> `tclsh`). A name made only of those
/// characters is returned unchanged, mirroring v1.
fn strip_version(name: &str) -> String {
    let bytes = name.as_bytes();
    let mut end = bytes.len();
    while end > 0 {
        let byte = bytes[end - 1];
        if byte == b'.' || byte.is_ascii_digit() {
            end -= 1;
        } else {
            break;
        }
    }
    if end == 0 {
        name.to_string()
    } else {
        name[..end].to_string()
    }
}

/// Finds the interpreter in `env(1)` arguments, skipping options (including
/// `-S`) and `VAR=value` assignments.
fn env_interpreter(args: &[&str]) -> String {
    let mut index = 0;
    while index < args.len() {
        let arg = args[index].trim_matches(|c| c == '"' || c == '\'');
        if arg.is_empty() {
            index += 1;
            continue;
        }
        if arg.starts_with('-') {
            if matches!(arg, "-u" | "-C" | "--unset" | "--chdir") {
                index += 1; // This option consumes the following argument.
            }
            index += 1;
            continue;
        }
        if arg.contains('=') {
            index += 1;
            continue;
        }
        return interpreter_name(arg);
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn check(cases: &[(&str, &str, &[u8])]) {
        for (path, want, head) in cases {
            let got = detect(path, head);
            assert_eq!(got, *want, "Detect({path:?}, {head:?})");
        }
    }

    #[test]
    fn extension_table_matches_v1_size() {
        assert_eq!(EXTENSIONS.len(), 238);
        assert_eq!(COMPOUND_SUFFIXES.len(), 6);
        assert_eq!(SHEBANG_LANGUAGES.len(), 48);
        assert_eq!(OBJECTIVE_C_MARKERS.len(), 15);
        let languages: BTreeSet<&str> = EXTENSIONS.iter().map(|(_, language)| *language).collect();
        assert_eq!(languages.len(), 114);
    }

    #[test]
    fn extension_table_is_sorted_and_well_formed() {
        let mut previous: Option<&str> = None;
        for (ext, language) in EXTENSIONS {
            assert!(ext.starts_with('.'), "{ext:?} must start with a dot");
            assert_eq!(*ext, ext.to_ascii_lowercase(), "{ext:?} must be lower-case");
            assert!(!language.is_empty(), "{ext:?} has an empty language");
            if let Some(previous) = previous {
                assert!(previous < *ext, "extension table is not sorted at {ext:?}");
            }
            previous = Some(ext);
        }
    }

    #[test]
    fn every_extension_entry_is_detected() {
        for (ext, language) in EXTENSIONS {
            let path = format!("file{ext}");
            assert_eq!(detect(&path, b""), *language, "extension {ext}");
        }
    }

    #[test]
    fn every_compound_suffix_is_detected() {
        for (suffix, language) in COMPOUND_SUFFIXES {
            let path = format!("file{suffix}");
            assert_eq!(detect(&path, b""), *language, "compound suffix {suffix}");
            let upper = format!("FILE{}", suffix.to_ascii_uppercase());
            assert_eq!(detect(&upper, b""), *language, "upper-case {upper}");
        }
    }

    #[test]
    fn every_shebang_entry_is_detected() {
        for (interpreter, language) in SHEBANG_LANGUAGES {
            let head = format!("#!/usr/bin/{interpreter}\n");
            assert_eq!(
                detect("script", head.as_bytes()),
                *language,
                "shebang interpreter {interpreter}"
            );
        }
    }

    #[test]
    fn detect_extensions_and_compounds() {
        check(&[
            ("main.go", "Go", b""),
            ("src/main.go", "Go", b""),
            ("src\\main.go", "Go", b""),
            ("MAIN.GO", "Go", b""),
            ("main.c", "C", b""),
            ("main.h", "C/C++ Header", b""),
            ("main.hpp", "C/C++ Header", b""),
            ("main.hh", "C/C++ Header", b""),
            ("main.hxx", "C/C++ Header", b""),
            ("main.h++", "C/C++ Header", b""),
            ("main.cpp", "C++", b""),
            ("main.cc", "C++", b""),
            ("main.cxx", "C++", b""),
            ("main.c++", "C++", b""),
            ("main.inl", "C++", b""),
            ("main.ipp", "C++", b""),
            ("main.tpp", "C++", b""),
            ("main.cs", "C#", b""),
            ("main.java", "Java", b""),
            ("main.kt", "Kotlin", b""),
            ("build.gradle.kts", "Kotlin", b""),
            ("main.scala", "Scala", b""),
            ("main.sbt", "Scala", b""),
            ("main.groovy", "Groovy", b""),
            ("build.gradle", "Groovy", b""),
            ("main.swift", "Swift", b""),
            ("main.dart", "Dart", b""),
            ("main.rs", "Rust", b""),
            ("main.py", "Python", b""),
            ("stub.pyi", "Python", b""),
            ("tool.pyw", "Python", b""),
            ("speed.pyx", "Cython", b""),
            ("main.js", "JavaScript", b""),
            ("main.mjs", "JavaScript", b""),
            ("main.cjs", "JavaScript", b""),
            ("main.jsx", "JavaScript", b""),
            ("bundle.min.js", "JavaScript", b""),
            ("MAIN.JS", "JavaScript", b""),
            ("main.ts", "TypeScript", b""),
            ("main.mts", "TypeScript", b""),
            ("main.cts", "TypeScript", b""),
            ("main.tsx", "TypeScript", b""),
            ("types.d.ts", "TypeScript", b""),
            ("types.D.TS", "TypeScript", b""),
            ("main.rb", "Ruby", b""),
            ("main.gemspec", "Ruby", b""),
            ("main.php", "PHP", b""),
            ("view.blade.php", "Blade", b""),
            ("main.pl", "Perl", b""),
            ("main.pm", "Perl", b""),
            ("main.lua", "Lua", b""),
            ("main.sh", "Bourne Shell", b""),
            ("main.bash", "Bourne Again Shell", b""),
            ("main.zsh", "zsh", b""),
            ("main.ksh", "Korn Shell", b""),
            ("main.csh", "C Shell", b""),
            ("main.fish", "Fish Shell", b""),
            ("script.ps1", "PowerShell", b""),
            ("module.psm1", "PowerShell", b""),
            ("tool.psd1", "PowerShell", b""),
            ("run.bat", "DOS Batch", b""),
            ("run.cmd", "DOS Batch", b""),
            ("index.html", "HTML", b""),
            ("index.htm", "HTML", b""),
            ("index.xhtml", "HTML", b""),
            ("Index.HTML", "HTML", b""),
            ("style.css", "CSS", b""),
            ("style.scss", "SCSS", b""),
            ("style.sass", "Sass", b""),
            ("style.less", "LESS", b""),
            ("App.vue", "Vue", b""),
            ("App.svelte", "Svelte", b""),
            ("README.md", "Markdown", b""),
            ("doc.mdx", "Markdown", b""),
            ("data.json", "JSON", b""),
            ("config.yaml", "YAML", b""),
            ("config.yml", "YAML", b""),
            ("config.toml", "TOML", b""),
            ("pom.xml", "XML", b""),
            ("logo.svg", "SVG", b""),
            ("page.ipynb", "Jupyter Notebook", b""),
            ("schema.sql", "SQL", b""),
            ("schema.proto", "Protobuf", b""),
            ("schema.graphql", "GraphQL", b""),
            ("main.tf", "Terraform", b""),
            ("main.tfvars", "Terraform", b""),
            ("main.hcl", "HCL", b""),
            ("flake.nix", "Nix", b""),
            ("main.zig", "Zig", b""),
            ("main.hs", "Haskell", b""),
            ("main.lhs", "Haskell", b""),
            ("main.ml", "OCaml", b""),
            ("main.mli", "OCaml", b""),
            ("main.clj", "Clojure", b""),
            ("main.cljs", "Clojure", b""),
            ("main.ex", "Elixir", b""),
            ("main.exs", "Elixir", b""),
            ("main.erl", "Erlang", b""),
            ("main.fs", "F#", b""),
            ("main.fsx", "F#", b""),
            ("analysis.R", "R", b""),
            ("analysis.r", "R", b""),
            ("main.sol", "Solidity", b""),
            ("main.vim", "Vim Script", b""),
            ("main.asm", "Assembly", b""),
            ("main.s", "Assembly", b""),
            ("main.cbl", "COBOL", b""),
            ("main.f90", "Fortran 90", b""),
            ("main.elm", "Elm", b""),
            ("main.pas", "Pascal", b""),
            ("main.ada", "Ada", b""),
            ("main.mm", "Objective-C++", b""),
            ("main.d", "D", b""),
            ("main.lisp", "Lisp", b""),
            ("main.rkt", "Racket", b""),
            ("main.scm", "Scheme", b""),
            ("main.ini", "INI", b""),
            ("main.cfg", "INI", b""),
            ("main.conf", "INI", b""),
            ("main.properties", "Properties", b""),
            ("data.csv", "CSV", b""),
            ("data.tsv", "TSV", b""),
            ("main.mk", "Makefile", b""),
            ("main.mak", "Makefile", b""),
            ("main.am", "Makefile", b""),
            ("main.cmake", "CMake", b""),
            ("deps.cmake.in", "CMake", b""),
            ("build.rs.in", "Rust", b""),
            ("main.bzl", "Starlark", b""),
            ("main.dockerfile", "Dockerfile", b""),
            ("main.m4", "m4", b""),
            ("configure.ac", "m4", b""),
            (".editorconfig", "INI", b""),
            (".gitconfig", "INI", b""),
        ]);
    }

    #[test]
    fn detect_m_heuristics() {
        check(&[
            (
                "main.m",
                "Objective-C",
                b"#import <Foundation/Foundation.h>\nint main(void) { return 0; }\n",
            ),
            (
                "Foo.m",
                "Objective-C",
                b"// foo\n@interface Foo : NSObject\n@end\n",
            ),
            (
                "MAIN.M",
                "Objective-C",
                b"#import <Foundation/Foundation.h>\n",
            ),
            ("solve.m", "MATLAB", b"% solve a linear system\nx = A(1);\n"),
            (
                "square.m",
                "MATLAB",
                b"function y = square(x)\ny = x.^2;\nend\n",
            ),
            ("Point.m", "MATLAB", b"classdef Point\nend\n"),
            ("script.m", "MATLAB", b"  % indented comment\n"),
            ("f.m", "MATLAB", b"% comment\nfunction y = f(x)\n"),
            ("SOLVE.M", "MATLAB", b"% solve\n"),
            (
                "mixed.m",
                "Objective-C",
                b"% comment mentioning function\n#import <Foundation/Foundation.h>\n",
            ),
            ("plain.m", "Objective-C", b"int main() { return 0; }\n"),
            ("empty.m", "Objective-C", b""),
            ("functionality.m", "Objective-C", b"functionality = 1;\n"),
            ("bom.m", "MATLAB", b"\xef\xbb\xbf% comment\n"),
        ]);
    }

    #[test]
    fn detect_shebangs() {
        check(&[
            ("script", "Python", b"#!/usr/bin/env python3\nprint(1)\n"),
            ("script", "Python", b"#!/usr/bin/python3.11 -u\n"),
            ("script", "Python", b"#!/usr/bin/env -S python3 -u\n"),
            ("script", "Python", b"#!/usr/bin/env FOO=bar python3\n"),
            ("script", "Python", b"#!/usr/bin/env -u FOO python3\n"),
            ("script", "Python", b"#!/usr/bin/env pypy3\n"),
            ("script", "Python", b"#! /usr/bin/env python3\n"),
            ("script", "JavaScript", b"#!/usr/bin/env node\n"),
            ("script", "JavaScript", b"#!/usr/bin/nodejs\n"),
            ("script", "JavaScript", b"#!/usr/bin/env deno run\n"),
            ("script", "JavaScript", b"#!/usr/bin/env bun\n"),
            ("script", "Bourne Again Shell", b"#!/bin/bash\n"),
            (
                "script",
                "Bourne Again Shell",
                b"#!/usr/bin/env -S bash -e\n",
            ),
            ("script", "Bourne Shell", b"#!/bin/sh -e\n"),
            ("script", "Bourne Shell", b"#!/bin/dash\n"),
            ("script", "Bourne Shell", b"#!/bin/ash\n"),
            ("script", "zsh", b"#!/usr/bin/env zsh\n"),
            ("script", "Korn Shell", b"#!/bin/ksh\n"),
            ("script", "C Shell", b"#!/bin/csh -f\n"),
            ("script", "C Shell", b"#!/bin/tcsh\n"),
            ("script", "Fish Shell", b"#!/usr/bin/env fish\n"),
            ("script", "Ruby", b"#!/usr/bin/env ruby\n"),
            ("script", "Ruby", b"#!/usr/bin/ruby2.7\n"),
            ("script", "Ruby", b"#!/usr/bin/env jruby\n"),
            ("script", "Perl", b"#!/usr/bin/perl -w\n"),
            ("script", "PHP", b"#!/usr/bin/env php\n"),
            ("script", "Lua", b"#!/usr/bin/lua5.4\n"),
            ("script", "Luau", b"#!/usr/bin/env luau\n"),
            ("script", "awk", b"#!/usr/bin/awk -f\n"),
            ("script", "awk", b"#!/usr/bin/env gawk -f\n"),
            ("script", "Tcl", b"#!/usr/bin/tclsh8.6\n"),
            ("script", "Tcl", b"#!/usr/bin/wish\n"),
            ("script", "R", b"#!/usr/bin/env Rscript\n"),
            ("script", "R", b"#!/usr/bin/R\n"),
            ("script", "PowerShell", b"#!/usr/bin/env pwsh\n"),
            ("script", "PowerShell", b"#!/usr/bin/powershell\n"),
            ("script", "Groovy", b"#!/usr/bin/env groovy\n"),
            ("script", "Swift", b"#!/usr/bin/swift\n"),
            ("script", "Julia", b"#!/usr/bin/env julia\n"),
            ("script", "Elixir", b"#!/usr/bin/env elixir\n"),
            ("script", "Haskell", b"#!/usr/bin/env runghc\n"),
            ("script", "OCaml", b"#!/usr/bin/env ocaml\n"),
            ("script", "Scala", b"#!/usr/bin/env scala\n"),
            ("script", "Clojure", b"#!/usr/bin/env clojure\n"),
            ("script", "Scheme", b"#!/usr/bin/env guile\n"),
            ("script", "Makefile", b"#!/usr/bin/make -f\n"),
            ("script", "CMake", b"#!/usr/bin/env cmake -P\n"),
            ("script", "Ruby", b"#!/usr/bin/env -i ruby\n"),
            ("script", "Python", b"#!/usr/bin/env python3\r\n"),
            ("script", "Python", b"\xef\xbb\xbf#!/usr/bin/env python3\n"),
            ("script", "Python", b"#!C:\\Python311\\python.exe\n"),
            ("C:\\scripts\\run", "Bourne Again Shell", b"#!/bin/bash\n"),
            ("C:\\src\\main.go", "Go", b"#!/bin/bash\n"),
            ("run.py", "Python", b"#!/bin/bash\n"),
            ("script.txt", "Python", b"#!/usr/bin/env python3\n"),
            (
                "script.unknown",
                "Bourne Again Shell",
                b"#!/bin/bash\necho hi\n",
            ),
            ("Makefile", "Makefile", b"#!/bin/bash\n"),
            ("script", "Other", b"#!/usr/bin/env\n"),
            ("script", "Other", b"#!/usr/bin/frobnicate\n"),
            ("script", "Other", b"# not a shebang\n"),
        ]);
    }

    #[test]
    fn detect_other() {
        check(&[
            ("README", "Other", b""),
            ("notes.txt", "Other", b""),
            ("data.unknownext", "Other", b""),
            ("archive.tar.gz", "Other", b""),
            ("LICENSE", "Other", b"MIT\n"),
            ("go.mod", "Other", b"module tkoc\n"),
            ("go.sum", "Other", b""),
            (".env", "Other", b"A=B\n"),
            (".gitignore", "Other", b"*.wasm\n"),
            ("config.json.bak", "Other", b""),
            ("", "Other", b""),
            ("dir/", "Other", b""),
            ("foo.", "Other", b""),
            ("script.xyz", "Other", b"plain text"),
        ]);
    }

    #[test]
    fn detect_special_names() {
        check(&[
            ("Makefile", "Makefile", b""),
            ("makefile", "Makefile", b""),
            ("GNUmakefile", "Makefile", b""),
            ("GNUmakefile.in", "Makefile", b""),
            ("Makefile.am", "Makefile", b""),
            ("Makefile.in", "Makefile", b""),
            ("MAKEFILE.AM", "Makefile", b""),
            ("Makefile.PL", "Perl", b""),
            ("makefile.pl", "Perl", b""),
            ("Dockerfile", "Dockerfile", b""),
            ("dockerfile", "Dockerfile", b""),
            ("Dockerfile.dev", "Dockerfile", b""),
            ("Containerfile", "Dockerfile", b""),
            ("Containerfile.prod", "Dockerfile", b""),
            ("CMakeLists.txt", "CMake", b""),
            ("cmakelists.txt", "CMake", b""),
            ("Jenkinsfile", "Groovy", b""),
            ("Jenkinsfile.dev", "Groovy", b""),
            ("Gemfile", "Ruby", b""),
            ("Rakefile", "Ruby", b""),
            ("Vagrantfile", "Ruby", b""),
            ("BUILD", "Bazel", b""),
            ("BUILD.bazel", "Bazel", b""),
            ("WORKSPACE", "Bazel", b""),
            ("WORKSPACE.bazel", "Bazel", b""),
            ("MODULE.bazel", "Bazel", b""),
            ("BUCK", "Bazel", b""),
            ("TARGETS", "Bazel", b""),
            ("build", "Other", b""),
            ("Build", "Other", b""),
            ("meson.build", "Meson", b""),
            ("meson_options.txt", "Meson", b""),
            ("SConstruct", "Python", b""),
            ("SConscript", "Python", b""),
            ("Snakefile", "Python", b""),
            ("src/Makefile", "Makefile", b""),
            ("src\\Dockerfile", "Dockerfile", b""),
        ]);
    }

    #[test]
    fn detect_dotfiles() {
        check(&[
            (".bashrc", "Bourne Again Shell", b""),
            (".bash_profile", "Bourne Again Shell", b""),
            (".zshrc", "zsh", b""),
            (".profile", "Bourne Shell", b""),
            (".kshrc", "Bourne Shell", b""),
            (".cshrc", "C Shell", b""),
            (".vimrc", "Vim Script", b""),
            ("_vimrc", "Vim Script", b""),
            ("vimrc", "Vim Script", b""),
            ("src/.bashrc", "Bourne Again Shell", b""),
        ]);
    }

    #[test]
    fn detect_handles_non_ascii_and_odd_inputs() {
        assert_eq!(detect("文件.go", b""), "Go");
        assert_eq!(detect("Straße.RS", b""), "Rust");
        assert_eq!(detect("SCRIPT", b"#!/usr/bin/env python3\xff\n"), "Other");
        assert_eq!(detect("script", b"#!/usr/bin/env -u\n"), "Other");
        assert_eq!(
            detect("script", b"#!/usr/bin/env -u FOO -C /tmp python3.12\n"),
            "Python"
        );
    }
}
