# tkoc v0.2 架构与设计

> 实现状态（2026-12-28）：第 0 节的暗色主题相关表述及第 6 节的若干界面条款已被后续迭代取代；当前行为见本文末 §8 与 README。核心 API/ABI/Worker 协议/CLI 章节仍然有效。

## 0. 决定

- **一份 wasm，两个宿主**：Rust 单 crate 编译到 `wasm32-wasip1`，同一个 `tkoc.wasm` 同时：
  - 作为 WASI command，由 `wasmer`/`wasmtime`/Node WASI 执行（`_start` 是 CLI）；
  - 导出 C ABI，由浏览器 Worker 直接调用（浏览器用最小 WASI import stubs，不调用 `_start`）。
- 核心（分词器、BPE、预分词、语言识别、二进制判定、计数）全部在 Rust/wasm 内；浏览器和 CLI 不各写一套计数逻辑。
- 前端：Svelte 5 + TypeScript + Vite，原生 CSS，不引入 UI 框架、外部 CDN；Source Sans 3 与两个 Font Awesome 单字形子集随站点打包。
- 视觉：布局按 `docs/images/draftv1.jpg` 手绘稿；样式实际移植自 Hexo NexT v5.1.4（iissnan，MIT；来源见 `web/src/styles/NEXT-NOTICE.md`），并按 `docs/images/style-reference.jpg` 取样校准：#eee 页面底、直角白卡 + `0 0 10px rgba(0,0,0,.05)` 淡投影、深色品牌块 #222、`.menu` 菜单行、`.tabs`/`.tab-pane`、`.note`、NexT 表格；Source Sans 3（随站点打包，SIL OFL）16px/2 正文；后续已实现自动/暗色/亮色主题切换（见 §8）。
- 本版**不做**：`code`/`split` 口径、按文件视图、JSON/CSV 下载、`--vcs git`、Web 端多线程配置 UI。Web 端只显示 cloc/markdown/HTML 三种输出格式 + Copy（cloc/markdown 为代码块，HTML 渲染表格）；暗色主题是后续新增（见 §8）；CLI 单线程（可用多个 wasmer 进程并行，不额外做）。

## 1. 目录与归属

```
Cargo.toml / Cargo.lock
src/main.rs                     CLI/WASI 入口；声明 mod tokenizer/lang/abi/cli
src/tokenizer/**               分词器核心（Agent A 独占）
src/lang.rs, src/lang_data.rs  语言识别（Agent B）
src/abi.rs                     浏览器 C ABI（Agent B）
src/cli/**                     WASI CLI（Agent B）
web/                           Svelte 前端（M4 前端 Agent 独占源码；不要动 web/public/tokenizers）
web/public/tokenizers/**       内置词表 gzip JSON + catalog.json（见 docs/tokenizers.md）
web/public/tkoc.wasm           构建产物（构建脚本从 core 拷贝）
tokenizers -> web/public/tokenizers   根目录符号链接，供 CLI 使用
docs/images/draftv1.jpg        手绘稿
docs/                          架构、词表说明、路线图与图片
tests/                         独立验收测试、fixtures、tokenizer 测试数据
tokenizer.json.d/              用户原始词表（不要改）
```

文件归属：Agent A 只写 `src/tokenizer/**`；Agent B 只写 `src/main.rs`、`src/lang.rs`、`src/lang_data.rs`、`src/abi.rs`、`src/cli/**`；前端只写 `web/**` 中除 `web/public/tokenizers/**` 外的内容；Lead 负责 Cargo.toml、构建脚本、集成、验收。不要改别人的文件，不要执行 `cargo add`/修改 Cargo.toml（依赖已备好，见 Cargo.toml）。不要用 BrowserOS/browserneo 做浏览器测试。

## 2. 分词器核心 (`src/tokenizer`)

公开 API（冻结）：

```rust
pub struct Info { pub name: String, pub sha256: String, pub vocab_size: usize, pub merge_count: usize, pub added_tokens: usize }
pub struct Tokenizer { /* ... */ }
pub fn load(name: &str, data: &[u8]) -> Result<Tokenizer, String>;
impl Tokenizer {
    pub fn count(&self, data: &[u8]) -> usize; // whole-file, no BOS/EOS
    pub fn info(&self) -> Info;
}
```

语义：对有效 UTF-8 的原文，`count` 必须等于 Python `tokenizers 0.23.3` 的 `len(Tokenizer.from_file(...).encode(text, add_special_tokens=False).ids)`。无效 UTF-8 用 lossy 解码且不 panic。`count` 接收完整原文（不能按行分段）。

