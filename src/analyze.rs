//! Shared file classification used by both the browser ABI and the CLI.
//!
//! The rules mirror tkoc v1's engine: a NUL byte in the first 8192 bytes marks
//! a file as binary (language empty, zero tokens); otherwise the language is
//! detected from the path plus the first 1024 bytes and the tokenizer counts
//! the complete original bytes.

use crate::lang;
use serde::Serialize;

/// Number of leading bytes inspected for a NUL byte.
pub const BINARY_SNIFF_LEN: usize = 8192;
/// Number of leading bytes handed to language detection (and allowed as an ABI
/// `head`).
pub const LANGUAGE_HEAD_LEN: usize = 1024;

/// Classification of one file, before token counting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Classification {
    /// Path exactly as supplied by the caller.
    pub path: String,
    /// Display language, or empty for binary files.
    pub language: String,
    /// Size of the complete file in bytes.
    pub bytes: usize,
    /// True when a NUL byte appears in the first 8192 bytes.
    pub binary: bool,
}

/// Classifies `data` as text or binary and detects its language.
pub fn classify(path: &str, data: &[u8]) -> Classification {
    let bytes = data.len();
    let sniff = &data[..bytes.min(BINARY_SNIFF_LEN)];
    if sniff.contains(&0) {
        return Classification {
            path: path.to_owned(),
            language: String::new(),
            bytes,
            binary: true,
        };
    }
    let head = &data[..bytes.min(LANGUAGE_HEAD_LEN)];
    Classification {
        path: path.to_owned(),
        language: lang::detect(path, head).to_owned(),
        bytes,
        binary: false,
    }
}

/// Per-file result shape shared with the browser ABI JSON.
///
/// Field order (`path`, `language`, `bytes`, `tokens`, optional `binary`) is
/// part of the observable JSON shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FileResult {
    pub path: String,
    pub language: String,
    pub bytes: usize,
    pub tokens: usize,
    #[serde(skip_serializing_if = "is_false")]
    pub binary: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl FileResult {
    /// Builds a result from an existing classification and a token count.
    /// Binary results always have an empty language and zero tokens.
    pub fn from_classification(classification: &Classification, tokens: usize) -> Self {
        if classification.binary {
            FileResult {
                path: classification.path.clone(),
                language: String::new(),
                bytes: classification.bytes,
                tokens: 0,
                binary: true,
            }
        } else {
            FileResult {
                path: classification.path.clone(),
                language: classification.language.clone(),
                bytes: classification.bytes,
                tokens,
                binary: false,
            }
        }
    }
}

/// Classifies and counts one file. `count` is called with the complete raw
/// bytes for text files only, so binary files never reach the tokenizer.
pub fn analyze_file<F: FnOnce(&[u8]) -> usize>(path: &str, data: &[u8], count: F) -> FileResult {
    let classification = classify(path, data);
    if classification.binary {
        return FileResult::from_classification(&classification, 0);
    }
    let tokens = count(data);
    FileResult::from_classification(&classification, tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_detection_only_looks_at_first_8192_bytes() {
        let mut just_before = vec![b'a'; BINARY_SNIFF_LEN - 1];
        just_before.push(0);
        assert!(classify("x.bin", &just_before).binary);

        let mut just_after = vec![b'a'; BINARY_SNIFF_LEN];
        just_after.push(0);
        let classified = classify("x.go", &just_after);
        assert!(!classified.binary);
        assert_eq!(classified.language, "Go");
        assert_eq!(classified.bytes, BINARY_SNIFF_LEN + 1);
    }

    #[test]
    fn binary_result_has_empty_language_and_zero_tokens() {
        let result = analyze_file("main.go", b"abc\0def", |_| 99);
        assert!(result.binary);
        assert_eq!(result.language, "");
        assert_eq!(result.tokens, 0);
        assert_eq!(result.bytes, 7);
        assert_eq!(result.path, "main.go");
        let json = serde_json::to_string(&result).expect("serialize");
        assert_eq!(
            json,
            r#"{"path":"main.go","language":"","bytes":7,"tokens":0,"binary":true}"#
        );
    }

    #[test]
    fn text_result_uses_full_file_for_counting_and_head_for_language() {
        let mut data = b"#!/usr/bin/env python3\n".to_vec();
        data.extend(std::iter::repeat(b'x').take(LANGUAGE_HEAD_LEN * 2));
        let mut seen = 0usize;
        let result = analyze_file("script", &data, |bytes| {
            seen = bytes.len();
            bytes.len()
        });
        assert!(!result.binary);
        assert_eq!(result.language, "Python");
        assert_eq!(result.bytes, data.len());
        assert_eq!(result.tokens, data.len());
        assert_eq!(seen, data.len());
        let json = serde_json::to_string(&result).expect("serialize");
        assert_eq!(
            json,
            format!(
                r#"{{"path":"script","language":"Python","bytes":{},"tokens":{}}}"#,
                data.len(),
                data.len()
            )
        );
    }

    #[test]
    fn empty_file_is_text_other_with_zero_tokens() {
        let mut seen = 0usize;
        let result = analyze_file("empty.go", b"", |bytes| {
            seen = bytes.len();
            0
        });
        assert!(!result.binary);
        assert_eq!(result.language, "Go");
        assert_eq!(result.bytes, 0);
        assert_eq!(result.tokens, 0);
        assert_eq!(seen, 0);
    }

    #[test]
    fn language_head_is_limited_to_1024_bytes() {
        // The shebang begins after the 1024-byte head, so it is not seen.
        let mut data = vec![b' '; LANGUAGE_HEAD_LEN];
        data.extend_from_slice(b"#!/usr/bin/env python3\n");
        assert_eq!(classify("script", &data).language, "Other");

        // The marker for MATLAB is within the head.
        let matlab = b"% built by Matlab\n";
        assert_eq!(classify("solve.m", matlab).language, "MATLAB");
    }
}
