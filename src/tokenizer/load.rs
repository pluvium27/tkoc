//! Parsing of HuggingFace `tokenizer.json` files and construction of the
//! runtime `Tokenizer` state.

use std::fmt;
use std::io::Read;
use std::marker::PhantomData;

use serde::de::{DeserializeSeed, Error as DeError, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::{Deserialize, Deserializer};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use crate::tokenizer::added::build_added;
use crate::tokenizer::bpe::BpeModel;
use crate::tokenizer::normalize::{NormStage, Normalizer};
use crate::tokenizer::pre_tokenizer::{PreStage, SplitBehavior, SplitKind, SplitStage};
use crate::tokenizer::util::{fast_map_with_capacity, FastMap};
use crate::tokenizer::{Info, Tokenizer};

#[derive(Deserialize)]
struct RawTokenizer {
    version: Option<String>,
    // Any non-null value is rejected; we never need to keep the contents.
    truncation: Option<IgnoredAny>,
    padding: Option<IgnoredAny>,
    #[serde(default)]
    added_tokens: Vec<RawAddedToken>,
    normalizer: Option<Value>,
    pre_tokenizer: Option<Value>,
    model: Option<RawModel>,
}

#[derive(Deserialize)]
pub(crate) struct RawAddedToken {
    pub(crate) id: Option<u32>,
    pub(crate) content: String,
    pub(crate) single_word: Option<bool>,
    pub(crate) lstrip: Option<bool>,
    pub(crate) rstrip: Option<bool>,
    pub(crate) normalized: Option<bool>,
}

struct RawModel {
    model_type: String,
    dropout: bool,
    unk_token: Option<String>,
    continuing_subword_prefix: Option<String>,
    end_of_word_suffix: Option<String>,
    fuse_unk: bool,
    byte_fallback: bool,
    ignore_merges: bool,
    vocab: Option<FastMap<String, u32>>,
    merges: Option<FastMap<u64, u64>>,
    merge_count: usize,
}

impl<'de> Deserialize<'de> for RawModel {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_map(RawModelVisitor)
    }
}

struct RawModelVisitor;

impl<'de> Visitor<'de> for RawModelVisitor {
    type Value = RawModel;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a BPE model object")
    }

    fn visit_map<A>(self, mut map: A) -> Result<RawModel, A::Error>
    where
        A: MapAccess<'de>,
    {
        let mut model_type: Option<String> = None;
        let mut dropout = false;
        let mut unk_token: Option<String> = None;
        let mut continuing_subword_prefix: Option<String> = None;
        let mut end_of_word_suffix: Option<String> = None;
        let mut fuse_unk = false;
        let mut byte_fallback = false;
        let mut ignore_merges = false;
        let mut vocab: Option<FastMap<String, u32>> = None;
        let mut merges: Option<FastMap<u64, u64>> = None;
        let mut merge_count = 0usize;
        let mut pending_merges: Option<Value> = None;

        while let Some(key) = map.next_key::<String>()? {
            match key.as_str() {
                "type" => model_type = Some(map.next_value()?),
                "dropout" => {
                    let value: Option<IgnoredAny> = map.next_value()?;
                    if value.is_some() {
                        dropout = true;
                    }
                }
                "unk_token" => unk_token = map.next_value()?,
                "continuing_subword_prefix" => continuing_subword_prefix = map.next_value()?,
                "end_of_word_suffix" => end_of_word_suffix = map.next_value()?,
                "fuse_unk" => fuse_unk = map.next_value::<Option<bool>>()?.unwrap_or(false),
                "byte_fallback" => {
                    byte_fallback = map.next_value::<Option<bool>>()?.unwrap_or(false)
                }
                "ignore_merges" => {
                    ignore_merges = map.next_value::<Option<bool>>()?.unwrap_or(false)
                }
                "vocab" => vocab = Some(map.next_value()?),
                "merges" => {
                    if let Some(vocab_ref) = vocab.as_ref() {
                        // Built-in tokenizer files put `vocab` before `merges`.
                        // Stream the merge array directly into the pair map and
                        // avoid retaining the (large) list of merge strings.
                        let (parsed, count) =
                            map.next_value_seed(MergesSeed { vocab: vocab_ref })?;
                        merges = Some(parsed);
                        merge_count = count;
                        pending_merges = None;
                    } else {
                        // Unusual field order: keep the raw JSON and process it
                        // after the vocabulary has been read.
                        pending_merges = Some(map.next_value()?);
                    }
                }
                _ => {
                    let _: IgnoredAny = map.next_value()?;
                }
            }
        }

        if let Some(pending) = pending_merges {
            if let Some(vocab_ref) = vocab.as_ref() {
                let (parsed, count) =
                    parse_merges_value(vocab_ref, &pending).map_err(A::Error::custom)?;
                merges = Some(parsed);
                merge_count = count;
            }
        }

        Ok(RawModel {
            model_type: model_type.unwrap_or_default(),
            dropout,
            unk_token,
            continuing_subword_prefix,
            end_of_word_suffix,
            fuse_unk,
            byte_fallback,
            ignore_merges,
            vocab,
            merges,
            merge_count,
        })
    }
}