必须支持本仓库 22 个唯一词表文件（`web/public/tokenizers/*.json.gz`，`catalog.json` 中有 36 个模型条目，解压后与 `tokenizer.json` 相同；完整清单、大小和来源见 `docs/tokenizers.md`）。代表性结构：
- `deepseek-v4-*` / `qwen-4-35b-a3b` / `qwen3-*`：BPE + ByteLevel 预分词（Sequence / Split Regex Isolated / ByteLevel），added_tokens，`ignore_merges`（Qwen），两种 merges 格式；有的还带 `norm`/特殊 token。
- `kimi-dev-72b`：BPE + ByteLevel + Split Regex + **normalizer NFC**。
- `gemma-3-1b-it`：BPE + **normalizer Replace(" "→"▁")** + **pre_tokenizer Split(String " ", behavior=MergedWithPrevious)** + byte_fallback，262k vocab / 514k merges / 6415 added_tokens。
- `gemma-4-*`：BPE + ByteLevel，262k vocab / 514k merges；`qwen3.5+qwen3.6`、`minicpm*`、`minimax-m3+m3.1-flash`、`minimax-m2.5` 等使用 Split Regex `Removed` + `invert=true`（只保留正则命中片段）。
- `minicpm5-15b`（与 2B/1B 共用文件）的 `unk_token` `<unk>` 只在 `added_tokens` 中，不在 `model.vocab`，加载器需要从 added_tokens 解析。

通用支持列表（从 v1 Go 实现移植）：
- model.type=BPE；vocab；merges 字符串/数组；`ignore_merges`；`byte_fallback`；`unk_token`；`fuse_unk`；dropout 非空报错；prefix/suffix 非空报错。
- normalizer：null、空 Sequence、Sequence；阶段支持 NFC、Replace（字符串 pattern → content）。其他报错。
- pre_tokenizer：Sequence、Split（Regex 或 String；行为 Isolated / MergedWithPrevious / Removed；invert 可按 HF `Invert` 语义使用；其他行为报错）、ByteLevel（use_regex=false, add_prefix_space=false）。尚未支持 `Metaspace`。
- added_tokens：raw 与 normalized 两遍匹配（先对原文本用非 normalized 规则，再对剩余片段规范化后用 normalized 规则）；longest match；lstrip/rstrip/single_word。
- post_processor / decoder 忽略（不加 BOS/EOS）。truncation/padding 非空可报错（内置词表均为 null）。
- 内置词表文件大小见 catalog（解压后最大约 31.8 MiB）；加载必须能处理最大词表；缓存每个预分词片段的 BPE 结果。实际性能目标：桌面原生单线程 ≥ 15 MB/s（尽力）；不设硬性门槛，但需报告实测。

测试：
- 用 Python oracle 生成至少覆盖：Go/JS/Python/Markdown 片段、中文、emoji、CRLF、空文本、长字符串、特殊 added token 完整/部分、Gemma 的空格/▁/byte fallback、Kimi 的 NFC 组合字符；22 个唯一词表文件每个当前 71 条样本，写入 golden JSON（测试不依赖 Python）。
- 单元测试放模块内（crate 是 bin，无 lib target）；可以用 `include_str!("...")` 读取 `tests/tokenizer-data`。
- `cargo test` 必须通过（只跑 tokenizer 测试时可用 `cargo test tokenizer::` 之类的过滤）。

v1 Go 参考实现位于 `/tmp/tkoc-v1-backup/internal/tokenizer`，可用于移植算法；不要直接依赖 v1 的代码编译。

## 3. WASM 双模式契约

构建：`cargo build --release --target wasm32-wasip1` → `target/wasm32-wasip1/release/tkoc.wasm`。
已验证：Rust 的 wasip1 bin 可以同时导出 `_start` 和自定义 `#[no_mangle] pub extern "C"` 函数（叶子函数导出会被保留）；浏览器直接实例化并调用导出的函数，不调用 `_start`。

### 3.1 浏览器 ABI（`src/abi.rs`，由 Agent B 实现）

所有字符串都是 UTF-8 字节；输出为 UTF-8 JSON，写入一个静态输出缓冲区。

```c
// 分配/释放宿主写入用的内存。ptr 是 wasm 线性内存中的地址。
fn tkoc_alloc(size: u32) -> u32;
fn tkoc_free(ptr: u32, size: u32);

// 解析并设置当前 tokenizer。mode 仅接受 "all"（其他值返回错误 JSON）。
// name 为显示名，可为空；重复调用替换当前 tokenizer。
fn tkoc_init(name_ptr: u32, name_len: u32, tok_ptr: u32, tok_len: u32, mode_ptr: u32, mode_len: u32) -> i32;

// 统计一个文件；需要先 init。
fn tkoc_count_file(path_ptr: u32, path_len: u32, data_ptr: u32, data_len: u32) -> i32;

// 不需要 init：path + head（head 可为 0 长度）→ 语言名（未知为 "Other"）。
fn tkoc_language(path_ptr: u32, path_len: u32, head_ptr: u32, head_len: u32) -> i32;

// 上一次调用的输出（指针/长度）；在下一次调用前有效。
fn tkoc_out_ptr() -> u32;
fn tkoc_out_len() -> u32;
```

