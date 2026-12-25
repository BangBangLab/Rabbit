# Rabbit Markdown

[English](README.md) · **简体中文**

**像写普通文档一样编辑 Markdown。** Rabbit 是一款免费、源码公开的 Markdown 编辑器，使用 Rust 编写，支持 Windows、macOS 和 Linux。直接在排好版的正文里输入，点一下公式或图表就能改源码。写完可以发给使用 Word 的同事、导出可打印的 PDF，或把文稿和配图一起打包。

[**下载最新正式版**](https://github.com/BangBangLab/Rabbit-Markdown/releases/latest) · [Gitee 安装包](https://gitee.com/anbang_wang/Rabbit/releases) · [按系统选择安装包](#下载与启动) · [使用指南](docs/使用指南.md) · [快捷键](docs/快捷键.md) · [示例文稿](docs/examples/研究笔记.md) · [源码编译](#从源码编译) · [![跨平台测试](https://github.com/BangBangLab/Rabbit-Markdown/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/BangBangLab/Rabbit-Markdown/actions/workflows/ci.yml) · [![License: MITNC-1.1](https://img.shields.io/badge/License-MITNC--1.1-red.svg)](LICENSE)

![Rabbit 中可直接编辑的清单、Mermaid 流程图和数学公式](docs/screenshots/editor.png)

## 在同一份文稿里写作、排版和改源码

- **选择界面语言**　在 1.0.4 中，点齿轮打开[偏好设置弹窗](assets/screenshots/settings.png)，在 **外观 → 界面语言** 中选择简体中文、英语、日语、韩语、法语、德语、意大利语或乌克兰语。切换后立即生效，内置指南和示例保留中文。
- **直接编辑**　选中文字就能加粗、插入链接或改成标题。在空行输入 `/`，搜“表格”“目录”或“图表”就能插入。也可以用拼音和英文搜索。
- **源码和分栏**　按 `Ctrl + /` 切到源码，按 `Ctrl + Shift + /` 左右对照。两栏都能输入，滚动位置同步，共用同一份撤销历史。
- **切换主题色**　在 **偏好设置 → 外观 → 主题配色** 选择默认紫、雾蓝、浅绿、杏茶、蔷薇或石墨。每款都能切换深浅模式，界面 Logo 也会随主题同步变色，正文背景保持一致。[查看配色面板](docs/screenshots/colors-mist.png) · [查看深色分栏](docs/screenshots/colors-split.png)
- **调整正文宽度**　高分屏全屏时自动加宽正文。点底栏 **↔ 正文宽度** 拖动滑杆，或选自适应、阅读、宽幅、铺满。[查看宽度面板](docs/screenshots/width-panel.png)
- **整理长文**　拖动大纲标题就能移动整个章节。插入 `[TOC]` 生成目录，改标题后自动更新。用文件夹搜索跨文稿找内容。
- **编辑表格和代码**　从电子表格粘贴多行多列，在单元格间用 Tab 跳转；需要复杂合并单元格时，可直接编写或插入带 `colspan` / `rowspan` 的 [HTML 表格](assets/screenshots/html-table.png)，点击单元格即直达源码并实时预览，导出 Word、PDF、HTML 与 LaTeX 均保留合并结构。代码块支持语法高亮和缩进，点击语言名称切换语言，点右侧箭头[折叠或展开当前代码块](assets/screenshots/code-folded.png)。源码视图始终显示完整代码。

![源文与排版结果可以同时编辑](docs/screenshots/split.png)

## 按需查看远程图片

文稿里的远程图片**默认不加载**。点「查看选项」可以只看一张，或只允许这份文稿加载。常读带图的笔记或 GitHub 项目说明时，可开启 **偏好设置 → 图片 → 按需加载远程图片**。图片进入视野并短暂停留后才会加载，快速滚过会跳过。

想把配图留在文稿里，按住 `Ctrl` 点击已加载的图片，选择 **转为本地图片**，再保存。之后断网也能看，导出和打包也能带上它。[查看操作和隐私说明](docs/使用指南.md#查看远程图片)

## 写公式、画图表与 OpenUI 界面

支持行内公式 `$x^2$`、`\(x^2\)` 和独立公式 `$$x^2$$`、`\[x^2\]`，也能识别双反斜杠定界符。在公式中输入 `\fr`，按 Tab 插入分式，再用 Tab 依次填写分子、分母。中文标注可写成 `\text{平均速度}`。

用 Mermaid 绘制流程图、时序图、思维导图和甘特图，或用 **OpenUI Lang**（`openui` / `openui-lang`）离线渲染卡片、KPI 看板、统计图表、数据表格和表单。可以直接改源码，也可以用[图表模板](docs/screenshots/gallery.png)或内置 OpenUI 模板从几行代码开始。公式、图表和 OpenUI 均支持放大查看、复制和另存为 SVG。[查看 OpenUI 示例](assets/screenshots/openui.png)

![输入公式时的命令补全和排版预览](docs/screenshots/complete-math.png)

## 在 Markdown 和常用文档之间转换

| 想做的事 | Rabbit 可以帮你做什么 |
| --- | --- |
| 与同事协作 | 导出 DOCX，保留表格、配图、链接、任务复选框，支持的公式可在 Word 中继续编辑。 |
| 打印或分享 | 预览 PDF，调整纸张、页边距、页眉和页码。导出带书签、可搜索文字和矢量图表的 PDF，或生成独立 HTML。 |
| 准备论文 | 导出适合 XeLaTeX 的 LaTeX 文档，保留数学表达式，长表格可跨页。 |
| 整理已有资料 | 将 PDF、Word、LaTeX、HTML、EPUB、ODT、电子表格、演示文稿等导入为 Markdown。 |
| 摘录扫描件 | 预览并选择 PDF 页码，识别扫描页、照片和多页 TIFF，保留原图用于核对。 |
| 一次处理多份文稿 | 批量转换，按章节或大小分卷，或把 Markdown 与引用的本地配图一起打包成 ZIP。 |

![预览 PDF 并选择需要导入的页](docs/screenshots/import-pdf.png)

试读同一篇研究笔记的 [Markdown](docs/examples/研究笔记.md)、[Word](docs/examples/研究笔记.docx)、[PDF](docs/examples/研究笔记.pdf)、[LaTeX](docs/examples/研究笔记.tex) 和 [HTML](docs/examples/研究笔记.html)。复杂多栏、公式识别、Word 修订和自定义宏需要人工核对。详见[格式与验证结果](docs/格式转换验证.md)。

## 巨型文件和本地隐私

Rabbit 按页读取大型 UTF-8 文稿，优先显示当前视口，后台建立索引。对超长内容可[按章节分卷导出](docs/分卷测试.md)。遇到磁盘文件被其他应用修改，可[并排核对差异](docs/screenshots/review.png)再决定如何合并。

在 Ryzen 7 8845HS、32 GiB 内存的 Windows 电脑上，使用 1.0.1 版和发行包字体打开 **8 GiB** 测试文稿时，预热后的首屏离屏排版单栏用时 **6.82 毫秒**、分栏 **7.85 毫秒**。两种视图的滚动和输入帧 p95 均低于 0.7 毫秒。首屏计时不含进程冷启动、显卡绘制和全文索引时间。[查看计时范围与复测方法](docs/性能测试.md)

桌面端和命令行均用 Rust 编写。正文、图表、格式转换与 OCR 在本机处理，无需浏览器、Node.js、Office、Pandoc 或在线识别服务。最近记录、阅读位置和草稿可在 **偏好设置 → 文件与恢复** 中关闭。[了解保存与隐私](docs/使用指南.md#继续上次写作与隐私)

## 下载与启动

可从 [Gitee 镜像](https://gitee.com/anbang_wang/Rabbit/releases) 下载 MSI、PKG 和 DEB。[GitHub 主仓库](https://github.com/BangBangLab/Rabbit-Markdown) 提供全部安装包和便携版。下表列出 [v1.0.6](https://github.com/BangBangLab/Rabbit-Markdown/releases/tag/v1.0.6) 的安装版和免安装压缩包，选择一个即可。多数 Intel 和 AMD 电脑选择 **AMD64**，Apple M 系列和骁龙电脑选择 **ARM64**。只有需要 32 位兼容时才选 **x86**。打开数 GiB 的文件请用 64 位版。

| 系统 | 处理器 | 安装版 | 免安装压缩包 |
| --- | --- | --- | --- |
| Windows | AMD64（Intel / AMD 64 位） | [EXE 安装向导](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-amd64-setup.exe) · [MSI](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-amd64.msi) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-amd64.zip) |
| Windows | x86（32 位） | [EXE 安装向导](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-x86-setup.exe) · [MSI](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-x86.msi) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-x86.zip) |
| Windows | ARM64 | [EXE 安装向导](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-arm64-setup.exe) · [MSI](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-arm64.msi) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-arm64.zip) |
| macOS | Apple Silicon（M 系列） | [DMG 拖放安装](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-arm64.dmg) · [PKG](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-arm64.pkg) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-arm64.zip) |
| macOS | Intel | [DMG 拖放安装](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-amd64.dmg) · [PKG](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-amd64.pkg) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-amd64.zip) |
| Linux | AMD64（Intel / AMD 64 位） | [DEB 安装包](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-amd64.deb) | [TAR.GZ](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-amd64.tar.gz) |
| Linux | ARM64 | [DEB 安装包](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-arm64.deb) | [TAR.GZ](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-arm64.tar.gz) |
| Linux | x86（32 位） | [DEB 安装包](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-x86.deb) | [TAR.GZ](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-x86.tar.gz) |

