#!/usr/bin/env python3
"""Generate golden test data for the Rust tokenizer core.

Run with a Python that has tokenizers 0.23.3 installed:

    python3 tests/tokenizer-data/gen_golden.py

The script reads the built-in tokenizers from web/public/tokenizers (read-only)
and writes golden.json, tiny_merged_previous.json, tiny_normalizer_sequence.json
and golden_custom.json in this directory. Rust tests only read the generated
files and never invoke Python.
"""
import hashlib
import gzip
import json
import os

import tokenizers
from tokenizers import Tokenizer

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.abspath(os.path.join(HERE, "..", ".."))
TOKENIZER_DIR = os.path.join(ROOT, "web", "public", "tokenizers")
BT = chr(96)


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def read_json(path):
    if path.endswith(".gz"):
        with gzip.open(path, "rt", encoding="utf-8") as f:
            return json.load(f)
    with open(path, "r", encoding="utf-8") as f:
        return json.load(f)


def builtin_path(name):
    file_name = MODEL_FILES.get(name)
    if file_name is None:
        raise FileNotFoundError(name)
    path = os.path.join(TOKENIZER_DIR, file_name)
    if not os.path.exists(path):
        raise FileNotFoundError(path)
    return path


def read_builtin_bytes(name):
    with open(builtin_path(name), "rb") as f:
        raw = f.read()
    if raw[:2] == b"\x1f\x8b":
        raw = gzip.decompress(raw)
    return raw


def info_of_doc(doc):
    model = doc["model"]
    seen = {t["content"] for t in doc.get("added_tokens") or [] if t.get("content")}
    return {
        "vocabSize": len(model["vocab"]),
        "mergeCount": len(model["merges"]),
        "addedTokens": len(seen),
    }


CATALOG = read_json(os.path.join(TOKENIZER_DIR, "catalog.json"))
CATALOG_MODELS = [
    (model["id"], os.path.basename(model["path"]))
    for provider in CATALOG["providers"]
    for model in provider["models"]
]
MODEL_FILES = dict(CATALOG_MODELS)

# Model entries that share a tokenizer file are separate in the catalog but
# only one representative is needed for the per-file golden counts.
BUILTINS = []
_seen_files = set()
for _model_id, _file_name in CATALOG_MODELS:
    if _file_name in _seen_files:
        continue
    _seen_files.add(_file_name)
    BUILTINS.append(_model_id)

DOCS = {name: read_json(builtin_path(name)) for name in BUILTINS}
ADDED = {name: [a["content"] for a in DOCS[name].get("added_tokens") or []] for name in BUILTINS}


def find_added(name, prefix):
    for item in ADDED[name]:
        if item.startswith(prefix):
            return item
    raise KeyError((name, prefix))


DS_BOS = ADDED["deepseek-v4-flash"][0]
DS_EOS = ADDED["deepseek-v4-flash"][1]
DS_REF = find_added("deepseek-v4-flash", "<｜ref")
DS_SLASH_REF = find_added("deepseek-v4-flash", "<｜/ref")
DS_FIM_HOLE = find_added("deepseek-v4-flash", "<｜fim")
DS_TOOL_BEGIN = find_added("deepseek-v4-flash", "<｜tool▁calls▁begin")
DS_USER = find_added("deepseek-v4-flash", "<｜User")
QWEN_TOOL = find_added("qwen-4-35b-a3b", "<")
KIMI_TOOL = find_added("kimi-dev-72b", "<")
GEMMA_IMG = find_added("gemma-3-1b-it", "<image_soft")
GEMMA_UNUSED = find_added("gemma-3-1b-it", "<unused6241")

go_code = r'''package main

import (
    "fmt"
    "strings"
)

// Greeter 问候器
type Greeter struct {
    Name string
}

func (g *Greeter) Greet(who string) string {
    return fmt.Sprintf("你好, %s! 我是 %s", who, strings.TrimSpace(g.Name))
}

func main() {
    fmt.Println((&Greeter{Name: " tkoc "}).Greet("世界"))
}
'''