- 返回值：0 = 成功，1 = 失败；两种情况下输出缓冲区都是 JSON。所有导出函数对坏输入/指针不 panic（panic=abort 下尤其重要）。
- `tkoc_alloc(0)` 可返回非空哨兵或 0；JS 侧对 0 长度直接传 0 即可。分配与释放须配套。
- JSON 形状：
  - init 成功 `{"ok":true,"info":{"name":"...","sha256":"...","vocabSize":128000,"mergeCount":127741,"addedTokens":1283}}`
  - 失败 `{"ok":false,"error":"..."}`
  - count 成功 `{"ok":true,"result":{"path":"src/main.go","language":"Go","bytes":160,"tokens":42}}`；二进制文件 `binary:true, language:"", tokens:0`（binary 为 true 时才出现该字段）
  - language 成功 `{"ok":true,"language":"Go"}`
- `Info` 的 sha256 为解压后 `tokenizer.json` 原始字节的 SHA-256 hex；count 内部用 `tkoc/internal` 同款逻辑（语言、二进制判定前 8192 字节出现 NUL、tokens）。Path 原样返回。
- 实现注意：`std::sync::Mutex`/`OnceLock` 管理状态；导出函数不可使用 `println!`（避免触发 WASI 调用）；`#[no_mangle]` 在 Rust 2021 下用 `#[no_mangle]` 即可，若用 Rust 2024 需 `#[unsafe(no_mangle)]`（当前 edition 2021）。

### 3.2 WASI 环境

模块会 import `wasi_snapshot_preview1` 的函数（std 的 args/fs/random 等）；CLI 的远程 tokenizer 下载还会 import `wasix_32v1` 的 `sock_open`、`sock_connect`、`resolve`（由 wasmer `--net` 提供）以及 `poll_oneoff`。浏览器端在实例化时为两个命名空间都提供 stubs（wasix 桩返回 ENOSYS）；调用 ABI 时除了 `random_get` 可能被 HashMap 用到外，不应触发其他 WASI 调用（但 stubs 必须齐全）。

浏览器 Worker 建议在实例化前用 `WebAssembly.Module.imports(mod)` 动态列出 import，为每个缺失的 WASI 函数生成 stub：
- `random_get(buf, len)`：用 `crypto.getRandomValues` 填内存；
- `proc_exit`：抛错；
- 其余：返回 errno（如 52/ENOSYS 或 8/EBADF），返回 0 也可以，因为不会被调用；
- 提供 `wasi_snapshot_preview1` 和 `wasix_32v1` 两个命名空间。

## 4. Worker 协议（前端实现）

与 v1 保持相近，浏览器主线程与 classic/module Worker 都可以，只要满足：
- 启动后 post `{type:"ready"}`（wasm 实例化完成，WASI stubs 已提供）。
- 主→Worker：`{type:"init", name:string, bytes:ArrayBuffer, mode:"all"}`；`{type:"count", id:number, path:string, bytes:ArrayBuffer}`。
- Worker→主：`{type:"inited", ok:boolean, info?:{...}, error?:string}`；`{type:"counted", id:number, ok:boolean, result?:{path,language,bytes,tokens,binary?}, error?:string}`；`{type:"fatal", error:string}`。
- Worker 串行处理 init/count；`ok:false` 后保持存活；init 可重复调用（切换 tokenizer）。
- ABI 的调用细节：每条消息用 `tkoc_alloc` 分配、写入内存、调用导出函数、读取 `tkoc_out_ptr/len`、`JSON.parse` 并释放；每次分配后重新取 `memory.buffer`（可能 grow）。init 的 bytes 在消息中不要 transfer（主线程还要给其他 worker/缓存复用）；count 可 transfer。
- 前端 Worker 可在 `web/src/worker.ts` 中使用 `new Worker(new URL("./worker.ts", import.meta.url), {type:"module"})`，由 Vite 打包。

## 5. CLI（`src/cli/**` + `main.rs`）

WASI command，同样也是浏览器加载的那个 wasm。示例（实测 wasmer 6.1.0）：

```sh
wasmer run --mapdir /work:. --mapdir /tokenizers:web/public/tokenizers tkoc.wasm -- \
  --tokenizer deepseek-v4.1-flash --format cloc /work/src
```

wasmer 6.1 要点：guest 的 cwd 恒为 `/`，`--dir .` / `--mapdir /:.` 读嵌套目录不可靠，所以用 `/work` 映射源目录，路径写 guest 绝对路径。别名 `--tokenizer <name>` 先在 guest 的 `./tokenizers/<name>.json.gz`（兼容旧 `<name>.json`）查找，找不到再按名字从站点下载（`--net`）；也可以传真实路径或 URL。wasmer 6.1/7.6 实测不支持直接运行远程 `.wasm` URL，但支持远程 `.webc` 包，因此网页命令改用 WebC。

