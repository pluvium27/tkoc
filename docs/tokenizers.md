# 词表与分词预设

站点的内置词表放在 `web/public/tokenizers/`，与根目录的 `tokenizers` 符号链接指向同一份文件。当前共有 **36 个模型条目**，但只有 **22 个预压缩的 `<文件>.json.gz`**（原始 JSON 不进仓库）：不同模型如果使用同一份 tokenizer，会在列表中分别显示，并在 `catalog.json` 里指向同一个 `path`。`catalog.json` 记录解压后的 `size` 与 `sha256`，以及压缩文件的 `downloadSize`。

浏览器按需下载后校验并缓存解压后的 JSON 字节（IndexedDB 以原始 SHA-256 为键）：如果静态服务器给 `.json.gz` 响应加了 `Content-Encoding: gzip`，`fetch` 已自动解压；如果服务器直接返回原始 gzip 字节，页面会用 `DecompressionStream` 解压。浏览器端不支持 `DecompressionStream` 时（且确实收到未解压 gzip）会给出明确错误。CLI 先读本地路径/`./tokenizers/<id>.json.gz`（也兼容旧的 `<id>.json`）；模型条目共享文件时通过本地 `./tokenizers/catalog.json` 的 `path` 解析，远程下载时通过站点 catalog 解析。也可以直接给本地路径或 URL。

清单 `catalog.json` 的字段为 `providers[].id/name/defaultExpanded/models[].id/name/path/size/downloadSize/sha256/defaultChecked`。`defaultChecked` 只在 `deepseek-v4.1-flash` 上为 `true`；DeepSeek 分组默认展开，其余分组初始折叠；DeepSeek 分组内按版本从新到旧排列（`deepseek-v4.1-flash` 在前）。用户一旦改动过勾选，浏览器会以本地缓存 `tkoc-tokenizers` 的集合为准（首次无缓存才使用 catalog 默认值）；CLI 的 `--tokenizer interactive` 直接回车也使用 catalog 的 `defaultChecked`。分组展开/折叠状态缓存在 `tkoc-tokenizer-groups`（按分组 id 记录 boolean），刷新后保持；面板顶部可按模型名搜索，搜索时匹配分组临时展开，搜索中的折叠不写入缓存。

## 内置词表

当前 22 个压缩文件（36 个模型条目）合计约 **66.8 MiB**；原始 JSON 合计约 **323.1 MiB**。