/// A JSON string that borrows from the input when serde_json can (no escape
/// sequences), avoiding per-merge-token allocations for the huge Gemma table.
enum JStr<'de> {
    Borrowed(&'de str),
    Owned(String),
}

impl JStr<'_> {
    fn as_str(&self) -> &str {
        match self {
            JStr::Borrowed(s) => s,
            JStr::Owned(s) => s,
        }
    }
}

impl<'de> Deserialize<'de> for JStr<'de> {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct JStrVisitor<'de>(PhantomData<&'de ()>);

        impl<'de> Visitor<'de> for JStrVisitor<'de> {
            type Value = JStr<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string")
            }

            fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Ok(JStr::Borrowed(v))
            }

            fn visit_str<E>(self, v: &str) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Ok(JStr::Owned(v.to_owned()))
            }

            fn visit_string<E>(self, v: String) -> Result<Self::Value, E>
            where
                E: DeError,
            {
                Ok(JStr::Owned(v))
            }
        }

        deserializer.deserialize_str(JStrVisitor(PhantomData))
    }
}

struct MergesSeed<'a> {
    vocab: &'a FastMap<String, u32>,
}

impl<'de> DeserializeSeed<'de> for MergesSeed<'_> {
    type Value = (FastMap<u64, u64>, usize);

    fn deserialize<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_seq(MergesVisitor { vocab: self.vocab })
    }
}

struct MergesVisitor<'a> {
    vocab: &'a FastMap<String, u32>,
}

impl<'de> Visitor<'de> for MergesVisitor<'_> {
    type Value = (FastMap<u64, u64>, usize);

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("an array of merges")
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
    where
        A: SeqAccess<'de>,
    {
        // Most tokenizer.json merge lists are close to the vocabulary size;
        // this avoids an immediate rehash for the four common tokenizers.
        let mut merges: FastMap<u64, u64> = fast_map_with_capacity(self.vocab.len());
        let mut rank: u32 = 0;
        let mut scratch = String::new();
        loop {
            let seed = MergeEntrySeed {
                vocab: self.vocab,
                merges: &mut merges,
                rank: &mut rank,
                scratch: &mut scratch,
            };
            if seq.next_element_seed(seed)?.is_none() {
                break;
            }
        }
        Ok((merges, rank as usize))
    }
}

struct MergeEntrySeed<'a> {
    vocab: &'a FastMap<String, u32>,
    merges: &'a mut FastMap<u64, u64>,
    rank: &'a mut u32,
    scratch: &'a mut String,
}

impl<'de> DeserializeSeed<'de> for MergeEntrySeed<'_> {
    type Value = ();

    fn deserialize<D>(self, deserializer: D) -> Result<(), D::Error>
    where
        D: Deserializer<'de>,
    {
        deserializer.deserialize_any(MergeEntryVisitor {
            vocab: self.vocab,
            merges: self.merges,
            rank: self.rank,
            scratch: self.scratch,
        })
    }
}

struct MergeEntryVisitor<'a> {
    vocab: &'a FastMap<String, u32>,
    merges: &'a mut FastMap<u64, u64>,
    rank: &'a mut u32,
    scratch: &'a mut String,
}