已实现选项：
- 输入：`<PATH>...`、`--list-file <file>`（`-` 读 stdin；相对路径从 guest cwd 解析；接受 UTF-8 BOM 与 CRLF，空行/`#` 注释跳过）、`--vcs=git|auto`（`--files-from` 同义）、`--include-submodules`。
- tokenizer：`-t/--tokenizer <NAME|PATH|URL|interactive>` 可重复必填；报告列名取文件名去掉 `.json.gz`/`.json`，重名加 `#2`/`#3`。本地路径和 `./tokenizers/<name>.json.gz`（兼容旧 `.json`）优先；共享文件的模型（如 `gemma-4-31b`、`kimi-k3.1-pro`）通过本地 `./tokenizers/catalog.json` 或站点 catalog（缓存）的 `path` 解析到同一文件；仍找不到时按 `<name>.json.gz` 从站点下载（默认 `https://tkoc.pluv27.top`，`TKOC_SITE` 可覆盖；可直接给 URL）。`interactive` 会拉取站点 `tokenizers/catalog.json`，把候选模型写到 stderr（共享文件的模型也各自列出），并从 stdin 读一行编号/名字（回车用默认勾选），随后按需下载；需要终端或管道输入。下载在 wasm 内用 WASIX 套接字 + rustls 完成，需要 `wasmer run --net`；HTTP 按 `Content-Length` 在正文结束后停止，不依赖 TLS close_notify（Vercel 会不发 close_notify 直接关闭连接）；浏览器端给 `wasix_32v1` 提供 ENOSYS 桩，不走网络。
- 过滤：`--exclude`/`--exclude-dir`（逗号分隔、可重复、按目录名任意深度）、`--exclude-ext`、`--include-ext`、`--exclude-lang`、`--include-lang`、`--exclude-list-file`（字面路径，非正则；`-` 读 stdin；接受 BOM/CRLF）、`--no-gitignore`、`--include-git`、`--max-file-size=<MB>`（默认 32；仅 CLI；0=不限制；显式文件也受限）。语言名与扩展名大小写不敏感；exclude 优先于 include。
- 输出：`--format cloc|markdown|html|csv|json`（`--md`/`--json`/`--csv` 别名，多者取最后一个）、`--by-file`、`--by-file-by-lang`（cloc/markdown/html 先文件表后语言表；CSV 两个块；JSON 为 `by_file` + `by_lang`；与 `--by-file` 同给时前者优先）、`--out`/`--report-file <file>`（单报告；警告/错误仍走 stderr）、`--quiet`（不抑制致命错误）、`--hide-rate`（空操作，输出本来不含耗时/速率）、`--version`（`tkoc v 0.2.0`）、`-h/--help`。
- **MCP 模式（`--mcp`）**：必须作为唯一参数；在 stdin/stdout 上运行逐行 JSON-RPC 的 MCP 服务器，同时支持旧版 `initialize`（≤2025-11-25）与 2026-07-28 的 `server/discover` + 每请求 `_meta` 流程。工具为 `count_tokens`（文件/目录；省略 `paths` 时默认 `/cwd`，复用现有报告渲染与过滤）、`count_text`（文本片段）和 `list_tokenizers`（站点 catalog）。stdout 只写 MCP 消息，日志与 tokenizer 下载进度写 stderr；已加载 tokenizer 在进程内按请求集合缓存；远程获取 catalog/tokenizer 需要 `--net`。
- help 按 cloc `long_usage` 风格分组（Input/Filter/Output/Other Options + MCP mode + Scanning rules/Version control/Exit status/Differences from cloc/Examples），描述列第 31 列、≤80 列；无参数/参数错误：stderr 输出 `tkoc: <error>` + `brief_usage`，退出 2，stdout 为空；运行错误退出 1，stdout 为空。`--show-lang[=<lang>]`、`--show-ext[=<ext>]` 直接打印语言/扩展名表（不需要 tokenizer/path，exit 0；只支持内联 `=` 过滤，过滤不是正则）。
- 默认与 Web 对齐：跳过 `.git`（目录以及 worktree/submodule 的 `.git` gitfile；`--include-git` 才计入）；遵循扫描树的 `.gitignore`（`ignore` crate：`hidden(false)`, `parents(false)`, `ignore(false)`, `git_global(false)`, `git_exclude(false)`, `git_ignore(flag)`, `require_git(false)`；`.git` 用 filter_entry 排除）。隐藏文件计入；>`--max-file-size`（默认 32 MiB）、二进制（前 8192 字节含 NUL）、读取失败计入 ignored；目录遍历稳定顺序（按路径排序）。
- 输出内容：文件/ignored 汇总、每个 tokenizer 的 token 合计、按语言行（Language / files / tokens(<name>)... / SUM）。cloc 为等宽表格（无 ANSI），markdown 为管道表，html 为可直接嵌入的 `<table>`，csv 按 RFC 4180 引号转义，json 为 `header` + 语言对象 + `SUM`（`--by-file` 时为 `files` 对象）；`--by-file` 列 `File | Language | tokens(...)`，按路径字典序。语言按首个 tokenizer 的 token 总数降序、再按语言名排序。
- `--vcs=git`：**在 wasm 内读取 `.git/index`，不启动宿主 git**（WASI preview1 无进程创建；浏览器/CLI 保持同一组 import）。支持 v2/v3/v4 index、sha1/sha256 仓库、`.git` 文件（worktree/子模块）、向上查找 worktree root、index 起点受限路径；tracked 即使匹配 `.gitignore` 也统计，untracked 不统计，已删除的 tracked 跳过，unmerged 同路径只计一次，非 UTF-8 index 路径 warning 跳过；子模块默认跳过、`--include-submodules` 递归读取已初始化子模块 index；split/sparse index 明确报错。`--vcs=auto` 在每个输入路径向上找 `.git`，找不到 warning 并退回普通扫描。`--vcs=<其他>` 参数错误退出 2（只内建 git/auto）。
- 单线程（WASI preview1 无线程）。

