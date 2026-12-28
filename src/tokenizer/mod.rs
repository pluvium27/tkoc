//! HuggingFace `tokenizer.json` loader and token counter.
//!
//! Public API is frozen for the rest of the crate:
//!   `load(name, data) -> Result<Tokenizer, String>`
//!   `Tokenizer::count(&self, data: &[u8]) -> usize`
//!   `Tokenizer::info(&self) -> Info`
//!
//! The counter reproduces `tokenizers` 0.23.3
//! `encode(text, add_special_tokens=False).ids.len()` for valid UTF-8 input:
//! it runs the added-token extraction (raw pass, then normalized pass),
//! normalizer, pre-tokenizer stages and BPE, but none of the post-processing
//! (so no BOS/EOS/truncation/padding). Only the subset of tokenizer.json
//! needed by the built-in vocabularies is accepted; anything else returns an
//! explanatory load error instead of silently counting differently.

mod added;
mod bpe;
mod bytes;
mod load;
mod normalize;
mod pre_tokenizer;
mod util;

#[cfg(test)]
mod tests;

use std::borrow::Cow;

use added::AddedVocabulary;
use bpe::BpeModel;
use normalize::Normalizer;
use pre_tokenizer::PreStage;

/// Metadata returned to the UI and ABI.
#[derive(Debug, Clone, Default)]
pub struct Info {
    pub name: String,
    pub sha256: String,
    pub vocab_size: usize,
    pub merge_count: usize,
    pub added_tokens: usize,
}

/// A loaded tokenizer. State is immutable after load (caches may be internal).
pub struct Tokenizer {
    info: Info,
    normalizer: Normalizer,
    stages: Vec<PreStage>,
    added: AddedVocabulary,
    model: BpeModel,
}

/// Parse a HuggingFace `tokenizer.json`. `name` is display-only.
pub fn load(name: &str, data: &[u8]) -> Result<Tokenizer, String> {
    load::load(name, data)
}

impl Tokenizer {
    pub(crate) fn from_parts(
        info: Info,
        normalizer: Normalizer,
        stages: Vec<PreStage>,
        added: AddedVocabulary,
        model: BpeModel,
    ) -> Self {
        Self {
            info,
            normalizer,
            stages,
            added,
            model,
        }
    }

    /// Number of tokens for raw UTF-8 bytes (whole-file `all` mode).
    pub fn count(&self, data: &[u8]) -> usize {
        if data.is_empty() {
            return 0;
        }
        let text: Cow<'_, str> = String::from_utf8_lossy(data);
        self.count_text(&text)
    }

    fn count_text(&self, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }
        let mut total = 0usize;

        // Pass 1: non-normalized added tokens against the raw input. Pass 2:
        // normalize every remaining gap and extract normalized added tokens.
        for raw_piece in added::split_added(text, self.added.raw_trie.as_ref(), &self.added.tokens)
        {
            if raw_piece.token.is_some() {
                total += 1;
                continue;
            }
            let gap = &text[raw_piece.start..raw_piece.end];
            if gap.is_empty() {
                continue;
            }
            let normalized = self.normalizer.normalize(gap);
            let normalized_text: &str = normalized.as_ref();
            for piece in added::split_added(
                normalized_text,
                self.added.norm_trie.as_ref(),
                &self.added.tokens,
            ) {
                if piece.token.is_some() {
                    total += 1;
                    continue;
                }
                let piece_text = &normalized_text[piece.start..piece.end];
                if !piece_text.is_empty() {
                    total += self.count_pre_tokenized(piece_text);
                }
            }
        }
        total
    }

    fn count_pre_tokenized(&self, text: &str) -> usize {
        if text.is_empty() {
            return 0;
        }

        // Before ByteLevel pieces are slices of the input; after it they are
        // owned transformed strings. All built-in tokenizers place ByteLevel
        // last, so the owned path is only needed for more exotic sequences.
        let mut borrowed: Vec<&str> = vec![text];
        let mut owned: Vec<String> = Vec::new();
        let mut is_owned = false;

        // The final ByteLevel stage is handled below when counting pieces, so
        // that its output string can be skipped on per-piece cache hits.
        let byte_level_last = matches!(self.stages.last(), Some(PreStage::ByteLevel));
        let split_stages = if byte_level_last {
            &self.stages[..self.stages.len() - 1]
        } else {
            &self.stages[..]
        };

        for stage in split_stages {
            match stage {
                PreStage::Split(stage) if !is_owned => {
                    let mut next: Vec<&str> = Vec::with_capacity(borrowed.len() + 4);
                    for piece in borrowed.drain(..) {
                        stage.split_each(piece, &mut |sub| {
                            if !sub.is_empty() {
                                next.push(sub);
                            }
                        });
                    }
                    borrowed = next;
                }
                PreStage::Split(stage) => {
                    let mut next: Vec<String> = Vec::with_capacity(owned.len() + 4);
                    let old = std::mem::take(&mut owned);
                    for piece in old {
                        stage.split_each(&piece, &mut |sub| {
                            if !sub.is_empty() {
                                next.push(sub.to_owned());
                            }
                        });
                    }
                    owned = next;
                }
                PreStage::ByteLevel if !is_owned => {
                    owned = borrowed.drain(..).map(bytes::byte_level_encode).collect();
                    is_owned = true;
                }
                PreStage::ByteLevel => {
                    for piece in owned.iter_mut() {
                        *piece = bytes::byte_level_encode(piece);
                    }
                }
            }
        }

        let mut total = 0usize;
        if byte_level_last {
            if is_owned {
                for piece in &owned {
                    total += self.model.count_piece_before_byte_level(piece);
                }
            } else {
                for piece in &borrowed {
                    total += self.model.count_piece_before_byte_level(piece);
                }
            }
        } else if is_owned {
            for piece in &owned {
                total += self.model.count_piece(piece);
            }
        } else {
            for piece in &borrowed {
                total += self.model.count_piece(piece);
            }
        }
        total
    }

    pub fn info(&self) -> Info {
        self.info.clone()
    }
}