js_code = (
    "// 统计 token 的前端脚本\n"
    "const re = /[a-z]+/gi;\n"
    "export function countTokens(text) {\n"
    "  const lines = text.split(/\\r?\\n/);\n"
    "  let total = 0;\n"
    "  for (const line of lines) {\n"
    "    total += (line.match(re) || []).length;\n"
    "  }\n"
    "  return total;\n"
    "}\n"
    "console.log(countTokens('hello ' + world + ' 🚀'));\n"
)

python_code = (
    "from dataclasses import dataclass\n\n"
    "@dataclass\n"
    "class Counter:\n"
    '    """统计器"""\n'
    '    name: str = "tkoc"\n\n'
    "    def count(self, text: str) -> int:\n"
    "        # 中文注释：按空白切分\n"
    "        return sum(len(part) for part in text.split() if part)\n\n"
    'if __name__ == "__main__":\n'
    '    print(Counter().count("Hello, 世界! 👋"))\n'
)

markdown_code = (
    "# Token Counter 标题\n\n"
    "> 纯前端统计 token 数量的工具 🚀\n\n"
    "| 列 | 说明 |\n"
    "| --- | --- |\n"
    "| " + BT + "bytes" + BT + " | 原始字节数 |\n"
    "| " + BT + "tokens" + BT + " | 按 tokenizer 统计的 token 数 |\n\n"
    + BT * 3 + "go\n"
    'fmt.Println("hello, 世界")\n'
    + BT * 3 + "\n\n"
    "- [x] 支持 Go\n"
    "- [ ] 支持 Rust\n"
)

rust_code = (
    "use std::collections::HashMap;\n\n"
    "/// 统计重复词\n"
    "pub fn frequencies(text: &str) -> HashMap<&str, usize> {\n"
    "    let mut map = HashMap::new();\n"
    "    for word in text.split_whitespace() {\n"
    "        *map.entry(word).or_insert(0) += 1;\n"
    "    }\n"
    "    map\n"
    "}\n"
)

cpp_code = (
    "#include <iostream>\n#include <string>\n\n"
    "int main() {\n"
    '    std::string s = "你好\\nworld";\n'
    "    for (char c : s) std::cout << c;\n"
    "    return 0;\n"
    "}\n"
)

shell_code = (
    "#!/bin/sh\n"
    "set -eu\n"
    'for f in "$@"; do\n'
    "  printf '%s\\n' \"$f\" | tr '[:upper:]' '[:lower:]'\n"
    "done\n"
)

json_code = (
    '{"name":"tkoc","version":"0.2.0","tags":["tokenizer","wasm"],'
    '"counts":{"go":42,"python":17},"nested":{"ok":true,"none":null}}'
)