未实现（help 的 Differences from cloc 有列）：`--yaml`/`--xml`/`--sql`、多报告同时输出、`--diff`/`--count-and-diff`/`--git`/`--git-diff-*`、`--config`、语言定义选项、`--match-*`/`--not-match-*`/内容过滤、`--unicode`、`--processes`、`--follow-links`、svn、任意 `--vcs` 命令；统计模式下 tkoc 始终要求至少一个输入或 `--list-file`（`--mcp` 是例外；cloc 的 `--vcs` 无路径时用当前目录）。默认只跳过 `.git`，不强制跳过 `.bzr/.cvs/.hg/.svn/.snapshot/.config/.venv`。

## 6. 前端（M4 Frontend Agent）

> 本节是原始前端任务书，部分条款已被后续迭代取代（主题、移动端布局、默认勾选、多根模式、页脚、帮助图标等）；最终实现见 §8 与 README。

手绘稿：`docs/images/draftv1.jpg`（请先自己读图）。已确认的页面文字（必须按此实现）：
- 左侧栏顶部：深色品牌块显示 `tkoc` 与同字号副标题 `文件 token 用量统计`，右侧有主题按钮（自动/暗色/亮色）；桌面为两个小链接 `选择文件` / `选择目录`，手机为两个等宽大按钮；`开始计算`；`在命令行使用：` 右侧有问号帮助，旁边是 `Copy` 内联的命令代码块。点击开始后按钮原地变进度条，再点是中止。
- 左侧分词预设：标题 `分词预设`；`DeepSeek` 展开（`deepseek-v4-flash` ☐、`v4-pro` ☐、`v4.1-flash` ☑；实际显示完整名字），`Qwen`、`Gemma`、`Kimi`、`MiniCPM`、`MiniMax` 初始折叠；底部 `从本地新增`；手机端标题可折叠并显示已选数量。
- 右侧主区上方工具栏：`cloc` / `markdown` / `HTML` 三个标签（按钮高 28px）+ 右侧 `Copy`（不显示“风格”二字）；右上角为 GitHub 三角角标（无文字）。
- 主区中部：结果输出区（大面积）。
- 主区下部：左边文件树（☑ root → build → android…）；右边面板：☑ `排除 .git`、☑ `.gitignore`、标题 `编程语言` + 语言复选列表（Dart、Golang、Cpp…为示例）。
- 页脚：只保留一行 `[GitHub 图标] github.com/pluvium27/tkoc` 与 `licensed under MITNC-1.0` 同行（只有 `MITNC-1.0` 链接到 `/LICENSE`）；右上角保留 GitHub 三角角标。
- 草图上的红笔数字/点阵是绘图辅助，不是 UI 内容；3:4 参考尺寸不必照搬，但请保持左右分栏、上下分区和相对位置关系。

动效：少量、短促（约 120–240ms）、克制的状态过渡（结果出现、cloc/markdown/HTML 切换、分词器组展开、拖放 overlay、右键菜单、Copy 反馈、进度条），不做弹跳/旋转整页/密集 stagger；全局 `prefers-reduced-motion` 关闭动画。

样式（实现参考）：`web/src/styles/next.css` 是 NexT v5.1.4 的样式移植层（变量、排版、`.container`/`.main-inner`/`.header-inner`/`.sidebar-inner`/`.content-wrap`、`.headband`/`.site-meta`/`.brand`/`.menu`、`.btn`/`.btn-quiet`、`.tabs`/`.tab-pane`、`.note`、表格、代码块、`.footer`，GitHub 角标的 octocat 与挥手动画来自 tholman/github-corners）；`app.css` 只放 tkoc 布局与专有部件（开始/进度按钮、命令行块、分词器列表、文件树、筛选、GitHub 三角角标）。数值按 `docs/images/style-reference.jpg` 取样：页面底 #eee、直角卡片、淡投影、深色品牌块 #222、标题 22px、正文 16px/2、菜单 14px/hover #f5f5f5、Source Sans 3（`web/src/assets/fonts.css`，`font-weight: 200 900`）回退到系统中文字体；链接 #555 带下划线；`开始计算` 用 NexT `.btn` 实心，Copy 用 Pisces `.btn-quiet` 白底 2px 描边；结果 cloc 与 markdown 都是 13px 等宽 pre 代码块（#f7f7f7 底，显示 markdown 源码），只有 HTML 为 NexT 渲染表格。不要 2010 年代那种粗边框/渐变按钮/纯白蓝链接堆砌，也不要大标题 hero、现代暗色主题、外部字体或 CDN。响应式三态只按 CSS 视口宽度：宽松 ≥1200px；紧凑 768–1199px（两栏合并面板）；移动/手机 ≤767px（左列叠到主区上方并启用手机布局）；不使用高宽比条件。可访问性：label、focus 可见、aria-live。