impl MergeEntryVisitor<'_> {
    fn finish_legacy<E: DeError>(self, value: &str) -> Result<(), E> {
        if value.starts_with("#version") {
            return Ok(());
        }
        let mut parts = value.split(' ');
        let first = parts.next().unwrap_or("");
        let second = parts.next();
        if second.is_none() || parts.next().is_some() {
            return Err(E::custom(format!(
                "legacy merge {value:?} must contain exactly one space"
            )));
        }
        add_merge(
            self.vocab,
            self.merges,
            self.scratch,
            *self.rank,
            first,
            second.unwrap_or(""),
        )
        .map_err(E::custom)?;
        bump_rank::<E>(self.rank)
    }

    fn finish_tuple<E: DeError>(self, first: &str, second: &str) -> Result<(), E> {
        add_merge(
            self.vocab,
            self.merges,
            self.scratch,
            *self.rank,
            first,
            second,
        )
        .map_err(E::custom)?;
        bump_rank::<E>(self.rank)
    }
}

impl<'de> Visitor<'de> for MergeEntryVisitor<'_> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a legacy merge string or a [a, b] merge array")
    }

    fn visit_str<E>(self, v: &str) -> Result<(), E>
    where
        E: DeError,
    {
        self.finish_legacy(v)
    }

    fn visit_string<E>(self, v: String) -> Result<(), E>
    where
        E: DeError,
    {
        self.finish_legacy(&v)
    }

    fn visit_seq<A>(self, mut seq: A) -> Result<(), A::Error>
    where
        A: SeqAccess<'de>,
    {
        let first: JStr<'de> = seq
            .next_element()?
            .ok_or_else(|| A::Error::custom("merge array must contain two strings"))?;
        let second: JStr<'de> = seq
            .next_element()?
            .ok_or_else(|| A::Error::custom("merge array must contain two strings"))?;
        if seq.next_element::<IgnoredAny>()?.is_some() {
            return Err(A::Error::custom(
                "merge array must contain exactly two strings",
            ));
        }
        self.finish_tuple(first.as_str(), second.as_str())
    }
}

fn bump_rank<E: DeError>(rank: &mut u32) -> Result<(), E> {
    *rank = rank
        .checked_add(1)
        .ok_or_else(|| E::custom("too many merges"))?;
    Ok(())
}

fn add_merge(
    vocab: &FastMap<String, u32>,
    merges: &mut FastMap<u64, u64>,
    scratch: &mut String,
    rank: u32,
    first: &str,
    second: &str,
) -> Result<(), String> {
    let Some(&id_a) = vocab.get(first) else {
        return Err(format!(
            "model.merges[{rank}]: token {first:?} is not in the vocabulary"
        ));
    };
    let Some(&id_b) = vocab.get(second) else {
        return Err(format!(
            "model.merges[{rank}]: token {second:?} is not in the vocabulary"
        ));
    };
    scratch.clear();
    scratch.push_str(first);
    scratch.push_str(second);
    let Some(&new_id) = vocab.get(scratch.as_str()) else {
        return Err(format!(
            "model.merges[{rank}]: merged token {scratch:?} is not in the vocabulary"
        ));
    };
    let key = ((id_a as u64) << 32) | id_b as u64;
    let value = ((rank as u64) << 32) | new_id as u64;
    merges.insert(key, value);
    Ok(())
}

/// Fallback path when `merges` precedes `vocab` in the JSON object.
fn parse_merges_value(
    vocab: &FastMap<String, u32>,
    value: &Value,
) -> Result<(FastMap<u64, u64>, usize), String> {
    let items = value
        .as_array()
        .ok_or_else(|| "model.merges must be an array".to_string())?;
    let mut merges: FastMap<u64, u64> = fast_map_with_capacity(vocab.len());
    let mut rank: u32 = 0;
    let mut scratch = String::new();
    for (index, item) in items.iter().enumerate() {
        match item {
            Value::String(s) => {
                if s.starts_with("#version") {
                    continue;
                }
                let mut parts = s.split(' ');
                let first = parts.next().unwrap_or("");
                let second = parts.next();
                if second.is_none() || parts.next().is_some() {
                    return Err(format!(
                        "model.merges[{index}]: legacy merge {s:?} must contain exactly one space"
                    ));
                }
                add_merge(
                    vocab,
                    &mut merges,
                    &mut scratch,
                    rank,
                    first,
                    second.unwrap_or(""),
                )?;
            }
            Value::Array(pair) => {
                if pair.len() != 2 {
                    return Err(format!(
                        "model.merges[{index}]: expected a two-element array"
                    ));
                }
                let first = pair[0]
                    .as_str()
                    .ok_or_else(|| format!("model.merges[{index}]: expected a string"))?;
                let second = pair[1]
                    .as_str()
                    .ok_or_else(|| format!("model.merges[{index}]: expected a string"))?;
                add_merge(vocab, &mut merges, &mut scratch, rank, first, second)?;
            }
            _ => {
                return Err(format!(
                    "model.merges[{index}]: expected a string or a two-element array"
                ));
            }
        }
        rank = rank
            .checked_add(1)
            .ok_or_else(|| "too many merges".to_string())?;
    }
    Ok((merges, rank as usize))
}

