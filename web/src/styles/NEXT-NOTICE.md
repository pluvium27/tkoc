# NexT 来源与许可说明

`web/src/styles/next.css` 以及 `web/src/lib/components/*.svelte` 里沿用 NexT 类名与结构的标记，
移植自 Hexo 主题 **NexT**。本目录没有引入 Hexo 或 NexT 的任何运行时、模板或字体。

## 1. 设计来源

| 来源 | 版本 / 提交 | 许可 | 用在哪里 |
| --- | --- | --- | --- |
| [iissnan/hexo-theme-next](https://github.com/iissnan/hexo-theme-next) | tag `v5.1.4`（2018-01-01，最后一个 iissnan 版本） | MIT，Copyright (c) 2014-2017 iissnan | `next.css` 的全部规则、组件的 DOM 结构与类名 |
| [tholman/github-corners](https://github.com/tholman/github-corners) | `d5f4788`（2025-01-01） | MIT，Copyright (c) 2025 Tim Holman | `GithubCorner.svelte` 里的 octocat 路径与 `octocat-wave` 关键帧 |
| `docs/images/style-reference.jpg` | theme-next.js.org，2020-03 的截图 | 仅作视觉参考 | 数值取样：页面底色、卡片投影、字号、行高、间距 |

选 v5.1.4 的原因：它是 2018 年的版本，许可宽松。**NexT v7 / v8（`theme-next/hexo-theme-next`、
`next-theme/hexo-theme-next`）是 AGPL-3.0，不是 MIT**，所以没有从这两个仓库复制任何代码。
参考图是 v7 时期的 Pisces 方案，v5.1.4 的 Pisces 方案在结构上相同；两者数值不同的地方以参考图为准，
下面逐条列出。

## 2. 从 v5.1.4 移植的文件

| NexT 文件 | `next.css` 里的位置 |
| --- | --- |
| `source/css/_variables/base.styl` | `:root` 变量、base、表格、代码块、按钮、note 配色 |
| `source/css/_variables/Pisces.styl` | `:root` 变量、`.btn-quiet`、`.site-subtitle` 颜色 |
| `source/css/_common/scaffolding/base.styl` | 基础排版：body、标题、链接、hr、blockquote、kbd |
| `source/css/_common/scaffolding/tables.styl` | 表格 |
| `source/css/_common/components/buttons.styl` | `.btn` |
| `source/css/_common/components/highlight/highlight.styl`、`theme.styl` | `pre` / `code`（normal 主题） |
| `source/css/_common/outline/outline.styl` | `.container`、`.main-inner` |
| `source/css/_common/components/header/headerband.styl` | `.headband` |
| `source/css/_common/components/header/site-meta.styl` | `.site-meta`、`.brand`、`.site-title`、`.site-subtitle` |
| `source/css/_common/components/header/menu.styl` | `.menu`、`.menu-item` |
| `source/css/_common/components/sidebar/sidebar.styl` | `.sidebar-inner`、`.site-overview` |
| `source/css/_common/components/sidebar/sidebar-blogroll.styl` | `.links-of-blogroll*` |
| `source/css/_common/components/post/post-meta.styl`、`post-nav.styl` | `.post-meta`、`.post-nav` |
| `source/css/_common/components/tags/tabs.styl` | `.tabs`、`.nav-tabs`、`.tab-content`、`.tab-pane` |
| `source/css/_common/components/tags/note.styl` | `.note`（simple 样式） |
| `source/css/_common/components/footer/footer.styl` | `.footer`、`.footer-inner` |
| `source/css/_schemes/Pisces/_layout.styl` | `.header-inner`、`.content-wrap`、`.footer-inner` 的宽度与内边距 |
| `source/css/_schemes/Pisces/_brand.styl` | `.site-meta` 的深色品牌块 |
| `source/css/_schemes/Pisces/_menu.styl` | 菜单行（块级、5px 20px、hover 变色） |
| `source/css/_schemes/Pisces/_sidebar.styl` | `.sidebar-inner` 的卡片外观、`.site-overview` |
| `layout/_layout.swig`、`_partials/header.swig`、`_macro/sidebar.swig`、`_partials/footer.swig` | `App.svelte`、`SiteHeader.svelte`、`TokenizerPanel.svelte`、`Footer.svelte` 的结构 |

## 3. 与 v5.1.4 不同的地方

- **基准字号 16px**（v5.1.4 是 14px，≥1600px 才是 16px）。参考图实测 16px。
- **容器宽 1160px**（v5.1.4 是 960px）。参考图实测 240 + 12 + 908 = 1160px。
- **站点标题 22px**（v5.1.4 是 20px）。参考图实测。
- **菜单 hover 底色 #f5f5f5**（v5.1.4 是 #f9f9f9）。参考图实测。
- **菜单字号 14px**（v5.1.4 是 13px）。菜单文字是中文，14px 更易读；行高仍是 line-height 2。
- **页面底色 #eee**（Pisces 是 #f5f7f9）。参考图实测整页为 #eeeeee，没有点阵纹理。
- **卡片有淡投影**（Pisces 把 `$box-shadow` 设为 `initial`）。参考图实测边缘约 #e1e1e1、10px 处回到 #eee，
  对应 `0 0 10px rgba(0, 0, 0, .05)`。
- **标签页激活线用 #222**（v5.1.4 是橙色 #fc6423）。参考图全页没有橙色。
- `.header-inner` 不再是 `position: absolute`，改为左侧纵向 flex 列里的第一张卡片；`.sidebar` 不再 `float`。
- 标签页与内容区的衔接由 `ul { margin-bottom: -1px }` 改为 `.tab-content { margin-top: -1px }`，
  因为标签行里还有标签文字和 Copy 按钮。
- 只保留 tkoc 用到的规则；依赖 `hexo-config()` 的分支（暗色、动画、PJAX、搜索等）没有移植。
- 字体：NexT 通过 `font.global.family` 配置字体，tkoc 用随站点打包的 Source Sans 3（SIL OFL，见
  `web/src/assets/fonts/OFL.txt`）。没有引入 NexT 自带的 Font Awesome；菜单/主题等图标为手写内联 SVG，
  问号帮助与 GitHub 图标则是从 Font Awesome Free 7.3.1 单独子集化出的两个单字形字体（见
  `web/src/assets/fonts/NOTICE.md` 与 `LICENSE-fontawesome.txt`）。

## 4. 许可

NexT v5.1.4 与 github-corners 都是 MIT 许可。两份许可全文如下。

### NexT（iissnan/hexo-theme-next v5.1.4）

```
MIT License

Copyright (c) 2014-2017 iissnan

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

### github-corners（tholman/github-corners）

```
The MIT License (MIT)

Copyright (c) 2025 Tim Holman

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

Octocat 是 GitHub 的商标，这里按 GitHub 的标志使用政策仅用于指向本项目的 GitHub 仓库。

### Code-block copy button（仅交互参考）

`web/src/lib/components/CodeCopyButton.svelte` 和 `app.css` 中的 `.cli-box .code-copy`
参考了 NexT 代码块复制按钮的交互方式（悬停/聚焦时出现、剪贴板图标、复制成功后变成
对勾）。对应源码位于 `theme-next/hexo-theme-next` v7.8.0 的
`source/css/_common/scaffolding/highlight/copy-code.styl` 与 `source/js/utils.js`，该版本使用
**AGPL-3.0**，与本项目的 MITNC-1.0 不兼容，因此没有复制任何 v7 代码或 CSS；按钮是独立
实现的（白底描边图标按钮）。
