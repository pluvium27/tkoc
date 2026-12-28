//! BPE counting. This mirrors `BPE::merge_word` and `Word::merge_all` from
//! HuggingFace tokenizers 0.23.3, including byte fallback and unk handling.

use std::cmp::Ordering;
use std::collections::BinaryHeap;
use std::sync::Mutex;

use crate::tokenizer::util::FastMap;

/// Maximum key length (bytes) stored in the per-piece count cache.
const CACHE_MAX_KEY_LEN: usize = 64;
/// Bound on cached distinct pieces, so adversarial input cannot grow the cache
/// without limit.
const CACHE_MAX_ENTRIES: usize = 131_072;

pub(crate) struct BpeModel {
    pub char_ids: FastMap<char, u32>,
    pub fb_ids: [u32; 256],
    pub fb_valid: [bool; 256],
    /// Pair `(id_a << 32) | id_b` -> `(rank << 32) | new_id`.
    pub merges: FastMap<u64, u64>,
    pub has_unk: bool,
    pub unk_id: u32,
    pub fuse_unk: bool,
    pub byte_fallback: bool,
    pub ignore_merges: bool,
    /// The full token -> id vocabulary. Kept only when `ignore_merges` is true,
    /// where a whole pre-token piece is looked up before merging.
    pub vocab: Option<FastMap<String, u32>>,
    cache: Mutex<FastMap<String, usize>>,
}

#[inline]
fn pair_key(a: u32, b: u32) -> u64 {
    ((a as u64) << 32) | b as u64
}

#[derive(Clone, Copy)]
struct Symbol {
    c: u32,
    prev: i32,
    next: i32,
    alive: bool,
}

#[derive(Clone, Copy, Eq, PartialEq)]
struct MergeCandidate {
    rank: u32,
    pos: u32,
    new_id: u32,
}

impl Ord for MergeCandidate {
    fn cmp(&self, other: &Self) -> Ordering {
        // Reverse ordering so `BinaryHeap` behaves as a min-heap ordered by
        // (rank, pos), like `Word::merge_all`'s heap.
        other
            .rank
            .cmp(&self.rank)
            .then_with(|| other.pos.cmp(&self.pos))
            .then_with(|| other.new_id.cmp(&self.new_id))
    }
}

impl PartialOrd for MergeCandidate {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl BpeModel {
    pub(crate) fn new(
        char_ids: FastMap<char, u32>,
        fb_ids: [u32; 256],
        fb_valid: [bool; 256],
        merges: FastMap<u64, u64>,
        has_unk: bool,
        unk_id: u32,
        fuse_unk: bool,
        byte_fallback: bool,
        ignore_merges: bool,
        vocab: Option<FastMap<String, u32>>,
    ) -> Self {
        Self {
            char_ids,
            fb_ids,
            fb_valid,
            merges,
            has_unk,
            unk_id,
            fuse_unk,
            byte_fallback,
            ignore_merges,
            vocab,
            cache: Mutex::new(FastMap::default()),
        }
    }

    fn lock_cache(&self) -> std::sync::MutexGuard<'_, FastMap<String, usize>> {
        self.cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Count one final pre-token piece (after ByteLevel mapping, if any).
    pub(crate) fn count_piece(&self, piece: &str) -> usize {
        if piece.is_empty() {
            return 0;
        }
        if piece.len() > CACHE_MAX_KEY_LEN {
            return self.bpe_count(piece);
        }

        if let Some(&cached) = self.lock_cache().get(piece) {
            return cached;
        }
        let count = self.bpe_count(piece);
        {
            let mut cache = self.lock_cache();
            if cache.len() < CACHE_MAX_ENTRIES {
                cache.insert(piece.to_owned(), count);
            }
        }
        count
    }

    /// Count a piece for a tokenizer whose final pre-tokenizer stage is
    /// ByteLevel. The cache is keyed by the pre-ByteLevel piece, so a cache hit
    /// does not have to materialize the byte-level encoded string.
    pub(crate) fn count_piece_before_byte_level(&self, piece: &str) -> usize {
        if piece.is_empty() {
            return 0;
        }
        if piece.len() > CACHE_MAX_KEY_LEN {
            let encoded = crate::tokenizer::bytes::byte_level_encode(piece);
            return self.bpe_count(&encoded);
        }

        if let Some(&cached) = self.lock_cache().get(piece) {
            return cached;
        }
        let encoded = crate::tokenizer::bytes::byte_level_encode(piece);
        let count = self.bpe_count(&encoded);
        {
            let mut cache = self.lock_cache();
            if cache.len() < CACHE_MAX_ENTRIES {
                cache.insert(piece.to_owned(), count);
            }
        }
        count
    }

