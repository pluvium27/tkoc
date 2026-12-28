//! Added-token extraction with the same two-pass, leftmost-longest semantics
//! as HuggingFace `tokenizers` 0.23.3 (`AddedVocabulary::find_matches`).

use std::sync::LazyLock;

use regex::Regex;

use crate::tokenizer::util::FastMap;

/// Runtime properties of one added token. IDs and the `special` flag do not
/// affect counting, so they are intentionally not stored.
#[derive(Debug, Clone)]
pub(crate) struct AddedToken {
    pub content: String,
    pub lstrip: bool,
    pub rstrip: bool,
    pub single_word: bool,
    pub normalized: bool,
}

pub(crate) struct AddedVocabulary {
    pub tokens: Vec<AddedToken>,
    /// Tokens with `normalized = false`, matched against the raw input.
    pub raw_trie: Option<AddedTrie>,
    /// Tokens with `normalized = true`, whose patterns were normalized with the
    /// tokenizer normalizer at load time and are matched after normalization.
    pub norm_trie: Option<AddedTrie>,
}

struct TrieNode {
    token: i32,
    // Sorted `(byte, child node index)` pairs.
    edges: Vec<(u8, u32)>,
}

pub(crate) struct AddedTrie {
    nodes: Vec<TrieNode>,
    /// Bitmap of bytes that can start a token, to skip most scan positions.
    first: [u64; 4],
}