base_samples = [
    ("empty", ""),
    ("go-snippet", go_code),
    ("js-snippet", js_code),
    ("python-snippet", python_code),
    ("markdown-snippet", markdown_code),
    ("rust-snippet", rust_code),
    ("cpp-snippet", cpp_code),
    ("shell-snippet", shell_code),
    ("json-snippet", json_code),
    ("chinese", "中文测试文本，包含多种标点符号！？；：“”‘’（）【】《》、……\n第二行。"),
    ("japanese", "日本語のテキストです。これはテストです。カタカナとひらがなと漢字。"),
    ("korean", "한국어 텍스트입니다. 테스트 중입니다."),
    ("emoji", "😀😃😄😁😆😅😂🤣🥲☺️😊😇🙂🙃😉😌😍🥰😘😗😙😚👨‍👩‍👧‍👦👩🏽‍💻🏳️‍🌈"),
    ("emoji-zwj", "👩‍❤️‍💋‍👨 👨‍👩‍👧‍👦 🏴‍☠️ 🧑‍🤝‍🧑"),
    ("crlf", "line1\r\nline2\r\n\r\nline3\r\n\tindented\r\n"),
    ("mixed-newlines", "a\r\nb\rc\nd\r\r\n\n"),
    ("newline-only", "\n"),
    ("space-only", "   "),
    ("tab-only", "\t\t\t"),
    ("long-a", "a" * 4096),
    ("long-space", " " * 2048),
    ("long-mixed", "hello world 中文😀\t" * 200),
    ("long-code", "func f(x int) int {\n\tif x < 0 {\n\t\treturn -x\n\t}\n\treturn x\n}\n" * 100),
    ("long-word", "x" * 1000),
    ("gemma-long-text", ("The quick brown fox jumps over the lazy dog. " * 40)),
    ("whitespace", "   \t\n\r\n  \n  \u00a0\u2003\u3000\u2028\u2029\t"),
    ("unicode-spaces", "a\u00a0b\u1680c\u2000d\u2003e\u2028f\u2029g\u202fh\u205fi\u3000j"),
    ("regex-whitespace", "a  b   c\n\n d\t\t e \r\n  f\ng\u00a0h"),
    ("regex-apostrophes", "I'm we're they'll he'd it's can't you've I'd we'd shouldn't"),
    ("regex-numbers", "1234567890 １２３４５６７８９０ ١٢٣٤٥٦٧٨٩٠ Ⅳ ㊀ ① ⑵ ½"),
    ("regex-leading", "  hello   world 123abc !?foo 中文 bar12baz"),
    ("combining", "e\u0301 a\u0308 o\u0304 \u0915\u094d\u0937 \u0e01\u0e33"),
    ("combining-2", "Cafe\u0301 na\u0069\u0308ve re\u0301sume\u0301 \u1100\u1161\u11a8 \u212b"),
    ("nfc-korean", "\u1100\u1161 \u1102\u1161 \u1107\u1161\u11ab \u1100\u1173\u11af"),
    ("nfc-cjk", "\uFA10 \uF900 \u2F00 \uFDFA"),
    ("bom", "\ufeffhello world\ufeff"),
    ("html", '<div class="x">&amp; 中文</div>\n<script>const a = 1 < 2 && 3 > 2;</script>\n'),
    ("paths-urls", r"https://example.com/a/b?c=d&e=f#g /usr/bin/env python3 C:\Users\test\file.txt"),
    ("punct", "!@#$%^&*()_+-=[]{}|;:',.<>/?~\"\\\\" * 50 + BT * 10),
    ("nul-controls", "a\x00b\x07c\x1b[31mred\x1b[0m\x0c\x0b"),
    ("mixed-cjk", "中文测试测试中文，日本語テスト、한국어 테스트。abc123"),
    ("code-comments", '// 注释 comment\n/* block 块 */\nconst s = "字符串"; # shell\n'),
    ("unicode-scripts", "Ελληνικά Русский العربية עברית हिन्दी ไทย ລາວ မြန်မာ 中文 日本語 한국어"),
    ("long-unicode", "😀🚀中文éßΩ\u0301\u200d\u00a0" * 50),
    ("special-ds", DS_BOS + "系统提示" + DS_EOS + "\n" + DS_REF + "引用" + DS_SLASH_REF),
    ("special-ds-normalized", DS_FIM_HOLE + " " + DS_TOOL_BEGIN + " " + DS_USER + " hello"),
    ("special-ds-repeated", (DS_BOS + "x") * 3 + DS_EOS * 2),
    ("special-qwen", "<|im_start|>user\nhello<|im_end|><|endoftext|>" + QWEN_TOOL),
    ("special-kimi", "<|im_start|>user\nhello<|im_end|><|endoftext|>" + KIMI_TOOL),
    ("special-gemma", "<bos><eos><pad><unk><mask>[multimodal]<unused0>" + GEMMA_UNUSED + GEMMA_IMG),
    ("special-all", DS_BOS + "<|im_start|>" + QWEN_TOOL + KIMI_TOOL + "<bos><unused0><image_soft_token>"),
    ("special-partial", "a<｜refb｜>c<｜/ref｜>d<|im_start|>e<|im_end|>f<|endoftext|>g<|place_holder_mm_span_0442|>h"),
    ("special-partial-gemma", "a<unused6242>b<unused6241>c<image_soft_tokenx>d<bos"),
    ("special-adjacent", "foo" + DS_BOS + "bar<|im_start|>" + "baz<unused0>qux"),
    ("special-new-1", "<|im_start|><|im_end|><|endoftext|><|tool_call><|turn><|image_pad><|object_ref_start|><tool_response>"),
    ("special-new-2", "[BOS][EOS]<|end_of_msg|>[start_header_id][EOT]<|media_begin|><|reserved_token_163592|>"),
    ("special-new-3", "<s></s><|im_sep|><think></think><function name><|im_start|>"),
    ("special-new-4", "<\u200bfim_prefix>x<\u200bfim_middle>y<\u200breponame>z<\u200bfunction_call>"),
    ("special-deepseek-v3", "<｜search▁begin｜>query<｜search▁end｜><think>reason</think><｜fim▁hole｜><｜fim▁begin｜><｜fim▁end｜><|EOT|>"),
    ("special-deepseek-v3.2", "｜DSML｜<dsml:tool_calls>query</dsml:tool_calls>"),
    ("gemma-spaces", " hello  world   trailing "),
    ("gemma-underscore", "▁hello▁world▁ ▁ ▁▁x"),
    ("gemma-byte-fallback", "a\uE000b\U0001F9FFc\u0378d\u2FA1Ee"),
    ("rare-cjk", "𠀀𠀁𪚥𰻞𱍐 㐀 䶵"),
    ("emoji-rare", "🫠🫡🫢🫣🫥🫧🫨🩷🩵🩶🩷🧌🪿🪼🪽🪾🫎🫏"),
    ("numbers-punct", "1,234.56 -0.5 +7 3/4 50% $99.99 €100 ¥200 £5 ©®™ § ¶ • … — –"),
    ("quotes-backslash", "He said \"hello\\nworld\" and 'bye' then \\\\server\\share"),
    ("csv-like", "id,name,value\n1,alpha,10\n2,beta,20\n3,\"包含,逗号\",30\n"),
    ("url-query", "https://example.com/search?q=hello+world&lang=zh-CN&page=2#results"),
    ("template-literals", "'Hello ' + name + '!' + '\\u4e2d\\u6587' + \"tab\\tnewline\\n\""),
    ("valid-mixed", "if (x < 0) { return -x; } else { return x; }\n\u00a0\t  \r\n"),
]