交互/功能：
1. 内置分词器目录：启动时 `fetch` `tokenizers/catalog.json`（Vite 静态目录 `web/public` 下；注意 base 路径）。模型文件路径在 catalog 的 `path` 字段（例如 `tokenizers/deepseek-v4-flash.json.gz`）；不同模型可以共享 `path`，但各自是独立条目。首次勾选/需要时 lazy fetch；`Content-Encoding: gzip` 响应已由 fetch 自动解压，否则 `.gz` 用 `DecompressionStream` 解压，按解压后 JSON 的 sha256 缓存原始 bytes 到 IndexedDB。下载进度和完成后的 `✓` 按压缩后的 `downloadSize` 显示（服务端自动解压时按 `size`/`downloadSize` 比例换算，否则使用传输字节）；`size` 是解压后大小，标题/tooltip 同时展示两者。初始勾选按 catalog 的 `defaultChecked`。折叠组展开后才显示模型。加载中/失败要有状态提示。
2. 从本地新增：文件选择 `tokenizer.json`，可多选；名字用目录名/文件名（可允许重命名，非必须）；加入列表并参与勾选；可缓存到 IndexedDB（非硬性）。本地词表与内置词表都通过同一个 worker init 流程。
3. 选择文件/目录与多根：`选择文件` / `选择目录` 在同一行。目录用 `showDirectoryPicker`（Chromium，递归句柄）优先，否则回退 `webkitdirectory` input；文件多选走 file input。支持把文件/目录**拖入页面**（`DataTransferItem.webkitGetAsEntry()` 递归，回退 `DataTransfer.files`；上限 10000 文件/深度 32）。每次添加都追加为新的根（同名根显示为 `name (2)`，`originalName` 保留原名）；无路径文件统一进入共享的 `未归类` 根（`rootKind` 为 `files`，多次添加合并、重名显示 ` (2)`）；目录根用目录名（`webkitdirectory` 按顶层目录分组）。文件树顶层显示多个根，根也有三态复选框/折叠。File System Access 句柄每次语言检测/计数重新 `getFile()`，内容变更自动生效；目录结构是选择时的快照；语言分类按节点缓存（内容改变语言需重新选）。`count.ts` 的 outcomes 以唯一 `node.id` 为 key（不能用相对 path，多根可能同 path）。
4. 文件树：目录/文件复选框，支持三态（选中/部分/未选）；取消整棵子树则不读取其中文件。文件树可以按目录折叠展示；文件很多时不要一次渲染几千个 DOM 节点。树中列表的勾选状态是“参与统计”的集合。根/目录/文件任意一行右键有自定义菜单「删除」（仅从列表移除，不操作磁盘；目录/根移除整棵子树；点击空白/Escape/滚动/再次右键关闭；菜单 clamp 在视口内）。`.gitignore` 按根分别解析/匹配，统计跨根聚合。
5. 右侧筛选：`排除 .git`（默认勾选，跳过 .git 目录）；`.gitignore`（默认勾选，读取所选目录中的 .gitignore 文件并应用常见 gitignore 语义：`#` 注释、空行、取反 `!`、尾 `/` 目录、`**`、`*`、`?`、`[...]`、嵌套 .gitignore 以各自所在目录为基准、最后匹配优先；不调用 git）。`编程语言`：显示选中文件中实际出现的语言（用 ABI `tkoc_language` 在主线程 wasm 实例或 worker 里检测，避免与 core 语言表漂移），默认全选；取消则从统计中排除该语言文件。语言检测的 head 只需前 1KB，无扩展名/特殊文件名时读取。`多根模式`（描述 `保留多次选择的文件或目录`，默认关闭即单根）：单根时新选择会清空旧根；勾选后新选择累加；取消勾选立即只保留最近一次选择产生的根（`lastSelection`）。旧根不会被保留为“未计入”，`stats`、语言检测与计数始终覆盖当前所有根。
6. 开始计算：至少选了一个 tokenizer 且选中了至少一个文件；点击后按钮变成进度条（同宽/同高），显示当前 tokenizer、已完成/总文件、tokens/速率（可选），点击进度条取消（terminate workers，恢复 UI）。完成后恢复为按钮并可重新开始。
7. 计算：Worker 池默认 `min(4, max(1, hardwareConcurrency - 1))`（可以不暴露配置）；复用 workers；按 tokenizer 顺序 init，再按文件分发 count；主线程每轮重新读取文件（不长期持有全部文件内容）；文件 >32 MiB 跳过并计入 ignored；二进制由 core 返回 binary:true，不计入语言，计入 ignored。单个 tokenizer init 失败时跳过该 tokenizer 并提示；不要静默失败。
8. 结果：显示文件摘要（N text files / M files ignored，含 binary/超限/失败）与按语言汇总表：列 `Language | files | tokens(<name>)...`，`SUM` 行；数字右对齐/等宽；多 tokenizer 横向可滚动。语言按第一个 tokenizer 的 tokens 降序（或稳定排序）。格式切换：cloc 与 markdown 都以等宽代码块展示源文本（cloc 包含摘要行与对齐表格；markdown 为 pipe 表格源码）；只有 HTML 渲染成表格。`Copy` 复制当前格式的文本/源码（markdown 源码、HTML 源码、cloc 文本），给“已复制”反馈。当前格式默认 cloc。结果区在计算期间可显示空/加载状态；格式切换和 Copy 在无结果时禁用/隐藏。
9. CLI 命令块：命令在运行时由配置模块（`web/src/lib/config.ts`）生成；网页用 `window.location.origin` 取当前站点，`just build` 生成的 WebC 由 Vite 加上内容哈希，输出一行 `wasmer run --net --env TKOC_SITE=<origin> --volume .:/cwd <origin>/assets/tkoc-<hash>.webc -- --tokenizer interactive /cwd`（Wasmer 7 的 `--volume .:/cwd` 把宿主当前目录挂到 guest `/cwd`，默认统计当前目录；WASI preview1 的初始 cwd 是 `/`，`--cwd` 不支持 preview1，直接传 `.` 会扫 guest 根目录；wasmer 6.1/7.6 实测不支持远程 `.wasm` URL，但支持远程 `.webc`；WebC 文件名带内容哈希，避开 wasmer 按 URL 缓存导致的旧包复用）。因为 CLI 进程看不到 `window.location`，网页必须用 `--env TKOC_SITE=` 把站点传给 wasm，后者再从同一站点拉取 catalog 与词表并询问用户（wasm 内 WASIX + rustls，浏览器端走 JS fetch）。wasm 仍保留内置默认回退站点；显式 tokenizer 名/路径/URL 仍可用。静态构建因此可以部署在任意域名（Vercel、IGA Pages 等）而不需要改代码。Copy 按钮复制整行命令；按钮交互参考 NexT 的代码块复制按钮（悬停显示剪贴板图标、复制后变对勾；NexT v7 为 AGPL，仅参考交互，未复制源码，见 `web/src/styles/NEXT-NOTICE.md`）。
10. GitHub 斜角：链接放配置模块（当前 `https://github.com/pluvium27/tkoc`）。页脚原样。提供方 logo：分组标题用各提供方真实 logo（DeepSeek/Qwen/Gemma/Kimi/MiniMax；Gemma 用 Google 的 G；DeepSeek/Qwen/Gemma/Kimi/MiniMax 来自 Lobe Icons MIT；MiniCPM 使用面壁智能 / ModelBest 官网的 PNG logo；`web/src/assets/provider-logos/NOTICE.md`），统一放进固定 28px 槽位（本地/未知组的文字 badge 共用此槽，组名左边缘一致），按光学高度与视觉中心逐个微调（DeepSeek 鲸鱼略放大、Qwen/Google G 略收、Kimi 的 K 主体居中且蓝点留出边距、MiniMax 留出内边距），不追究外接框完全相等；本地/未知组用文字 badge 兜底。