fn opt_bool(
    obj: &Map<String, Value>,
    key: &str,
    default: bool,
    context: &str,
) -> Result<bool, String> {
    match obj.get(key) {
        None => Ok(default),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err(format!("{context}: {key} must be a boolean")),
    }
}

fn parse_normalizer(value: Option<&Value>) -> Result<Normalizer, String> {
    let mut stages = Vec::new();
    if let Some(value) = value {
        parse_normalizer_value(value, &mut stages, 0)?;
    }
    Ok(Normalizer::new(stages))
}

fn parse_normalizer_value(
    value: &Value,
    out: &mut Vec<NormStage>,
    depth: usize,
) -> Result<(), String> {
    if depth > 64 {
        return Err("sequence nesting is too deep".to_string());
    }
    let obj = value
        .as_object()
        .ok_or_else(|| "expected an object".to_string())?;
    let kind = obj
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing type".to_string())?;
    match kind {
        "Sequence" => {
            let children = obj
                .get("normalizers")
                .and_then(Value::as_array)
                .ok_or_else(|| "Sequence: missing normalizers array".to_string())?;
            for (i, child) in children.iter().enumerate() {
                parse_normalizer_value(child, out, depth + 1)
                    .map_err(|e| format!("stage {i}: {e}"))?;
            }
        }
        "NFC" => out.push(NormStage::Nfc),
        "Replace" => {
            let pattern = obj
                .get("pattern")
                .ok_or_else(|| "Replace: missing pattern".to_string())?;
            let pattern_obj = pattern
                .as_object()
                .ok_or_else(|| "Replace: pattern must be an object".to_string())?;
            if pattern_obj.contains_key("Regex") {
                return Err("Replace: Regex patterns are not supported (only String)".to_string());
            }
            let pattern = pattern_obj
                .get("String")
                .and_then(Value::as_str)
                .ok_or_else(|| "Replace: pattern must contain a String".to_string())?
                .to_string();
            let content = obj
                .get("content")
                .and_then(Value::as_str)
                .ok_or_else(|| "Replace: missing content".to_string())?
                .to_string();
            out.push(NormStage::Replace { pattern, content });
        }
        other => {
            return Err(format!(
                "unsupported normalizer type {other:?} (only NFC and Replace(String) are supported)"
            ));
        }
    }
    Ok(())
}

fn parse_pre_tokenizer(value: Option<&Value>) -> Result<Vec<PreStage>, String> {
    let mut stages = Vec::new();
    if let Some(value) = value {
        parse_pre_tokenizer_value(value, &mut stages, 0)?;
    }
    Ok(stages)
}

