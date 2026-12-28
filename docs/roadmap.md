# Roadmap — 想法与待办

> 这里记录尚未实施、需要先讨论/验证的想法。除特别说明外，**不代表当前功能已经实现**。

## 多模态图像 token 统计（调研/设计草案）

- 状态：仅在 roadmap 记录；**尚未修改代码**，也不在现行版本范围内。
- 记录日期：2026-12-28。

### 1. 需求与边界

- 想解决的问题：给多模态模型统计图片会被计算成多少 **image tokens / 视觉 token**（例如把 PNG/JPEG/WebP 输入 Qwen-VL、Gemma 3、GPT-4o 一类模型后产生的视觉 token 数）。
- 当前 tkoc 只统计文本 token：按 `tokenizer.json` 运行 BPE/预分词，口径与 `tokenizers` 的 `encode(text, add_special_tokens=False).ids.len()` 对齐；图片通常是二进制（前 8192 字节含 NUL），被 [src/analyze.rs](../src/analyze.rs) 判为 binary 后跳过，`tokens: 0`，计入 ignored。SVG 是 XML 文本，会被当 SVG 文本统计，但不是视觉 token。
- 非目标（至少 V1）：不做 OCR；不把图像模型权重/视觉编码器塞进 wasm；不把 `tokenizer_config.json` 的 chat template 完整实现；不承诺与云端 API 的计费 usage 逐 token 一致。
- 文本 token 与图像 token 应分开展示（语言汇总表里图片不属于任何语言；可单列 image tokens 或在图片行/新表中显示），不要静默混进现有 token 列。

### 2. 为什么不能从 `tokenizer.json` 直接推出来

图像 token 数由模型的 **image processor / vision encoder** 规则决定，不在文本 `tokenizer.json` 里：

- 输入图片先按模型规则 resize/crop（按长宽比、最短/最长边、preserve aspect ratio 等）；
- 切成 patch / tile（常见 patch 如 14/16/28px，tile 如 336/448/512px），再按模型规则合并（例如 2×2 merge 后除以 4）；
- 每张图片有固定/动态的 base tokens、分隔符、多图标记、时间戳/位置编码等；
- 同一模型在不同版本、不同 `detail`（low/high/auto）或不同分辨率上限下结果也会变化。

例子（仅作示意，具体以模型官方实现/版本为准）：
- Qwen-VL 类：动态分辨率 + smart resize + patch 合并；
- Gemma 3 视觉分支：固定输入分辨率/网格；
- OpenAI 风格：`detail=low` 与 `detail=high` 的 tile 规则不同。

因此不能只放一个 `tokenizer.json` 就算出视觉 token；需要在 catalog 里为每个模型提供独立的视觉描述/规则。

### 3. 接入 tkoc 需要考虑的改动面（当前均未实施）

1. **文件分类**：图片现在会被二进制嗅探跳过；需要先按图片魔数/扩展名识别图片，再决定走文本计数还是视觉 token 计数。
2. **图片元数据**：需要宽、高、EXIF orientation、格式、是否动图/帧数、颜色配置等；浏览器可用 `ImageBitmap`/canvas 读取，CLI/wasm 需要额外解析（纯 Rust 头部解析或引入依赖）。
3. **共享核心**：tkoc 的原则是 Web 与 CLI 共用一份计数逻辑。视觉公式最好放在 Rust 核心（通过 ABI 暴露），并让浏览器/ CLI 传入同样的图片元数据；否则要维护两套实现与对拍测试。
4. **ABI/Worker 协议**：可能需要新增图片元数据或视觉 token 计算入口，扩展 [src/abi.rs](../src/abi.rs)、[web/src/lib/protocol.ts](../web/src/lib/protocol.ts)、[web/src/lib/worker.ts](../web/src/lib/worker.ts)。文本计数路径保持不变。
5. **catalog 模型描述**：[web/src/lib/catalog.ts](../web/src/lib/catalog.ts) 与 `web/public/tokenizers/catalog.json` 目前只有 `id/name/path/size/downloadSize/sha256/defaultChecked`；需要为视觉模型加入模型族/版本、resize 范围、patch/tile 规则等字段（或独立 vision 清单）。
6. **结果与筛选**：[web/src/lib/aggregate.ts](../web/src/lib/aggregate.ts)、[web/src/lib/components/ResultView.svelte](../web/src/lib/components/ResultView.svelte) 的语言汇总/ignored 统计要能区分图片；CLI 的 cloc/markdown/html/csv/json 输出可能也要新增列或说明。
7. **UI 展示**：显示“图像 token（估算）”与文本 token 的区别；混合目录时不要改变原有文本统计语义；可以让没有视觉规则的模型继续跳过图片。