接口：ABI 见第 3.1 节，Worker 协议见第 4 节。内置词表目录与文件已存在：`web/public/tokenizers/catalog.json` 和 `*.json.gz`；**不要修改或删除**。目录结构（model 字段）：`providers[].id/name/defaultExpanded/models[].id/name/path/size/downloadSize/sha256/defaultChecked`；不同模型可以共享同一个 `path`（当前 36 个模型条目共用 22 个文件）。

技术：在 `web/` 下创建 Svelte 5 + TS + Vite 项目，`pnpm install`、`pnpm build` 必须通过；`web/public` 是 Vite publicDir（不要动其中的 tokenizers）。不要引入 UI 框架、外部字体、外部 CDN；不要使用 BrowserOS（用户测试/Lead 后续验收）。允许自己写小型 TS 测试/构建检查，但不要花时间在 BrowserOS 上。

## 7. 验证与交付

- Lead：`cargo test`；`cargo build --release --target wasm32-wasip1`；Node WASI/ wasmer CLI 跑样例并与 Python oracle 对拍；`pnpm build`；静默的浏览器回归（可选，不用 BrowserOS）。
- 浏览器与 CLI 使用同一个 wasm 文件（比较 SHA-256）；CLI 的计数必须与 Python tokenizers 对拍一致。
- 构建脚本/README 由 Lead 完成；Agent 不改 Cargo.toml、不要改 tokenizers。

## 8. 实现现状（2026-12-28 更新）

