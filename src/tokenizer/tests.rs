//! Golden tests against Python tokenizers 0.23.3.

use std::fs;

use serde::Deserialize;
use serde_json::{json, Value};

use super::{load, Info};

#[derive(Deserialize)]
struct Golden {
    tokenizers: Vec<GoldenTokenizer>,
    samples: Vec<GoldenSample>,
}

#[derive(Deserialize)]
struct GoldenTokenizer {
    name: String,
    file: String,
    sha256: String,
    info: GoldenInfo,
    counts: Vec<usize>,
}

#[derive(Deserialize)]
struct GoldenInfo {
    #[serde(rename = "vocabSize")]
    vocab_size: usize,
    #[serde(rename = "mergeCount")]
    merge_count: usize,
    #[serde(rename = "addedTokens")]
    added_tokens: usize,
}

#[derive(Deserialize)]
struct GoldenSample {
    id: String,
    text: String,
}

#[derive(Deserialize)]
struct FixtureGolden {
    fixtures: Vec<FixtureEntry>,
}

#[derive(Deserialize)]
struct FixtureEntry {
    name: String,
    file: String,
    sha256: String,
    info: GoldenInfo,
    samples: Vec<String>,
    counts: Vec<usize>,
}

fn manifest_path(relative: &str) -> String {
    format!("{}/{}", env!("CARGO_MANIFEST_DIR"), relative)
}

fn check_info(actual: &Info, name: &str, sha256: &str, expected: &GoldenInfo) {
    assert_eq!(actual.name, name);
    assert_eq!(actual.sha256, sha256);
    assert_eq!(actual.vocab_size, expected.vocab_size, "{name}: vocab_size");
    assert_eq!(
        actual.merge_count, expected.merge_count,
        "{name}: merge_count"
    );
    assert_eq!(
        actual.added_tokens, expected.added_tokens,
        "{name}: added_tokens"
    );
}

fn preview(text: &str) -> String {
    text.chars().take(60).collect()
}

#[test]
fn builtin_golden() {
    let golden: Golden =
        serde_json::from_str(include_str!("../../tests/tokenizer-data/golden.json")).expect("parse golden.json");
    assert_eq!(golden.tokenizers.len(), 22);
    assert!(
        golden.samples.len() >= 30,
        "need at least 30 samples per tokenizer"
    );
    assert!(golden.samples.iter().any(|s| s.text.is_empty()));
    assert!(golden.samples.iter().any(|s| s.id.contains("crlf")));
    assert!(golden.samples.iter().any(|s| s.id.contains("emoji")));
    assert!(golden.samples.iter().any(|s| s.id.contains("long")));

    for entry in &golden.tokenizers {
        let path = manifest_path(&format!("web/public/tokenizers/{}", entry.file));
        let data = fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        let tok = load(&entry.name, &data).unwrap_or_else(|e| panic!("load {}: {e}", entry.name));
        check_info(&tok.info(), &entry.name, &entry.sha256, &entry.info);

        assert_eq!(
            entry.counts.len(),
            golden.samples.len(),
            "{}: golden count length",
            entry.name
        );
        for (sample, &want) in golden.samples.iter().zip(&entry.counts) {
            let got = tok.count(sample.text.as_bytes());
            assert_eq!(
                got,
                want,
                "{} / sample {} ({:?}):",
                entry.name,
                sample.id,
                preview(&sample.text)
            );
            // Calling again exercises the internal per-piece cache, which must
            // never change the result.
            assert_eq!(
                tok.count(sample.text.as_bytes()),
                want,
                "{} / sample {} (second call)",
                entry.name,
                sample.id
            );
        }

        assert_eq!(tok.count(b""), 0, "{}: empty input", entry.name);

        // Invalid UTF-8 is decoded lossily and must never panic.
        let lossy = String::from_utf8_lossy(b"\xffabc\x80def\xf0\x9f").into_owned();
        assert_eq!(
            tok.count(b"\xffabc\x80def\xf0\x9f"),
            tok.count(lossy.as_bytes()),
            "{}: lossy decoding",
            entry.name
        );
    }
}