    fn bpe_count(&self, seq: &str) -> usize {
        if seq.is_empty() {
            return 0;
        }
        if self.ignore_merges {
            if let Some(vocab) = &self.vocab {
                if vocab.contains_key(seq) {
                    return 1;
                }
            }
        }

        // Turn the piece into symbols, mapping each char to its vocab ID,
        // byte-fallback IDs, or a (possibly fused) unk.
        let mut ids: Vec<u32> = Vec::with_capacity(seq.len());
        let mut pending_unk = false;
        let mut utf8_buf = [0u8; 4];
        for r in seq.chars() {
            if let Some(&id) = self.char_ids.get(&r) {
                if pending_unk {
                    ids.push(self.unk_id);
                    pending_unk = false;
                }
                ids.push(id);
                continue;
            }
            if self.byte_fallback {
                let bytes = r.encode_utf8(&mut utf8_buf).as_bytes();
                if bytes.iter().all(|&b| self.fb_valid[b as usize]) {
                    // HuggingFace does not flush a pending unk here.
                    for &b in bytes {
                        ids.push(self.fb_ids[b as usize]);
                    }
                    continue;
                }
            }
            if self.has_unk {
                if !self.fuse_unk && pending_unk {
                    ids.push(self.unk_id);
                }
                pending_unk = true;
            }
            // Otherwise the unknown character is dropped, like the reference
            // implementation (no token is emitted for it).
        }
        if pending_unk {
            ids.push(self.unk_id);
        }

        let n = ids.len();
        if n <= 1 {
            return n;
        }

        let mut symbols: Vec<Symbol> = Vec::with_capacity(n);
        for (i, &id) in ids.iter().enumerate() {
            symbols.push(Symbol {
                c: id,
                prev: i as i32 - 1,
                next: if i + 1 < n { i as i32 + 1 } else { -1 },
                alive: true,
            });
        }

        let mut heap: BinaryHeap<MergeCandidate> = BinaryHeap::with_capacity(n);
        for i in 0..n - 1 {
            if let Some(&mv) = self.merges.get(&pair_key(symbols[i].c, symbols[i + 1].c)) {
                heap.push(MergeCandidate {
                    rank: (mv >> 32) as u32,
                    pos: i as u32,
                    new_id: mv as u32,
                });
            }
        }

        let mut alive = n;
        while let Some(top) = heap.pop() {
            let pos = top.pos as usize;
            if pos >= n || !symbols[pos].alive {
                continue;
            }
            let next_pos = symbols[pos].next;
            if next_pos < 0 {
                continue;
            }
            let next_pos = next_pos as usize;
            let Some(&mv) = self
                .merges
                .get(&pair_key(symbols[pos].c, symbols[next_pos].c))
            else {
                continue;
            };
            if mv as u32 != top.new_id {
                continue;
            }

            symbols[pos].c = top.new_id;
            symbols[next_pos].alive = false;
            let after = symbols[next_pos].next;
            symbols[pos].next = after;
            if after >= 0 {
                symbols[after as usize].prev = pos as i32;
            }
            alive -= 1;

            if symbols[pos].prev >= 0 {
                let prev = symbols[pos].prev as usize;
                if let Some(&mv2) = self.merges.get(&pair_key(symbols[prev].c, symbols[pos].c)) {
                    heap.push(MergeCandidate {
                        rank: (mv2 >> 32) as u32,
                        pos: prev as u32,
                        new_id: mv2 as u32,
                    });
                }
            }
            if symbols[pos].next >= 0 {
                let next = symbols[pos].next as usize;
                if let Some(&mv2) = self.merges.get(&pair_key(symbols[pos].c, symbols[next].c)) {
                    heap.push(MergeCandidate {
                        rank: (mv2 >> 32) as u32,
                        pos: pos as u32,
                        new_id: mv2 as u32,
                    });
                }
            }
        }

        alive
    }
}