- **主题**：品牌条内加入主题按钮，按“自动 → 暗色 → 亮色”循环；选择保存在 `localStorage` 的 `tkoc-theme`，自动模式跟随系统 `prefers-color-scheme`。暗色主题覆盖页面/卡片/表格/代码块/按钮/菜单/右键菜单/拖放层；提供方图标在暗色下为纯白。
- **品牌与响应式**：品牌条固定 58.8px 高，`tkoc` 与 `文件 token 用量统计` 同为 16px；桌面上下居中、手机同一行左对齐，主题按钮固定在右侧。手机端“选择文件/选择目录”为等宽大按钮（与“开始计算”左右对齐）；“分词预设”整张卡片可通过标题折叠/展开，折叠时标题显示“已选 N”。
- **页脚**：只保留一行 `[GitHub 图标] github.com/pluvium27/tkoc` 与 `licensed under MITNC-1.0`（只有 `MITNC-1.0` 是链接，中间无分隔点）；版权/署名行已删除。GitHub 图标使用 Font Awesome brands 单字形子集。
- **GitHub 角标**：保留右上角 GitHub 角标，改为 NexT 常见的 tholman/github-corners 标准三角形 octocat（80px，无文字丝带，保留挥手动画；暗色主题反转颜色；≤1199px 隐藏）。
- **帮助**：`在命令行使用：` 右侧是 24px 圆形问号按钮；hover / 键盘聚焦 / 手机点按显示“您需要先安装 wasmer”，其中 `wasmer` 链接到官方安装页；Esc、点空白或再次点按关闭。
- **Agent prompt**：`在命令行使用` 代码块下方有“在 AI Agent 中使用”折叠标题（默认折叠，点击标题展开 prompt 文本块）及标题旁内联的“复制 prompt”按钮；prompt 内的站点地址在浏览器中替换为当前 `window.location.origin`，文本由 `agentPromptFor()` 生成。
- **分词预设**：界面用户可见文案统一为“分词预设”（内部变量/类型仍叫 tokenizer）。标题右侧有“全部展开 / 全部折叠”按钮（未搜索时覆盖所有 provider 分组与本地分组；搜索时作用于当前匹配的分组；手机端整卡折叠时会同时展开卡片）和“清空选中”按钮（取消勾选所有内置/本地条目并持久化空选择；无选中或计算中不可用）。`catalog.json` 默认只勾选 `deepseek-v4.1-flash`；DeepSeek 分组按版本从新到旧排列。面板顶部支持按模型名搜索（搜索时匹配分组临时展开，搜索中的折叠不写入缓存）；勾选状态缓存于 `tkoc-tokenizers`，分组展开状态缓存于 `tkoc-tokenizer-groups`。模型条目按模型分开显示（共享 tokenizer 的模型也各自一条）；未缓存词表下载时行右侧显示 `已下载/总量 (kB/S)`，完成后显示 `✓ 下载大小`（gzip 文件大小）；标题/tooltip 同时给出下载后与解压后大小（服务端自动解压时进度按压缩大小换算）。IndexedDB 已有元数据时刷新后直接显示 `✓`。
- **本地新增**：选择器接受 `.json`，忽略 tokenizer_config/config/generation_config/special_tokens_map/added_tokens；其它 JSON 按 SHA-256 去重并缓存；当前添加阶段不做结构校验，错误在计算初始化时以警告跳过。刷新后恢复本地列表与勾选状态。
- **进度反馈**：百分比按已完成文件数推进；运行按钮全程有流动光带，提示行每 100ms 刷新已用时间。单文件内部的真实进度需要核心增量计数接口，暂未实现。
- **偏好/过滤**：多根模式默认关闭（默认单根，缓存键 `tkoc-multi-root`）；`排除 .git`、`.gitignore`、语言勾选仍不持久化。cloc/markdown/HTML 标签在没有结果时也可切换（Copy 仍禁用）。
- **空态**：文案 `选择待统计文件或目录，或将它们拖至此处`，整块可点击打开文件选择，只有“文件或目录”带下划线；padding 桌面 40px、手机 24px；结果面板 padding 0，代码结果内容 padding 16px。
- **字体**：`tkoc-help.woff2`（U+F059）与 `tkoc-github.woff2`（U+F09B）是 Font Awesome Free 7.3.1 的单字形子集，由 `scripts/subset-icon-fonts.sh`（`just icons`）生成；完整 Font Awesome CSS/字体不进入构建。许可证见 `web/src/assets/fonts/NOTICE.md`。
- **页面高度与布局**：标签按钮高度 28px（工具栏 35px）；主内容卡片底部 padding 12px。右侧卡片高度与左栏（品牌条 + 分词预设）对齐：内容不足时由左栏高度撑高，内容更高时随内容增长；"文件 + 筛选"区贴卡片底部，结果面板填充标签栏和文件区之间的剩余高度，长内容不再用固定最低高度。cloc/markdown 的代码背景直接铺在结果面板上，不再在面板内套灰色小框。`.container` 为 100vh 纵向 flex，主内容行不再拉伸到整个视口，页脚用 `margin-top: auto` 贴视口底部（卡片较矮时下方留空）。**紧凑模式（768–1199px，仍为两栏）**：品牌/分词预设卡片与主内容卡片去掉 12px 间距，合成一块共享圆角/外阴影的白底面板（header 与分词、左栏与主区之间保留细分隔线），页面外部间距（含顶部）归零，面板贴视口顶部与左右边缘；各板块原有内边距保留。