impl AddedTrie {
    pub(crate) fn new() -> Self {
        Self {
            nodes: vec![TrieNode {
                token: -1,
                edges: Vec::new(),
            }],
            first: [0; 4],
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.nodes.len() <= 1
    }

    pub(crate) fn add(&mut self, content: &str, index: i32) {
        let bytes = content.as_bytes();
        let Some(&first_byte) = bytes.first() else {
            return;
        };
        self.first[(first_byte >> 6) as usize] |= 1u64 << (first_byte & 63);

        let mut node = 0usize;
        for &b in bytes {
            let edges = &mut self.nodes[node].edges;
            match edges.binary_search_by_key(&b, |&(key, _)| key) {
                Ok(pos) => node = edges[pos].1 as usize,
                Err(pos) => {
                    let child = self.nodes.len() as u32;
                    self.nodes.push(TrieNode {
                        token: -1,
                        edges: Vec::new(),
                    });
                    self.nodes[node].edges.insert(pos, (b, child));
                    node = child as usize;
                }
            }
        }
        self.nodes[node].token = index;
    }

    /// Longest token starting at byte offset `pos`, if any.
    fn longest_at(&self, bytes: &[u8], pos: usize) -> (i32, usize) {
        if pos >= bytes.len() {
            return (-1, pos);
        }
        let b = bytes[pos];
        if self.first[(b >> 6) as usize] & (1u64 << (b & 63)) == 0 {
            return (-1, pos);
        }

        let mut node = 0usize;
        let mut best = -1i32;
        let mut best_end = pos;
        for (offset, &b) in bytes[pos..].iter().enumerate() {
            let edges = &self.nodes[node].edges;
            let Ok(found) = edges.binary_search_by_key(&b, |&(key, _)| key) else {
                break;
            };
            node = edges[found].1 as usize;
            let token = self.nodes[node].token;
            if token >= 0 {
                best = token;
                best_end = pos + offset + 1;
            }
        }
        (best, best_end)
    }
}

/// A byte range of the input. `token = Some(i)` means the range is the i-th
/// added token; `None` means a gap that still has to go through normalization,
/// pre-tokenization and BPE.
#[derive(Debug, Clone, Copy)]
pub(crate) struct AddedPiece {
    pub start: usize,
    pub end: usize,
    pub token: Option<usize>,
}

static STARTS_WITH_WORD: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\w").expect("valid regex"));
static ENDS_WITH_WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\w$").expect("valid regex"));
static RIGHTMOST_SPACE_AT_START: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*").expect("valid regex"));
static LEFTMOST_SPACE_AT_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*$").expect("valid regex"));

fn starts_with_word(s: &str) -> bool {
    STARTS_WITH_WORD.is_match(s)
}

fn ends_with_word(s: &str) -> bool {
    ENDS_WITH_WORD.is_match(s)
}

fn space_leftmost_at_end(s: &str) -> usize {
    match LEFTMOST_SPACE_AT_END.find(s) {
        Some(m) => m.start(),
        None => s.len(),
    }
}

fn space_rightmost_at_start(s: &str) -> usize {
    match RIGHTMOST_SPACE_AT_START.find(s) {
        Some(m) => m.end(),
        None => 0,
    }
}

/// Byte-for-byte port of `AddedVocabulary::find_matches`. The input string and
/// the ranges refer to the string that the trie was built for (raw input for
/// the raw trie, normalized text for the normalized trie).
pub(crate) fn split_added(
    s: &str,
    trie: Option<&AddedTrie>,
    tokens: &[AddedToken],
) -> Vec<AddedPiece> {
    if s.is_empty() {
        return Vec::new();
    }
    let Some(trie) = trie else {
        return vec![AddedPiece {
            start: 0,
            end: s.len(),
            token: None,
        }];
    };

    let bytes = s.as_bytes();
    let mut pieces = Vec::new();
    let mut start_offset = 0usize;
    let mut pos = 0usize;
    while pos < bytes.len() {
        let (index, end) = trie.longest_at(bytes, pos);
        if index < 0 {
            pos += 1;
            continue;
        }
        if end <= pos {
            // Defensive: empty added tokens are filtered at load time.
            pos += 1;
            continue;
        }

        let token = &tokens[index as usize];
        let mut start = pos;
        let mut stop = end;

        if token.single_word {
            let start_space = start == 0 || !ends_with_word(&s[..start]);
            let stop_space = stop == s.len() || !starts_with_word(&s[stop..]);
            if !start_space || !stop_space {
                // The Aho-Corasick iterator continues after the rejected match.
                pos = end;
                continue;
            }
        }
        if token.lstrip {
            let new_start = space_leftmost_at_end(&s[..start]);
            start = new_start.max(start_offset);
        }
        if token.rstrip {
            stop += space_rightmost_at_start(&s[stop..]);
        }

        if start_offset < start {
            pieces.push(AddedPiece {
                start: start_offset,
                end: start,
                token: None,
            });
        }
        pieces.push(AddedPiece {
            start,
            end: stop,
            token: Some(index as usize),
        });
        start_offset = stop;
        pos = end;
    }

    if start_offset != bytes.len() {
        pieces.push(AddedPiece {
            start: start_offset,
            end: bytes.len(),
            token: None,
        });
    }
    pieces
}

/// Deduplicate added tokens by content (last registration wins) and build the
/// raw and normalized tries. Returns the vocabulary and the deduplicated
/// non-empty count reported in `Info::added_tokens`.
pub(crate) fn build_added(
    raw: Vec<super::load::RawAddedToken>,
    normalizer: &super::normalize::Normalizer,
) -> (AddedVocabulary, usize) {
    let mut tokens: Vec<AddedToken> = Vec::with_capacity(raw.len());
    let mut index: FastMap<String, usize> = FastMap::default();
    for item in raw {
        if item.content.is_empty() {
            // HuggingFace's `add_tokens` ignores empty added tokens.
            continue;
        }
        let token = AddedToken {
            content: item.content,
            lstrip: item.lstrip.unwrap_or(false),
            rstrip: item.rstrip.unwrap_or(false),
            single_word: item.single_word.unwrap_or(false),
            normalized: item.normalized.unwrap_or(true),
        };
        if let Some(&existing) = index.get(&token.content) {
            // Duplicate content: one entry, properties of the last registration.
            tokens[existing] = token;
        } else {
            index.insert(token.content.clone(), tokens.len());
            tokens.push(token);
        }
    }

    let mut raw_trie: Option<AddedTrie> = None;
    let mut norm_trie: Option<AddedTrie> = None;
    for (i, token) in tokens.iter().enumerate() {
        if token.normalized {
            let pattern = normalizer.normalize_owned(&token.content);
            norm_trie
                .get_or_insert_with(AddedTrie::new)
                .add(&pattern, i as i32);
        } else {
            raw_trie
                .get_or_insert_with(AddedTrie::new)
                .add(&token.content, i as i32);
        }
    }
    if raw_trie.as_ref().is_some_and(AddedTrie::is_empty) {
        raw_trie = None;
    }
    if norm_trie.as_ref().is_some_and(AddedTrie::is_empty) {
        norm_trie = None;
    }
    let count = tokens.len();
    (
        AddedVocabulary {
            tokens,
            raw_trie,
            norm_trie,
        },
        count,
    )
}