samples = [{"id": sid, "text": text} for sid, text in base_samples]

golden = {
    "tokenizers_version": tokenizers.__version__,
    "samples": samples,
    "tokenizers": [],
}

for name in BUILTINS:
    path = builtin_path(name)
    raw = read_builtin_bytes(name)
    tok = Tokenizer.from_str(raw.decode("utf-8"))
    counts = [len(tok.encode(s["text"], add_special_tokens=False).ids) for s in samples]
    golden["tokenizers"].append({
        "name": name,
        "file": os.path.basename(path),
        "sha256": hashlib.sha256(raw).hexdigest(),
        "info": info_of_doc(DOCS[name]),
        "counts": counts,
    })
    print("builtin", name, "samples", len(samples), "tokens", sum(counts))

with open(os.path.join(HERE, "golden.json"), "w", encoding="utf-8") as f:
    json.dump(golden, f, ensure_ascii=False, indent=1)
    f.write("\n")


def added(content, **kw):
    d = {
        "id": 0,
        "content": content,
        "single_word": False,
        "lstrip": False,
        "rstrip": False,
        "normalized": False,
        "special": False,
    }
    d.update(kw)
    return d


def write_fixture(name, sample_texts, merges, added_tokens, pre_tokenizer, normalizer,
                  model_opts=None, base_vocab=None):
    vocab = {}

    def add(tok):
        if tok not in vocab:
            vocab[tok] = len(vocab)

    for tok in base_vocab or []:
        add(tok)
    for text in sample_texts:
        for ch in text:
            add(ch)
    for t in added_tokens:
        for ch in t["content"]:
            add(ch)
    add("\u2581")
    add("\u0301")
    normalized_merges = []
    for pair in merges:
        a, b = pair
        add(a)
        add(b)
        add(a + b)
        normalized_merges.append([a, b])
    out_added = []
    for i, token in enumerate(added_tokens):
        token = dict(token)
        token["id"] = len(vocab) + i
        out_added.append(token)
    model_opts = model_opts or {}
    doc = {
        "version": "1.0",
        "truncation": None,
        "padding": None,
        "added_tokens": out_added,
        "normalizer": normalizer,
        "pre_tokenizer": pre_tokenizer,
        "post_processor": None,
        "decoder": None,
        "model": {
            "type": "BPE",
            "dropout": None,
            "unk_token": model_opts.get("unk_token"),
            "continuing_subword_prefix": model_opts.get("continuing_subword_prefix"),
            "end_of_word_suffix": model_opts.get("end_of_word_suffix"),
            "fuse_unk": model_opts.get("fuse_unk", False),
            "byte_fallback": model_opts.get("byte_fallback", False),
            "ignore_merges": model_opts.get("ignore_merges", False),
            "vocab": vocab,
            "merges": normalized_merges,
        },
    }
    path = os.path.join(HERE, name + ".json")
    with open(path, "w", encoding="utf-8") as f:
        json.dump(doc, f, ensure_ascii=False, indent=1)
        f.write("\n")
    return path, doc