fn parse_pre_tokenizer_value(
    value: &Value,
    out: &mut Vec<PreStage>,
    depth: usize,
) -> Result<(), String> {
    if depth > 64 {
        return Err("sequence nesting is too deep".to_string());
    }
    let obj = value
        .as_object()
        .ok_or_else(|| "expected an object".to_string())?;
    let kind = obj
        .get("type")
        .and_then(Value::as_str)
        .ok_or_else(|| "missing type".to_string())?;
    match kind {
        "Sequence" => {
            let children = obj
                .get("pretokenizers")
                .and_then(Value::as_array)
                .ok_or_else(|| "Sequence: missing pretokenizers array".to_string())?;
            for (i, child) in children.iter().enumerate() {
                parse_pre_tokenizer_value(child, out, depth + 1)
                    .map_err(|e| format!("stage {i}: {e}"))?;
            }
        }
        "Split" => {
            let pattern = obj
                .get("pattern")
                .ok_or_else(|| "Split: missing pattern".to_string())?;
            let pattern_obj = pattern
                .as_object()
                .ok_or_else(|| "Split: pattern must be an object".to_string())?;
            let has_regex = pattern_obj.contains_key("Regex");
            let has_string = pattern_obj.contains_key("String");
            if has_regex && has_string {
                return Err("Split: pattern must be either Regex or String, not both".to_string());
            }
            let kind = if let Some(regex) = pattern_obj.get("Regex") {
                let regex = regex
                    .as_str()
                    .ok_or_else(|| "Split: pattern.Regex must be a string".to_string())?;
                let compiled = fancy_regex::Regex::new(regex)
                    .map_err(|e| format!("Split: compile regex {regex:?}: {e}"))?;
                SplitKind::Regex(compiled)
            } else if let Some(literal) = pattern_obj.get("String") {
                let literal = literal
                    .as_str()
                    .ok_or_else(|| "Split: pattern.String must be a string".to_string())?;
                if literal.is_empty() {
                    let compiled = fancy_regex::Regex::new("")
                        .map_err(|e| format!("Split: compile empty regex: {e}"))?;
                    SplitKind::Regex(compiled)
                } else {
                    SplitKind::Literal(literal.to_string())
                }
            } else {
                return Err("Split: pattern must contain Regex or String".to_string());
            };

            let behavior = match obj.get("behavior") {
                Some(Value::String(behavior)) if behavior == "Isolated" => SplitBehavior::Isolated,
                Some(Value::String(behavior)) if behavior == "MergedWithPrevious" => {
                    SplitBehavior::MergedWithPrevious
                }
                Some(Value::String(behavior)) if behavior == "Removed" => SplitBehavior::Removed,
                Some(Value::String(behavior)) => {
                    return Err(format!(
                        "Split: unsupported behavior {behavior:?} (only Isolated, MergedWithPrevious and Removed are supported)"
                    ));
                }
                Some(_) => return Err("Split: behavior must be a string".to_string()),
                None => return Err("Split: missing behavior".to_string()),
            };
            let invert = opt_bool(obj, "invert", false, "Split")?;
            out.push(PreStage::Split(SplitStage::new(kind, behavior, invert)));
        }
        "ByteLevel" => {
            let use_regex = opt_bool(obj, "use_regex", true, "ByteLevel")?;
            let add_prefix_space = opt_bool(obj, "add_prefix_space", false, "ByteLevel")?;
            if use_regex || add_prefix_space {
                return Err(format!(
                    "ByteLevel: unsupported configuration use_regex={use_regex} add_prefix_space={add_prefix_space} (only use_regex=false and add_prefix_space=false are supported)"
                ));
            }
            out.push(PreStage::ByteLevel);
        }
        other => {
            return Err(format!("unsupported pre_tokenizer type {other:?}"));
        }
    }
    Ok(())
}

