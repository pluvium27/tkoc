# Provider logos

These logo files identify the tokenizer providers shown in the UI (DeepSeek,
Qwen, Gemma, Kimi, MiniCPM, MiniMax).

DeepSeek, Qwen, Gemma, Kimi and MiniMax come from the [Lobe Icons](https://github.com/lobehub/lobe-icons)
static SVG set (package `@lobehub/icons-static-svg`), commit
`c71762f85b4eb965f369de91a1063cd5cebbd623`, files:
`packages/static-svg/icons/deepseek-color.svg`, `qwen-color.svg`,
`kimi-color.svg`, and `google-color.svg` (used as the Gemma provider mark — the
Google "G").
The MiniMax mark is `icons/minimax-color.svg` from
`@lobehub/icons-static-svg` 1.107.0 (its gradient id is renamed locally, and
the viewBox is padded to fit the shared 28px slot).

The MiniCPM provider mark is the ModelBest (面壁智能) logo, downloaded from
<https://modelbest.cn/favicon.ico> (the site's 240×240 PNG favicon) on
2026-12-28 and stored as `minicpm.png`. It is a trademark of
北京面壁智能科技股份有限公司 / ModelBest, used only to identify the provider;
no license is granted.

Lobe Icons is licensed under the MIT License (Copyright (c) 2023 LobeHub);
the full license text is in `LICENSE-lobe-icons.txt` next to this file.
The logos are trademarks of their respective owners and are used only to
identify the providers; trademark rights are not granted by the MIT license.
If a provider objects to its logo being used here, replace or remove it.

The local/unknown-provider fallback is a plain text badge authored for tkoc.

## Normalization

Every provider mark renders in a fixed 28×28 px slot (the local/unknown text
badge shares the slot, so all group names start on the same x). The SVGs'
`viewBox` values are tuned per mark for a common optical height and visual
centre rather than an equal bounding box: the wide, light DeepSeek whale is
set a little larger, the solid Qwen mark and the multicolour Google G a little
smaller, and Kimi's K is centred while its blue dot keeps a small margin
inside the slot. Paths and colours are unchanged (the MiniMax gradient id and
title are renamed locally; the MiniCPM PNG is unmodified); no mark touches the
slot edge.
