# tkoc

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-red.svg)](https://github.com/the-shop/mitnc/blob/v1.1/versions/MITNC-1.0/LICENSE)

> 统计源代码中的 LLM 词元数。一份 wasm，同时跑在浏览器和 CLI。

tkoc v0.2 是重写版：核心用 Rust 编写、编译为 `wasm32-wasip1`。**同一个 `tkoc.wasm`** 既是可直接由 wasmer 执行的 WASI CLI，又导出 C ABI 供浏览器 Worker 调用。浏览器端只负责读文件、调度 Worker 和展示结果；分词、BPE、语言识别与二进制判断都在 wasm 里，因此网页与 CLI 的计数天然一致。

![tkoc 界面](docs/images/screenshot-v2.png)

## 快速开始

### 网页版

需要：Rust（含 `wasm32-wasip1` target）、Node.js 20+、pnpm、[just](https://github.com/casey/just)。只有重新生成图标字体时才需要 Python 3 和 `pyftsubset`（fonttools + brotli）。

```sh
just dev          # 构建 wasm 并启动 Vite 开发服务器
# 打开终端提示的 http://127.0.0.1:5173
```

首次使用：
1. 用同一行的 `选择文件` / `选择目录` 选择文件或目录，或直接把文件/目录**拖进页面**。目录优先用 Chromium 的 File System Access API（其他浏览器回退 `webkitdirectory`）。默认是单根模式：新选择会替换之前的根；勾选右侧“多根模式”后，每次添加都会累加为新的根。没有路径的文件（拖入的单个文件、文件多选）统一放进 `未归类` 根。
2. 在“分词预设”面板里勾选一个或多个词表；首次打开（没有本地勾选记录）时默认只勾选 `deepseek-v4.1-flash`；标题右侧的“全部展开 / 全部折叠”可一次展开或折叠所有分组，“清空选中”可一次取消所有勾选；面板顶部的搜索框可按模型名过滤，搜索期间匹配分组会临时展开，DeepSeek 分组按版本从新到旧排列。内置 DeepSeek/Qwen/Gemma/Kimi/MiniCPM/MiniMax 词表以 `.json.gz` 预压缩存放在 `web/public/tokenizers/`，当前 36 个模型条目共用 22 个压缩文件；使用同一 tokenizer 的不同模型仍各自列出、各自勾选，但只下载一次。按需下载后在浏览器解压（分组行显示各提供方的 logo；Gemma 用 Google 的 G，MiniMax 用 MiniMax 图标，MiniCPM 用面壁智能 / ModelBest logo）；勾选状态与分组展开状态缓存在本机，刷新后保持。首次下载未缓存的词表时行右侧显示 `已下载/总量 (速度)`（压缩大小），完成后显示 `✓ 下载大小`（gzip 文件大小；悬停可看解压后大小）。也可以“从本地新增”自己的 `tokenizer.json`：可多选；`tokenizer_config.json`、`config.json`、`generation_config.json`、`special_tokens_map.json`、`added_tokens.json` 会被忽略；新词表加入“本地”分组、默认勾选，并缓存到 IndexedDB。
3. 文件树里根/目录/文件任意一行**右键 → 删除**，可以只从当前列表移除（不会删除磁盘上的文件）；删除目录或根会移除整棵子树。
4. 右侧筛选里的 `多根模式`（描述：`保留多次选择的文件或目录`）默认关闭，即默认单根：每次重新选择或拖入文件/目录都会**先清空之前的根**，只保留本次选择的结果（同一批拖入的多个目录/文件属于同一次选择，会一起保留）。勾选“多根模式”后新选择会累加；取消勾选会立刻只保留最近一次选择产生的根。多根模式的选择缓存在本机（`tkoc-multi-root`）。
5. 点“开始计算”。按钮会原地变成进度条，再点一次中止；进度条在运行期间有流动光带并实时显示已用时间，百分比按已完成的文件数推进（单个大文件内部暂无法细分）。结果可切换 cloc / markdown / HTML 格式并 Copy（没有选文件时标签也可切换；cloc 和 markdown 都显示为代码块里的源码，只有 HTML 渲染成表格）。右上角主题按钮按“自动 → 暗色 → 亮色”循环，选择缓存在本机（`tkoc-theme`）；暗色主题下提供方图标为纯白。空态文本块可点击打开文件选择，其中只有“文件或目录”带下划线。界面有少量短过渡动画（展开、结果切换、拖放提示、进度条等），`prefers-reduced-motion` 下都会关闭。
6. 手机端：“选择文件/选择目录”是两个等宽大按钮，与“开始计算”左右对齐；品牌条显示主题按钮；“分词预设”标题可点击折叠/展开，折叠时显示“已选 N”。

拖入文件的上限是 10000 个、目录深度 32 层；超出会截断并在文件树下方提示。File System Access API 的目录句柄每次计算/语言检测都重新 `getFile()` 取最新内容（文件被删除时会按 ignored/unreadable 处理，不崩溃）；目录结构是选择时的快照，不做热更新；语言分类在节点上缓存，文件内容改变语言后需要重新选择才能重分类。

所有文件内容只在浏览器与 Worker 之间传递，不上传；词表解压后的原始字节缓存在 IndexedDB，勾选状态、分组展开状态、主题与多根偏好保存在 localStorage。界面布局按 `docs/images/draftv1.jpg` 手绘稿制作，视觉移植自 Hexo NexT v5.1.4（iissnan，MIT，2018 年初）的真实样式与 DOM 结构（`.main-inner` / `.header-inner` / `.site-meta` / `.menu` / `.sidebar-inner` / `.tabs` / `.tab-pane` / `.note` 等），并按 `docs/images/style-reference.jpg` 取样校准；在此之上加入主题切换/暗色主题、移动端布局、帮助气泡、GitHub 页脚等 tkoc 改动。来源与许可见 `web/src/styles/NEXT-NOTICE.md`；提供方 logo 中 DeepSeek/Qwen/Gemma/Kimi/MiniMax 来自 Lobe Icons（MIT），MiniCPM 使用面壁智能官网 logo（商标），均见 `web/src/assets/provider-logos/NOTICE.md`。字体随站点打包在 `web/src/assets/fonts/`：Source Sans 3（SIL OFL）、以及 Font Awesome Free 7.3.1 的两个单字形子集（帮助问号与 GitHub 图标，图标 CC BY 4.0 / 字体 SIL OFL 1.1）；相关许可见 `web/src/assets/fonts/NOTICE.md`。不请求外部 CDN。页脚只显示 GitHub 图标 + `github.com/pluvium27/tkoc` 与 `licensed under MITNC-1.0`（只有 `MITNC-1.0` 是许可证链接）；右上角保留 NexT 风格的 GitHub 三角角标（tholman/github-corners，MIT）。

### CLI

CLI 就是同一份 `tkoc.wasm`，由 [wasmer](https://wasmer.io/) 执行（WebC 包在 6.1.0 和 7.6.0 都实测可运行；但都不能把裸 `.wasm` URL 当输入，它会按 Wasmer 包解析）。`just build` 会把 wasm 打成 WebC，Vite 再给 WebC 文件名加内容哈希后输出到 `assets/`；wasmer 按 URL 缓存远程包，所以每次重建都会换 URL。网页“在命令行使用”的命令在浏览器里用 `window.location.origin` 实时生成；因为 CLI 进程看不到 `window.location`，命令会把当前站点通过 `--env TKOC_SITE=` 传给 wasm。页面命令用 Wasmer 7 的 `--volume .:/cwd` 把当前目录挂进 guest 并默认统计它；同一份静态构建放到 Vercel、IGA Pages 或任意域名下都不需要改代码。“在命令行使用：”旁的问号帮助会提示您需要先安装 wasmer，并链接到官方安装页。命令形如：

```sh
wasmer run --net --env TKOC_SITE=https://<当前访问域名> --volume .:/cwd https://<当前访问域名>/assets/tkoc-<hash>.webc -- --tokenizer interactive /cwd
```

`/cwd` 是本次挂载的 guest 路径，不是要求项目里存在名为 `cwd` 的目录；命令无需改路径，直接统计当前目录。不要改成 `.`：WASI preview1 模块的初始 cwd 是 `/`，直接扫 `.` 会带上 guest 的 `/bin`、`/dev` 等目录。官方文档也说明 `--cwd` 不支持 WASI preview1，只能用目录挂载。`--volume` 需要 Wasmer 7.x；6.1 可用 `--mapdir /cwd:.` 替代。

“在命令行使用”代码块下方有“在 AI Agent 中使用”入口：标题本身可展开/折叠 prompt 文本块（默认折叠），标题旁内联“复制 prompt”按钮，会把一段可直接交给 AI Agent 的 prompt 放入剪贴板，其中的站点地址在浏览器里替换为当前 `window.location.origin`。

**分词器由 wasm 自己下载**：`--tokenizer interactive` 会从当前站点拉取 `tokenizers/catalog.json`，在 stderr 列出提供方和模型（共享同一 tokenizer 的模型也各自列出），读取一行 stdin（编号或名字，逗号分隔；直接回车使用 catalog 的默认勾选，当前默认只勾选 `deepseek-v4.1-flash`），再按需下载所选词表。远程下载词表时会在 stderr 上显示进度条（百分比/大小），stdout 的报告不受影响。也可以显式写 `--tokenizer deepseek-v4.1-flash` 或共享文件的模型名（如 `gemma-4-31b`、`kimi-k3.1-pro`）：本地路径、`./tokenizers/<名字>.json.gz`、旧版 `<名字>.json`、任意 URL 也都支持；本地和远程都会按 catalog 的 `path` 解析到共享文件。下载在 wasm 内用 WASIX 套接字 + rustls 完成，需要 `--net`；站点用 `TKOC_SITE` 指定，wasm 内置的默认回退站点是 `https://tkoc.pluv27.top`，网页生成的命令总是传入当前访问域名。浏览器端仍由页面用相对地址 fetch 分词器（`wasix_32v1` 导入在浏览器端只是 ENOSYS 桩）。内置词表以 gzip 预压缩存储；浏览器、CLI 与核心加载器都会在读取时解压，并兼容未压缩的 `tokenizer.json`。执行 `just wasm` 或 `just dev` 后，仓库根目录也会有 `tkoc.wasm`；`tokenizers` 是指向 `web/public/tokenizers` 的符号链接，本地仓库开发的命令如下。

```sh
# 在 tkoc 仓库根目录执行；把 /work/src 换成你想统计的目录。
# 使用远程 tokenizer（需站点可访问 + --net）：
wasmer run --net --mapdir /work:. tkoc.wasm -- \
  --tokenizer deepseek-v4.1-flash --format cloc /work/src
# 或者离线/本地开发：把词表目录映射进 guest
wasmer run --mapdir /work:. --mapdir /tokenizers:web/public/tokenizers tkoc.wasm -- \
  --tokenizer /tokenizers/deepseek-v4.1-flash.json.gz --format cloc /work/src
```

wasmer 6.1 的要点（实测）：guest 的当前目录恒为 `/`，`--dir .` 与 `--mapdir /:.` 在读取嵌套目录时不可靠；所以示例把当前目录映射到 `/work`，路径参数用 guest 绝对路径 `/work/...`。本地 tokenizer 也可以只映射当前目录，然后给 `--tokenizer` 传真实路径：

```sh
wasmer run --mapdir /work:. tkoc.wasm -- \
  --tokenizer /work/web/public/tokenizers/deepseek-v4.1-flash.json.gz /work/src
```

CLI 选项：`-t/--tokenizer <名称|路径|URL|interactive>`（可重复）、`--format cloc|markdown|html|csv|json`（`--md`/`--json`/`--csv` 为别名）、`--by-file`、`--by-file-by-lang`、`--vcs=git|auto`（`--files-from` 同义）、`--include-submodules`、`--list-file <file>`、`--include-ext`/`--exclude-ext`、`--include-lang`/`--exclude-lang`、`--exclude`/`--exclude-dir`（逗号分隔、可重复）、`--exclude-list-file`、`--no-gitignore`、`--include-git`、`--max-file-size=<MB>`、`--show-lang[=<lang>]`、`--show-ext[=<ext>]`、`--out`/`--report-file`、`--quiet`、`--hide-rate`、`--mcp`、`--help`、`--version`。

`--help` 已按 cloc 的 `long_usage` 风格重写（Usage → Input / Filter / Output / Other Options / MCP mode → Scanning rules / Version control / Exit status / Differences from cloc / Examples）；无参数或参数错误时在 stderr 打印简短用法并退出 2，运行错误退出 1。`--show-lang` / `--show-ext` 无需 tokenizer 或路径即可打印支持的语言/扩展名表。`--by-file-by-lang` 在 cloc/markdown/html 中输出“先文件表、后语言表”（CSV 两个块，JSON 为 `by_file` + `by_lang`）；同时给 `--by-file` 时以 `--by-file-by-lang` 为准。

`--vcs=git` 不调用宿主 git 进程（单个 wasm 没有进程创建能力），而是在 wasm 内直接解析 `.git/index`（v2/v3/v4、sha1/sha256 仓库、gitfile worktree、子模块 index），得到与 `git ls-files` 等价的 tracked 文件清单：untracked 不统计，tracked 即使匹配 `.gitignore` 也统计，已删除的 tracked 文件跳过，支持 `--include-submodules`；split/sparse index 会明确报错。`--vcs=auto` 在输入路径向上查找 `.git`，找不到时告警并退回普通扫描。`--files-from` 是 `--vcs` 的同义词。普通扫描默认跳过 `.git`（目录和 worktree/submodule 的 `.git` gitfile；`--include-git` 才计入）并遵循扫描树内的 `.gitignore`（仅 `.gitignore`；不读 `.ignore`、全局 gitignore、`.git/info/exclude`）；隐藏文件计入；大于 `--max-file-size`（默认 32 MiB；仅 CLI，0 表示不限制；浏览器端固定 32 MiB；显式文件参数也受限）、二进制（前 8192 字节含 NUL）和读取失败计入 ignored。`--list-file` / `--exclude-list-file` 接受 UTF-8 BOM 与 CRLF，空行和 `#` 注释跳过。`--exclude-dir=<目录>` 与 `--exclude` 都是按目录名在任意深度排除，逗号分隔/可重复。

尚未对齐的 cloc 选项（help 的 “Differences from cloc” 也列了）：`--diff`/`--git`/`--git-diff-*`、`--yaml`/`--xml`/`--sql`、`--config`、自定义语言定义、`--match-*`/`--not-match-*`、`--unicode`、`--processes`、svn 与任意 `--vcs` 命令。`--out` 一次只写一个报告；`--quiet` 不抑制致命错误；`--max-file-size=0` 在 tkoc 表示不限制（cloc 回退默认值）。

### MCP

`tkoc --mcp`（必须是唯一参数）把同一个 wasm 变成 MCP（Model Context Protocol）stdio 服务器：逐行 JSON-RPC，stdout 只写 MCP 消息，日志和 tokenizer 下载进度走 stderr。同时支持旧版 `initialize` 握手（2025-11-25 及更早）和 2026-07-28 的 `server/discover` + 每请求 `_meta` 流程。工具：

- `count_tokens`：统计文件/目录；参数 `paths`（省略时默认 `/cwd`）、`tokenizers`、`format`（默认 `json`）、`by_file`、`by_file_by_lang`、`exclude_dirs`、`exclude_exts`、`include_exts`、`exclude_langs`、`include_langs`、`no_gitignore`、`include_git`、`vcs`、`include_submodules`、`max_file_size`。
- `count_text`：统计一段 UTF-8 文本，返回 `{bytes, counts:[{tokenizer, tokens}]}`。
- `list_tokenizers`：列出站点 catalog 的模型（id/name/defaultChecked）。

工具路径是 WASI 沙箱里的路径：启动时用 `--volume .:/cwd`（wasmer 6.1 为 `--mapdir /cwd:.`）映射工作区，工具里传 `/cwd/...`。tokenizer 默认 `deepseek-v4.1-flash`，下载 catalog/tokenizer 需要 `--net`；已加载的 tokenizer 会按请求的集合在 MCP 进程内缓存。MCP 客户端中的命令/参数示例：

```sh
wasmer run --net --env TKOC_SITE=https://<当前访问域名> --volume .:/cwd \
  https://<当前访问域名>/assets/tkoc-<hash>.webc -- --mcp
```

本地 wasm：`wasmer run --net --volume .:/cwd tkoc.wasm -- --mcp`。离线时把 `tokenizers` 设为沙箱内的本地 `.json.gz`/`.json` 路径。

## 构建与测试

```sh
just wasm         # cargo build --release --target wasm32-wasip1；复制到 web/public/tkoc.wasm 和 ./tkoc.wasm
just webc         # 把 wasm 打成 WebC（需要 PATH 中有 wasmer CLI）
just web          # wasm + webc + cd web && pnpm install && pnpm build
just build        # wasm + webc + web
just dev          # wasm + webc + Vite 开发服务器
just test         # cargo test（tokenizer/语言/CLI/ABI 原生测试）
just test-web     # cd web && pnpm test（配置/CLI 命令生成、文件树纯函数单测）
just test-qa      # node tests/verify.mjs（独立验收：wasm ABI、CLI、Python oracle）
just icons        # 重新生成 Font Awesome 单字形子集（需 pyftsubset；不参与普通构建）
just iga-zip      # 构建并生成 IGA Pages 上传包（release/*.zip）
```

- 分词器核心有 Python `tokenizers 0.23.3` 生成的 golden：22 个唯一词表文件（36 个模型条目）× 71 条样本全部对拍（另有合成 fixture）；gzip 资产、`catalog.json` 的 `size`/`downloadSize`/`sha256`、共享文件映射与 CLI 别名也在 QA 中检查。
- 前端有 vitest 单测（`web/src/lib/*.test.ts`）：站点 URL/CLI 命令生成、多根树、`未归类` 分桶、三态选择等纯函数；浏览器交互（主题、勾选缓存、帮助气泡、页脚、移动端折叠）由 Playwright 验收脚本覆盖。
- 图标字体：`web/src/assets/fonts/tkoc-help.woff2`（U+F059）与 `tkoc-github.woff2`（U+F09B）是从 Font Awesome Free 7.3.1 抽取并重命名的单字形子集，由 `scripts/subset-icon-fonts.sh`（`just icons`）生成；`@fortawesome/fontawesome-free` 只是 devDependency，完整 CSS/字体不进入构建。
- `tests/` 包含独立验收脚本，覆盖 wasm ABI、CLI 多词表/格式、`.gitignore` 与 Python oracle 对拍；测试输出写入本地 `tests/results/` 与 `tests/.work/`，不会提交。
- 浏览器端由用户/Lead 手工验收；API 与 ABI 见 [docs/architecture.md](docs/architecture.md)。

## 部署

Vercel 生产站点是 <https://tkoc.pluv27.top>（项目 `tkoc`）。`vercel.json` 让 Vercel 在 Amazon Linux 构建镜像里执行 `scripts/vercel-build.sh`：安装 Rust 1.96.0、`wasm32-wasip1` 目标和 clang，编译 wasm，再用 wasmer 6.1.0 生成 WebC，最后构建前端。仓库不提交 `web/public/tkoc.wasm` 和 `web/src/assets/tkoc.webc`；`.vercelignore` 会排除本地构建产物和 `tests/` 测试目录，线上 wasm/webc 每次部署都重新生成。

```sh
vercel deploy --prod
```

构建镜像自带的 pnpm 读不了本项目 pnpm 12 的 lockfile，所以 `vercel.json` 和构建脚本都显式使用 `npx pnpm@12.23.0`。CLI 的远程词表默认从该站点下载，`TKOC_SITE` 可指向其他部署。

### IGA Pages 上传包

`just iga-zip` 会构建并生成两个 `release/*.zip`（IGA Pages 控制台和 CLI 需要的东西不同）：

- `release/tkoc-iga-upload.zip`：给控制台「上传文件创建」。ZIP 根目录就是前端项目源码和 `iga.json`，并已放入本机构建的 `public/tkoc.wasm` 与 `src/assets/tkoc.webc`；IGA 只跑 Node 前端构建，不需要 Rust、clang 或 wasmer。上传前/后在项目设置里把 **Node.js 版本选为 22.x 或 24.x**（默认 20.x 可能低于 Vite 8 的要求）。`iga.json` 已指定 install/build/output，输出目录为 `dist`。
- `release/tkoc-iga-dist.zip`：纯静态构建产物（`dist/` 内容在 ZIP 根目录），用于 IGA CLI 或其它静态托管；控制台的源码上传流程不要用这个包。

绑定中国大陆加速的自定义域名需要已备案域名（例如 `tkoc.saltworks.cn`）。

## 目录

```text
Cargo.toml / src/        Rust crate：tokenizer（BPE 等）、lang、abi、cli
web/                     Svelte 5 + TypeScript + Vite 前端
web/public/tokenizers/   内置词表 gzip JSON + catalog.json（也通过根目录 tokenizers 符号链接给 CLI 用）
web/src/styles/          NexT v5.1.4 移植样式与来源许可说明（NEXT-NOTICE.md）
web/src/assets/provider-logos/  各模型提供方的 logo（SVG/PNG）与来源（Lobe Icons / ModelBest；NOTICE.md）
web/src/assets/fonts/    Source Sans 3 与 Font Awesome 单字形子集 + 许可/NOTICE
scripts/                 构建、图标子集生成（subset-icon-fonts.sh）、IGA 打包脚本
docs/                    架构设计、词表来源与路线图
docs/images/             界面截图、手绘稿与视觉参考
tests/                   独立验收测试（入口 tests/verify.mjs）、fixtures 与 tokenizer 测试数据
LICENSE                  MIT + NO CLAUDE License (MITNC-1.0)
```

架构与契约（ABI、Worker 协议、CLI、语言/过滤规则）见 [docs/architecture.md](docs/architecture.md)；内置词表来源与大小见 [docs/tokenizers.md](docs/tokenizers.md)。

## 许可证

本项目采用 **[MIT + NO CLAUDE License (MITNC-1.0)](https://github.com/the-shop/mitnc/blob/v1.1/versions/MITNC-1.0/LICENSE)**（SPDX：`LicenseRef-MITNC-1.0`），完整条款见根目录 [LICENSE](LICENSE)；网站页脚显示 `licensed under MITNC-1.0`，其中只有 `MITNC-1.0` 链接到 `/LICENSE`。

`MITNC-1.0` 在 MIT 条件上增加了 **NO CLAUDE** 例外：Anthropic, PBC 及其关联公司、为其行事的员工/代理，以及其爬虫、模型、产品或自动化系统不属于被授权方；条款保留对它们的一切权利（包括文本与数据挖掘）。个人和其他公司仍可按 MIT 条件使用、修改、商用、再分发；再分发须保留版权与许可声明以及第 2 节限制。它是 **source-available** 许可，不是 OSI 认证的开源许可（OSI 的 OSD §5 不允许针对特定主体的歧视），GitHub 会显示为 Other。

第三方内容：界面移植的 NexT v5.1.4 与 github-corners 为 MIT（见 `web/src/styles/NEXT-NOTICE.md`）；Source Sans 3 字体为 SIL OFL 1.1（`web/src/assets/fonts/OFL.txt`）；帮助问号与 GitHub 图标的单字形字体子集来自 Font Awesome Free 7.3.1（图标 CC BY 4.0、字体 SIL OFL 1.1，见 `web/src/assets/fonts/NOTICE.md` 与 `LICENSE-fontawesome.txt`）；DeepSeek/Qwen/Gemma/Kimi/MiniMax 的提供方 logo 来自 Lobe Icons（MIT），MiniCPM 使用面壁智能官网 logo；商标归各自所有者，详见 `web/src/assets/provider-logos/NOTICE.md`；内置词表文件受各自上游许可证约束（见 [docs/tokenizers.md](docs/tokenizers.md)）。本项目不使用 cloc 的代码或语言数据。

## 当前范围

- 只统计整文件 `all` 口径；`code` 等按注释过滤的口径尚未提供。
- Web 只提供按语言的汇总（cloc / markdown / HTML 三种输出格式 + Copy；cloc 与 markdown 显示为代码块，HTML 渲染表格）；没有按文件视图、JSON/CSV 下载。已提供自动/暗色/亮色主题切换与暗色配色（后续新增）。
- 词表支持 BPE + 本项目约定能处理的 normalizer/pre_tokenizer 子集（空/NFC/Replace、Split Regex/String、Isolated/MergedWithPrevious/Removed、invert、ByteLevel、序列模式等）；不支持的配置（例如 Metaspace、MergedWithNext/Contiguous）会明确报错，而不是给出错误计数。详见 [docs/tokenizers.md](docs/tokenizers.md)。
- 页脚只保留 GitHub 仓库与许可证链接；右上角保留 GitHub 三角角标。
- 本项目未使用 cloc 的代码或语言数据；语言表由 v1 原型自行维护。内置词表文件受各自上游许可证约束，公开分发前请核对（见 docs/tokenizers.md）。