a_samples = [
    "",
    "a b",
    "a  b",
    " a b ",
    "a b ab",
    "a  b  ab ",
    "ab a b",
    "aa b",
    "aaa",
    "a <TAG> b",
    "<TAG>a b",
    "a b<TAG>",
    "a\r\nb",
    "a\tb",
    "\t a \t b ",
    "<TAG><TAG>",
    "a<TAG>b",
    "x y z ab aa ba aaa",
    "  ",
    " ",
    "a b c d e f",
]
a_added = [added("<TAG>"), added("AB", single_word=True), added("X", lstrip=True, rstrip=True)]
a_pre = {
    "type": "Split",
    "pattern": {"String": " "},
    "behavior": "MergedWithPrevious",
    "invert": False,
}
a_path, a_doc = write_fixture(
    "tiny_merged_previous",
    a_samples,
    [["a", "b"], ["a", " "], ["b", " "], ["ab", " "], ["b", "a"], ["a", "a"], ["aa", " "], ["ab", "a"]],
    a_added,
    a_pre,
    None,
    base_vocab=["a", "b", " ", "c", "d", "e", "f", "x", "y", "z"],
)

b_added = [
    added("hello world", normalized=True),
    added("cafe\u0301", normalized=True),
    added("RAW TOKEN"),
    added("WORD", single_word=True),
    added("LST", lstrip=True),
    added("RST", rstrip=True),
    added("both", single_word=True, lstrip=True, rstrip=True),
    added("<TAG>"),
]
b_normalizer = {
    "type": "Sequence",
    "normalizers": [
        {"type": "Replace", "pattern": {"String": " "}, "content": "\u2581"},
        {"type": "NFC"},
    ],
}
b_pre = {
    "type": "Split",
    "pattern": {"String": " "},
    "behavior": "MergedWithPrevious",
    "invert": False,
}
b_samples = [
    "",
    "hello world",
    "hello  world",
    "hello world foo",
    "hello worldhello world",
    "hello world hello world",
    "cafe\u0301",
    "caf\u00e9",
    "cafe",
    "cafe\u0301x",
    "x cafe\u0301 y",
    "RAW TOKEN",
    "a RAW TOKEN b",
    "RAW TOKENRAW TOKEN",
    "hello world RAW TOKEN cafe\u0301",
    "   LST",
    "LST   ",
    "a   LST   b",
    "a RST b",
    "  RST  ",
    "x both y",
    "WORDs",
    "a WORD b",
    "WORD",
    "(WORD)",
    "WORD WORD",
    "<TAG>hello world",
    "hello world<TAG>",
    "<TAG>RAW TOKEN<unused>",
    "hello world\nsecond line\tand\ttabs",
    "   ",
    "\t\n",
    "hello\u00a0world",
    "café hello world",
]
b_path, b_doc = write_fixture(
    "tiny_normalizer_sequence",
    b_samples,
    [],
    b_added,
    b_pre,
    b_normalizer,
)

custom = {
    "tokenizers_version": tokenizers.__version__,
    "fixtures": [],
}
for name, path, doc, fixture_samples in [
    ("tiny_merged_previous", a_path, a_doc, a_samples),
    ("tiny_normalizer_sequence", b_path, b_doc, b_samples),
]:
    tok = Tokenizer.from_file(path)
    counts = [len(tok.encode(s, add_special_tokens=False).ids) for s in fixture_samples]
    custom["fixtures"].append({
        "name": name,
        "file": name + ".json",
        "sha256": sha256_file(path),
        "info": info_of_doc(doc),
        "samples": fixture_samples,
        "counts": counts,
    })
    print("custom", name, "samples", len(fixture_samples), "tokens", sum(counts))

with open(os.path.join(HERE, "golden_custom.json"), "w", encoding="utf-8") as f:
    json.dump(custom, f, ensure_ascii=False, indent=1)
    f.write("\n")