| 厂商 | 压缩文件 | 显示的模型条目 | 原始大小 | 下载大小（gzip -9） | SHA-256 (前 16 位) | 来源 / 许可 |
| --- | --- | --- | ---: | ---: | --- | --- |
| DeepSeek | `deepseek-v4.1-flash.json.gz` | `deepseek-v4.1-flash` | 6.07 MiB | 1.78 MiB | `c90dfa01249db1be` | 用户本地 `tokenizer.json.d/ds-v4.1-flash/tokenizer.json` |
| DeepSeek | `deepseek-v4-pro.json.gz` | `deepseek-v4-pro` | 6.07 MiB | 1.78 MiB | `8f9f37ca37fdc4f5` | 用户本地 `tokenizer.json.d/ds-v4-pro/tokenizer.json` |
| DeepSeek | `deepseek-v4-flash.json.gz` | `deepseek-v4-flash` | 6.07 MiB | 1.78 MiB | `89085f12ef79460a` | 用户本地 `tokenizer.json.d/ds-v4-flash/tokenizer.json` |
| DeepSeek | `deepseek-v3.2.json.gz` | `deepseek-v3.2` | 7.48 MiB | 1.83 MiB | `cd050be35cae877f` | HF `deepseek-ai/DeepSeek-V3.2` 的 `tokenizer.json`；MIT |
| DeepSeek | `deepseek-v3.1.json.gz` | `deepseek-v3.1` | 7.48 MiB | 1.83 MiB | `32b34a41212e92f6` | HF `deepseek-ai/DeepSeek-V3.1` 的 `tokenizer.json`；MIT |
| DeepSeek | `deepseek-v3.json.gz` | `deepseek-v3` | 7.48 MiB | 1.83 MiB | `621ac2e32d0dba65` | HF `deepseek-ai/DeepSeek-V3` 的 `tokenizer.json`；DeepSeek LICENSE-MODEL（自定义模型许可，含用途限制；代码为 MIT） |
| DeepSeek | `deepseek-r1.json.gz` | `deepseek-r1` | 7.48 MiB | 1.83 MiB | `ecb6f9fc36989434` | HF `deepseek-ai/DeepSeek-R1` 的 `tokenizer.json`；MIT |
| Qwen | `qwen-4-35b-a3b.json.gz` | `qwen-4-35b-a3b` | 12.69 MiB | 3.38 MiB | `acfb8b5f1aefe5b6` | 用户本地 `tokenizer.json.d/qwen-4-35b-a3b/tokenizer.json` |
| Qwen | `qwen3.5+qwen3.6.json.gz` | `qwen3.5-0.8b` / `qwen3.5-2b` / `qwen3.5-4b` / `qwen3.5-9b` / `qwen3.5-27b` / `qwen3.5-35b-a3b` / `qwen3.5-122b-a10b` / `qwen3.5-397b-a17b` / `qwen3.6-27b` / `qwen3.6-35b-a3b` | 12.21 MiB | 3.35 MiB | `5f9e4d4901a92b99` | HF `Qwen/Qwen3.5-*`（0.8B/2B/4B/9B/27B/35B-A3B/122B-A10B/397B-A17B）与 `Qwen/Qwen3.6-27B` / `Qwen/Qwen3.6-35B-A3B` 共用此文件；Apache-2.0 |
| Qwen | `qwen3.8-27b.json.gz` | `qwen3.8-27b` | 12.22 MiB | 3.35 MiB | `0997f410c57a1f4e` | HF `Qwen/Qwen3.8-27B`；Apache-2.0 |
| Qwen | `qwen3-8b.json.gz` | `qwen3-8b` | 10.89 MiB | 1.96 MiB | `aeb13307a71acd8f` | HF `Qwen/Qwen3-8B`；Apache-2.0 |
| Gemma | `gemma-3-1b-it.json.gz` | `gemma-3-1b-it` | 31.84 MiB | 5.18 MiB | `4667f2089529e8e7` | HF `unsloth/gemma-3-1b-it` 镜像（`google/gemma-3-1b-it` 原仓库受限），Gemma Terms of Use |
| Gemma | `gemma-4-e2b.json.gz` | `gemma-4-e2b` | 30.67 MiB | 5.14 MiB | `ab26b2add729e6f6` | HF `google/gemma-4-E2B-it`；HF 卡片标注 Apache-2.0 |
| Gemma | `gemma-4-e4b.json.gz` | `gemma-4-e4b` | 30.67 MiB | 5.14 MiB | `91d9cf86906f78e1` | HF `google/gemma-4-E4B-it`；HF 卡片标注 Apache-2.0 |
| Gemma | `gemma-4-12b.json.gz` | `gemma-4-12b` | 30.67 MiB | 5.14 MiB | `9788bdb6a021b317` | HF `google/gemma-4-12B-it`；HF 卡片标注 Apache-2.0 |
| Gemma | `gemma-4-26b-a4b+31b.json.gz` | `gemma-4-26b-a4b` / `gemma-4-31b` | 30.68 MiB | 5.15 MiB | `cc8d3a0ce36466cc` | HF `google/gemma-4-26B-A4B-it` 与 `google/gemma-4-31B-it` 共用此文件；HF 卡片标注 Apache-2.0 |
| Kimi | `kimi-dev-72b.json.gz` | `kimi-dev-72b` | 6.71 MiB | 1.83 MiB | `c0382117ea329cdf` | HF `moonshotai/Kimi-Dev-72B` 的 `tokenizer.json` |
| Kimi | `kimi-k3.json.gz` | `kimi-k3` / `kimi-k3.1-pro` | 18.69 MiB | 3.26 MiB | `b55c4532c501114d` | HF `Xenova/Kimi-K3-tokenizer` 的社区转换版（仓库 MIT）；底层为 `moonshotai/Kimi-K3` 的 `tiktoken.model`（Kimi K3 License）；`Kimi-K3.1-Pro` 官方 `tiktoken.model` 与 K3 SHA-256 相同，共用此转换文件（Kimi K3.1-Pro License） |
| MiniCPM | `minicpm5-15b+2b+1b.json.gz` | `minicpm5-15b` / `minicpm5-2b` / `minicpm5-1b` | 9.44 MiB | 1.89 MiB | `3e065a558a034185` | HF `openbmb/MiniCPM5-15B-A2.5B` / `MiniCPM5-2B` / `MiniCPM5-1B` 共用此文件；Apache-2.0 |
| MiniCPM | `minicpm-v-4.7-35b-a3b.json.gz` | `minicpm-v-4.7-35b-a3b` | 19.08 MiB | 3.59 MiB | `e4608c5d7b3f4f30` | HF `openbmb/MiniCPM-V-4.7-35B-A3B`；Apache-2.0 |
| MiniMax | `minimax-m3+m3.1-flash.json.gz` | `minimax-m3` / `minimax-m3.1-flash` | 9.28 MiB | 2.85 MiB | `bb1f1626cf01448f` | HF `MiniMaxAI/MiniMax-M3` / `MiniMax-M3.1-Flash` 共用此文件；MiniMax Community License |
| MiniMax | `minimax-m2.5.json.gz` | `minimax-m2.5` | 9.28 MiB | 2.85 MiB | `757622126525aeeb` | HF `MiniMaxAI/MiniMax-M2.5`；modified MIT |