fn run_fixture_golden(raw: &str) {
    let golden: FixtureGolden = serde_json::from_str(raw).expect("parse fixture golden");
    assert!(!golden.fixtures.is_empty());
    for entry in &golden.fixtures {
        let path = manifest_path(&format!("tests/tokenizer-data/{}", entry.file));
        let data = fs::read(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
        let tok = load(&entry.name, &data).unwrap_or_else(|e| panic!("load {}: {e}", entry.name));
        check_info(&tok.info(), &entry.name, &entry.sha256, &entry.info);
        assert_eq!(entry.counts.len(), entry.samples.len());
        for (i, (text, &want)) in entry.samples.iter().zip(&entry.counts).enumerate() {
            let got = tok.count(text.as_bytes());
            assert_eq!(
                got,
                want,
                "{} / sample {} ({:?})",
                entry.name,
                i,
                preview(text)
            );
        }
    }
}

#[test]
fn synthetic_fixture_golden() {
    // v1 Go reference fixtures (unk/fuse_unk, byte_fallback, ignore_merges,
    // Split+ByteLevel and every added-token flag).
    run_fixture_golden(include_str!("../../tests/tokenizer-data/golden_synthetic.json"));
    // Normalizer Sequence (Replace + NFC), normalized added-token patterns,
    // lstrip/rstrip/single_word, and Split(String, MergedWithPrevious).
    run_fixture_golden(include_str!("../../tests/tokenizer-data/golden_custom.json"));
}

fn base_value(relative: &str) -> Value {
    let path = manifest_path(relative);
    let text = fs::read_to_string(&path).unwrap_or_else(|e| panic!("read {path}: {e}"));
    serde_json::from_str(&text).expect("parse fixture JSON")
}

fn load_value(value: &Value) -> Result<super::Tokenizer, String> {
    let data = serde_json::to_vec(value).expect("serialize fixture JSON");
    load("fixture", &data)
}

fn expect_error(value: &Value, needle: &str) {
    match load_value(value) {
        Ok(_) => panic!("expected load error containing {needle:?}"),
        Err(message) => assert!(
            message.contains(needle),
            "error {message:?} does not contain {needle:?}"
        ),
    }
}

fn mutated(base: &Value, mutate: impl FnOnce(&mut Value)) -> Value {
    let mut value = base.clone();
    mutate(&mut value);
    value
}

#[test]
fn rejects_unsupported_configurations() {
    let split_base = base_value("tests/tokenizer-data/tiny_split_bytelevel.json");
    let unk_base = base_value("tests/tokenizer-data/tiny_unk.json");

    assert!(load_value(&split_base).is_ok());
    assert!(load_value(&unk_base).is_ok());

    // Empty / malformed input and wrong version.
    assert!(load("empty", b"").is_err());
    assert!(load("bad", b"not json").is_err());
    expect_error(
        &mutated(&unk_base, |v| v["version"] = json!("2.0")),
        "unsupported tokenizer.json version",
    );

    // Non-null truncation / padding.
    expect_error(
        &mutated(&unk_base, |v| v["truncation"] = json!({"max_length": 8})),
        "truncation",
    );
    expect_error(
        &mutated(&unk_base, |v| v["padding"] = json!({"length": 8})),
        "padding",
    );

    // BPE options we deliberately do not implement.
    expect_error(
        &mutated(&unk_base, |v| v["model"]["dropout"] = json!(0.1)),
        "dropout",
    );
    expect_error(
        &mutated(&unk_base, |v| {
            v["model"]["continuing_subword_prefix"] = json!("_")
        }),
        "continuing_subword_prefix",
    );
    expect_error(
        &mutated(&unk_base, |v| {
            v["model"]["end_of_word_suffix"] = json!("</w>")
        }),
        "end_of_word_suffix",
    );
    expect_error(
        &mutated(&unk_base, |v| v["model"]["unk_token"] = json!("<missing>")),
        "unk_token",
    );
    expect_error(
        &mutated(&unk_base, |v| v["model"]["merges"] = json!(["a missing"])),
        "not in the vocabulary",
    );
    expect_error(
        &mutated(&unk_base, |v| v["model"]["merges"] = json!(["a b c"])),
        "legacy merge",
    );
    expect_error(
        &mutated(&unk_base, |v| v["model"]["type"] = json!("WordPiece")),
        "unsupported model type",
    );

    // Normalizers.
    expect_error(
        &mutated(&unk_base, |v| v["normalizer"] = json!({"type": "NFD"})),
        "unsupported normalizer type",
    );
    expect_error(
        &mutated(
            &unk_base,
            |v| {
                v["normalizer"] =
                    json!({"type": "Replace", "pattern": {"Regex": " +"}, "content": " "})
            },
        ),
        "only String",
    );

    // Pre-tokenizers.
    expect_error(
        &mutated(&unk_base, |v| {
            v["pre_tokenizer"] = json!({"type": "Whitespace"})
        }),
        "unsupported pre_tokenizer type",
    );
    expect_error(
        &mutated(&split_base, |v| {
            v["pre_tokenizer"]["pretokenizers"][0]["behavior"] = json!("MergedWithNext")
        }),
        "unsupported behavior",
    );
    expect_error(
        &mutated(&split_base, |v| {
            v["pre_tokenizer"]["pretokenizers"][2]["use_regex"] = json!(true)
        }),
        "ByteLevel",
    );
    expect_error(
        &mutated(&split_base, |v| {
            v["pre_tokenizer"]["pretokenizers"][2]["add_prefix_space"] = json!(true)
        }),
        "ByteLevel",
    );
}

/// Load every builtin once and report load and throughput timings. Ignored by
/// default so cargo test stays focused; run with
/// "cargo test tokenizer::tests::benchmark -- --ignored --nocapture --release".
#[test]
#[ignore]
fn benchmark() {
    use std::time::Instant;

    for name in [
        "deepseek-v4-flash",
        "qwen-4-35b-a3b",
        "kimi-dev-72b",
        "gemma-3-1b-it",
    ] {
        let path = manifest_path(&format!("web/public/tokenizers/{name}.json.gz"));
        let data = fs::read(&path).unwrap();
        let start = Instant::now();
        let tok = load(name, &data).unwrap();
        let load_ms = start.elapsed().as_millis();
        let info = tok.info();

        let mut text = String::new();
        while text.len() < 4 * 1024 * 1024 {
            text.push_str(&go_code_sample());
        }
        let start = Instant::now();
        let tokens = tok.count(text.as_bytes());
        let elapsed = start.elapsed();
        let mbps = text.len() as f64 / 1024.0 / 1024.0 / elapsed.as_secs_f64();
        println!(
            "{name}: load {load_ms} ms, vocab {} merges {} added {}, {} tokens, {:.2} MB/s over {:.1} MiB",
            info.vocab_size,
            info.merge_count,
            info.added_tokens,
            tokens,
            mbps,
            text.len() as f64 / 1024.0 / 1024.0
        );
    }
}

fn go_code_sample() -> String {
    [
        "package main\n\nimport (\n\t\"fmt\"\n\t\"strings\"\n)\n\n",
        "// Greeter 问候器\ntype Greeter struct { Name string }\n\n",
        "func (g *Greeter) Greet(who string) string {\n",
        "\treturn fmt.Sprintf(\"你好, %s! 我是 %s\", who, strings.TrimSpace(g.Name))\n}\n\n",
        "func main() { fmt.Println((&Greeter{Name: \" tkoc \"}).Greet(\"世界\")) }\n",
    ]
    .concat()
}