- **Windows**　双击 EXE 或 MSI 安装。使用便携版时，完整解压 ZIP 后双击 `Rabbit.exe`。
- **macOS**　打开 DMG，把 Rabbit 拖到“应用程序”，也可以双击 PKG 安装。建议使用 macOS 12 或更新版本。
- **Linux**　在 Ubuntu 24.04 或兼容系统安装 DEB，从应用菜单启动。也可解压 TAR.GZ，进入 `Rabbit` 目录，执行 `./rabbit`。

**默认编辑器可选。** Windows 安装完成页、macOS 与 Linux 安装版首次单独启动时，默认勾选“将 Rabbit 设为默认 Markdown 编辑器”。取消勾选即可保持当前打开方式。Windows 需要在系统设置中确认，macOS 可能再询问一次。以后可在偏好设置中重新选择。[查看设置方法](docs/发行说明.md#默认-markdown-编辑器)

请保留随包的字体与离线识字模型。Windows 版未做商业代码签名，macOS 版使用本地签名，未经 Apple 公证，系统可能提示验证开发者。下载时可以用 [SHA256SUMS.txt](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/SHA256SUMS.txt) 核对文件。[查看系统要求及校验方法](docs/发行说明.md)

**应用内升级**　打开 **偏好设置 → 应用与更新 → 检查更新**，选择 **更新并重启**，按系统提示授权。重启后可以继续上次的工作，也可选择 **仅下载**。从 1.0.3 开始优先走 Gitee。GitHub 仓库更名后，1.0.3 需通过 Gitee 更新，1.0.4 起可在镜像不可用时回退到新的 GitHub 地址。使用 1.0.2 或更早版本，或检查更新失败时，请保存文稿、退出旧版并手动安装。[查看升级步骤](docs/使用指南.md#检查更新)

从 1.0.4 起，首次启动默认打开 Rabbit 的内置文档目录。编辑随包示例后，保存时会提示另存副本。可以直接试写[快速入门](assets/guide.md)。按 `Ctrl + O` 打开或导入，按 `Ctrl + S` 保存。找不到功能时按 `Ctrl + Shift + P` 搜索命令。macOS 上通常用 `⌘` 代替 `Ctrl`。

## 命令行

以下示例在便携包的解压目录运行。Windows 可将 `./rabbit-cli` 写成 `.\rabbit-cli.exe`，macOS 使用 `./Rabbit.app/Contents/MacOS/rabbit-cli`。

```sh
./rabbit-cli convert "docs/examples/研究笔记.md" "阅读版.pdf"
./rabbit-cli convert "阅读版.pdf" "第二页.md" --pages 2 --pdf-mode text
./rabbit-cli split "docs/examples/城市里的自然观察.md" "观察手记" html --level 2
```

更多用法见[转换、打包、批处理与性能测试命令](docs/使用指南.md#命令行)。

## 从源码编译

可以下载 [v1.0.6 源码 ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-source.zip)，或用下面的 Git 命令获取最新代码。安装 [Rust](https://rustup.rs/) 1.100 或更高版本和本机链接工具。Windows 推荐 Visual Studio C++ Build Tools 与 Windows SDK，macOS 使用 Xcode Command Line Tools，Linux 使用 GCC 和桌面运行库。源码包含离线模型。未安装中文字体的机器请参照[开发指南](docs/开发指南.md)准备本地字体。

```sh
git clone https://github.com/BangBangLab/Rabbit-Markdown.git
cd Rabbit-Markdown
cargo build --release --locked --bins
cargo run --release --locked --bin rabbit
```

只需要转换工具，可执行 `cargo build --release --locked --no-default-features --bin rabbit-cli`。模块分工和测试见[开发指南](docs/开发指南.md)，跨平台打包见[发行说明](docs/发行说明.md)。

## 许可证

Rabbit 自有代码采用 [MIT + No Capture 许可证（MITNC-1.1）](LICENSE)（[协议仓库](https://github.com/the-shop/mitnc)，`LicenseRef-MITNC-1.1`，属于源码可用协议而非 OSI 开源协议）。`NC` 代表 No Capture（禁止收割），而非非商用：非受限方均可免费使用、修改、分发、再许可和商用；分发软件副本或实质部分时须保留版权声明、完整许可文本及相关标识。对于协议第 2 节定义的受限方（Excluded Party），保留包括文本与数据挖掘在内的全部权利。第三方组件、字体和识字模型各自遵循原有许可，详见[第三方许可](licenses/README.md)和[模型说明](models/README.md)。