注意：
- 首次勾选某个模型时才会加载；未缓存的词表下载期间，行右侧显示 `已下载/总量 (kB/S)`，按压缩后的下载大小计。完成后行右侧显示 `✓ 下载大小`（gzip 大小），鼠标悬停/标题同时给出“下载大小（解压后大小）”；`entryTitle` 中的原始大小仍是解压后的词表大小。解压后的原始字节缓存在 IndexedDB；刷新后若 IndexedDB 已有元数据，会直接显示 `✓` 且不会重新下载。模型条目即使共享文件也各自显示、各自勾选；下载其中一个后，其他共享 SHA 的模型会直接复用 IndexedDB 缓存，不会重复下载。
- 勾选状态缓存在 `localStorage` 的 `tkoc-tokenizers`，分组展开状态缓存在 `tkoc-tokenizer-groups`；本地新增的词表条目也会随缓存恢复。
- 上游模型/词表受各自许可证约束（例如 Gemma、Kimi 的模型许可证，以及 MiniMax 的社区许可）。本仓库只是把它们作为本地统计工具的输入格式示例；公开分发或商用前请自行核对上游许可。
- DeepSeek V4 的三个文件和 `qwen-4-35b-a3b` 来自用户提供的 `tokenizer.json.d`，不要修改源文件（仓库里只保留它们对应的 `.json.gz`）；`deepseek-v3` / `deepseek-v3.1` / `deepseek-r1` / `deepseek-v3.2` 取自 HF 官方仓库的 `tokenizer.json`。
- DeepSeek V3 / V3.1 / R1 / V3.2 的 vocab、merges 与 pre_tokenizer 相同，但 `added_tokens` 互不相同（V3.1 增加搜索标记，V3.1/R1 增加 `<think>`/`</think>`，V3.2 增加 `｜DSML｜` 与 `<dsml:`/`</dsml:`），所以分别保留四个文件，不能共用。
- 目录里的 `catalog.json` 是站点与 CLI 共用的清单；更新默认勾选或新增模型时同时更新清单与压缩文件。共享文件的模型各自有 `id/name`，`path` 可以相同；CLI 的模型别名会按 catalog 的 `path` 找到文件。
- MiniMax 提供方图标来自 Lobe Icons；MiniCPM 使用面壁智能（ModelBest）官网的 logo（240×240 PNG，来源与商标说明见 [web/src/assets/provider-logos/NOTICE.md](../web/src/assets/provider-logos/NOTICE.md)）。

## 从本地新增