fn build_model(
    name: &str,
    model: RawModel,
    added_tokens: &[RawAddedToken],
) -> Result<(BpeModel, usize, usize), String> {
    if model.model_type != "BPE" {
        return Err(format!(
            "tokenizer {name:?}: unsupported model type {:?} (only BPE is supported)",
            model.model_type
        ));
    }
    if model.dropout {
        return Err(format!(
            "tokenizer {name:?}: model.dropout is not supported (non-null dropout would make token counts non-deterministic)"
        ));
    }
    if let Some(prefix) = &model.continuing_subword_prefix {
        if !prefix.is_empty() {
            return Err(format!(
                "tokenizer {name:?}: model.continuing_subword_prefix={prefix:?} is not supported"
            ));
        }
    }
    if let Some(suffix) = &model.end_of_word_suffix {
        if !suffix.is_empty() {
            return Err(format!(
                "tokenizer {name:?}: model.end_of_word_suffix={suffix:?} is not supported"
            ));
        }
    }
    let vocab = model
        .vocab
        .ok_or_else(|| format!("tokenizer {name:?}: model.vocab is missing"))?;
    let merges = model
        .merges
        .ok_or_else(|| format!("tokenizer {name:?}: model.merges is missing"))?;
    let vocab_size = vocab.len();

    let mut char_ids: FastMap<char, u32> = default_fast_map();
    for (token, &id) in vocab.iter() {
        let mut chars = token.chars();
        if let Some(ch) = chars.next() {
            if chars.next().is_none() {
                char_ids.insert(ch, id);
            }
        }
    }

    let mut fb_ids = [0u32; 256];
    let mut fb_valid = [false; 256];
    if model.byte_fallback {
        for (b, valid) in fb_valid.iter_mut().enumerate() {
            let token = format!("<0x{b:02X}>");
            if let Some(&id) = vocab.get(&token) {
                fb_ids[b] = id;
                *valid = true;
            }
        }
    }

    let mut has_unk = false;
    let mut unk_id = 0u32;
    if let Some(unk) = &model.unk_token {
        match vocab.get(unk) {
            Some(&id) => {
                has_unk = true;
                unk_id = id;
            }
            None => {
                // Some tokenizers (MiniCPM5) declare the unknown token only
                // through added_tokens instead of model.vocab. It can still
                // serve as the BPE fallback id, just like in HF tokenizers.
                let added = added_tokens
                    .iter()
                    .find(|token| token.content.as_str() == unk.as_str())
                    .and_then(|token| token.id);
                match added {
                    Some(id) => {
                        has_unk = true;
                        unk_id = id;
                    }
                    None => {
                        return Err(format!(
                            "tokenizer {name:?}: model.unk_token {unk:?} is not in the vocabulary"
                        ));
                    }
                }
            }
        }
    }

    let retained_vocab = if model.ignore_merges {
        Some(vocab)
    } else {
        None
    };

    let bpe = BpeModel::new(
        char_ids,
        fb_ids,
        fb_valid,
        merges,
        has_unk,
        unk_id,
        model.fuse_unk,
        model.byte_fallback,
        model.ignore_merges,
        retained_vocab,
    );
    Ok((bpe, vocab_size, model.merge_count))
}

fn default_fast_map<K, V>() -> FastMap<K, V> {
    FastMap::default()
}

fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    hex::encode(digest)
}

pub(crate) fn load(name: &str, data: &[u8]) -> Result<Tokenizer, String> {
    if data.is_empty() {
        return Err(format!("tokenizer {name:?}: empty tokenizer data"));
    }
    let decompressed;
    let data = if data.starts_with(&[0x1f, 0x8b]) {
        let mut decoder = flate2::read::GzDecoder::new(data);
        let mut bytes = Vec::new();
        decoder
            .read_to_end(&mut bytes)
            .map_err(|error| format!("tokenizer {name:?}: decompress gzip: {error}"))?;
        decompressed = bytes;
        decompressed.as_slice()
    } else {
        data
    };
    let sha256 = sha256_hex(data);
    let raw: RawTokenizer = serde_json::from_slice(data)
        .map_err(|e| format!("tokenizer {name:?}: parse tokenizer.json: {e}"))?;

    if let Some(version) = &raw.version {
        if version != "1.0" {
            return Err(format!(
                "tokenizer {name:?}: unsupported tokenizer.json version {version:?} (only 1.0 is supported)"
            ));
        }
    }
    if raw.truncation.is_some() {
        return Err(format!(
            "tokenizer {name:?}: truncation configuration is not supported"
        ));
    }
    if raw.padding.is_some() {
        return Err(format!(
            "tokenizer {name:?}: padding configuration is not supported"
        ));
    }

    let normalizer = parse_normalizer(raw.normalizer.as_ref())
        .map_err(|e| format!("tokenizer {name:?}: normalizer: {e}"))?;
    let stages = parse_pre_tokenizer(raw.pre_tokenizer.as_ref())
        .map_err(|e| format!("tokenizer {name:?}: pre_tokenizer: {e}"))?;
    let raw_model = raw
        .model
        .ok_or_else(|| format!("tokenizer {name:?}: missing model"))?;
    let (model, vocab_size, merge_count) = build_model(name, raw_model, &raw.added_tokens)?;
    let (added, added_tokens) = build_added(raw.added_tokens, &normalizer);

    let info = Info {
        name: name.to_string(),
        sha256,
        vocab_size,
        merge_count,
        added_tokens,
    };
    Ok(Tokenizer::from_parts(
        info, normalizer, stages, added, model,
    ))
}