### 4. 路线选项

**A. 先做可验证的本地估算（推荐先讨论这个）**
- 选定 1 个模型/版本；在 catalog 或代码中写死其图片 token 规则；只算图片本身，不含文本 prompt/chat template。
- 浏览器读取尺寸/方向；结果标注“估算”；用样本与官方 image processor 输出对拍。
- 优点：范围小、可在本地离线完成；缺点：模型覆盖有限，规则可能随版本过期。

**B. 按模型族维护规则并接入共享核心**
- 在 Rust 核心实现视觉 token 计算（或把图片元数据交给核心），Web/CLI 共用；catalog 增加 vision 元数据。
- 每个新增模型都补一组图片边界测试（不同宽高比、分辨率上下限、EXIF 旋转、动图首帧等）。
- 优点：与 tkoc 单一真源一致；缺点：每新增模型=一次规则实现+测试，工作量持续。

**C. 在线 API usage 对照/取数**
- 如果目标是实际计费 token，服务商返回的 `usage`（含 image tokens 明细）才是权威；本地公式只能估算且可能过期。
- 与 tkoc 当前“不上传文件/本地统计”的定位冲突，是否提供可选在线路径要单独决定。

**D. 任意多模态模型通用精确计数**
- 不现实：每个模型有各自的视觉预处理，闭源模型可能不公开；还要处理多个版本、detail 参数、chat template、多轮多图。建议不做承诺。

### 5. 难度判断

- 固定 1 个模型、只算图片、接受“估算”标签：**中等偏低**（主要是规则实现与图片元数据读取）。
- 多个模型、与官方 image processor 对拍、Web + CLI 共用：**中等**（每个模型都需要单独实现和持续维护）。
- 覆盖任意多模态模型/与云端计费完全一致：**高/不现实**，应依赖 API usage 或明确仅支持白名单模型。

### 6. 风险与坑

- **版本漂移**：模型更新/processor 改分辨率上限，估算结果会变；需要在结果里注明模型版本与“估算”。
- **图像预处理**：EXIF 方向、透明通道、动图首帧/多帧、色深、极窄/极宽图、分辨率上限；错误会影响 token 数。
- **轮次/多图/文本混合**：是否把图片 token + prompt 文本 token 相加？是否走 chat template 和特殊 token？当前 tkoc 完全不做 chat template。
- **授权**：不同视觉模型的预处理规则/代码许可不同；收录前要确认规则来源与可再分发性。
- **性能/内存**：解码大图耗时；浏览器读图与 CLI 读图需要避免额外放大内存。
- **测试基准**：需要真实的官方 image processor 输出作为 oracle，不能只靠手写公式自测。

### 7. 建议的 MVP（待确认）

1. 只支持 1 个模型族 + 1 个代表模型；只算静态 PNG/JPEG/WebP 的图片 token 估算；
2. 读取并展示宽/高/EXIF 方向信息；结果单独显示“image tokens（估算）”，不混入文本 token 列；
3. 在 catalog/vision 配置中显式写模型规则与版本；未知模型跳过图片并提示“当前模型未配置视觉规则”；
4. 至少用 10～20 张边界图片与官方 image processor 对拍；
5. 通过验收后再考虑第二、第三个模型，以及是否在 CLI 输出增加 image token 列。

### 8. 待确认的问题

- 先支持哪个厂商/模型/版本？（例如某 Qwen-VL、Gemma 3 视觉版本、OpenAI 某快照）
- 只要图片本身的视觉 token，还是要包含 prompt 文本的完整多模态 token？
- 要浏览器和 CLI 都支持，还是只做网页版？
- 结果接受“估算”并注明模型版本，还是必须与官方/计费结果完全一致？
- 是否需要支持动图（GIF/WebP/APNG）和多图输入？
- 是否愿意在 catalog 里维护每个模型的视觉规则（或只在代码中白名单支持）？