- 选择器接受多选 `.json`（`accept=".json,application/json"`，仅为文件过滤提示，不校验内容）。
- 按文件名忽略 `tokenizer_config.json`、`config.json`、`generation_config.json`、`special_tokens_map.json`、`added_tokens.json`，并提示“已忽略 …；分词只需要 tokenizer.json”。其它选中的 JSON 文件都会尝试作为词表加入。
- 以文件字节的 SHA-256（拿不到哈希时用名称/大小/mtime）作为唯一键；同一内容再次添加只重新勾选，不重复。显示名取文件名去掉 `.json`（所以 `tokenizer.json` 显示为 `tokenizer`，重名追加 ` (2)` 等）。
- 新条目进入“本地”分组，默认勾选，并立即把字节和元数据写入 IndexedDB（`tokenizer-bytes` / `tokenizer-meta` 的 `local` 记录）。刷新后按添加时间恢复列表，勾选状态来自 `tkoc-tokenizers`；字节在需要时才从 IndexedDB 读取。
- 点 `×` 移除条目、删除勾选缓存，并删除 IndexedDB 里的字节和元数据。缓存丢失时加载会提示“本地词表的缓存已失效，请重新添加”。
- 添加时不做结构校验；无效 JSON/不支持的 `tokenizer.json` 会在计算初始化阶段被跳过并显示警告。界面文字中的“分词预设”即此处的 tokenizer。

## `tokenizer_config.json` 与计数口径

tkoc 只读取 `tokenizer.json`，与核心的 `encode(text, add_special_tokens=False).ids.len()` 基准一致；`tokenizer_config.json` 的 `chat_template`、`model_max_length`、padding/truncation、`add_bos_token`/`add_eos_token` 等不会被加载。DeepSeek 内置词表的 config 里 `add_bos_token`/`add_eos_token` 均为 false，且没有比 `tokenizer.json` 多的 `added_tokens_decoder`；Qwen 的 config 则有 16 个只在 config 里的 `added_tokens_decoder` 条目（如 `[BOS]`、`[EOS]`、`<|end_of_msg|>`、`<|media_begin|>`）。这些特殊字符串在输入中出现时，当前实现会按普通文本切分，与 `AutoTokenizer` 合并 config 的行为不同；对一般源码/自然语言计数影响通常很小，但这是已知口径差异。`kimi-k3`/`kimi-k3.1-pro` 的官方 tokenizer 仅提供 `tiktoken.model`，本仓库使用社区转换的 `tokenizer.json`，并与官方 `tiktoken.model` 的哈希/特殊 token 对照过。

## pre_tokenizer / BPE 兼容性

当前加载器支持的 BPE 子集包括：
- BPE；vocab；merges 字符串/数组；`ignore_merges`；`byte_fallback`；`unk_token`（可在 `model.vocab` 中，也可只在 `added_tokens` 中，例如 MiniCPM5）；`fuse_unk`；dropout 非空报错；prefix/suffix 非空报错。
- normalizer：null、空 Sequence、NFC、Replace（字符串 pattern → content）。
- pre_tokenizer：Sequence、Split（Regex 或 String；行为 Isolated / MergedWithPrevious / Removed；`invert` 可按 HF `Invert` 语义使用）、ByteLevel（`use_regex=false`、`add_prefix_space=false`）。
- added_tokens：raw 与 normalized 两遍匹配、longest match，以及 `lstrip`/`rstrip`/`single_word`。
- post_processor / decoder 忽略（不加 BOS/EOS）。

尚未支持：`Metaspace` pre_tokenizer（如 Mistral-7B-v0.3 需要）、`Split` 的 `MergedWithNext`/`Contiguous` 行为、`truncation`/`padding` 非空。遇到这些配置会明确报错，而不是给出可能错误的计数。`Split(invert=true, behavior=Removed)` 现在可正确处理 Phi-4、OLMo-2、MiniMax M2.5/M3/M3.1 这类“只保留正则命中片段”的分词器；`unk_token` 只存在于 `added_tokens` 的情况（MiniCPM5）也已修复。22 个唯一词表文件在 Rust golden 与 QA 中都和 Python `tokenizers 0.23.3` 逐项对拍。
