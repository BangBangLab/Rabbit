# Rabbit Markdown — Offline WYSIWYG Markdown editor

**English** · [简体中文](README.zh-CN.md)

Rabbit Markdown is a free, source-available Markdown editor for **Windows, macOS and Linux**. Write directly in the formatted document, edit the Markdown source or work in both views side by side.

Click a LaTeX equation, Mermaid diagram, OpenUI block or HTML merged-cell table to edit its source. Export Markdown to Word (DOCX), PDF, LaTeX or HTML, or turn scanned PDFs into Markdown with local OCR. Editing and conversion work offline. Rabbit is written in Rust.

[**Download the latest release**](https://github.com/BangBangLab/Rabbit-Markdown/releases/latest) · [Gitee installers](https://gitee.com/anbang_wang/Rabbit/releases) · [Choose a package](#download-and-install) · [Keyboard shortcuts](#editing-and-navigation) · [Build from source](#build-from-source) · [![Cross-platform tests](https://github.com/BangBangLab/Rabbit-Markdown/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/BangBangLab/Rabbit-Markdown/actions/workflows/ci.yml) · [![License: MITNC-1.1](https://img.shields.io/badge/License-MITNC--1.1-red.svg)](LICENSE)

![Rabbit Markdown editor showing a research note with a checklist, an equation and a code block](assets/screenshots/editor-en.png)

## Getting started

On a fresh installation of Rabbit 1.0.4, the editor opens its own guides folder. Open a document with `Ctrl + O` and save with `Ctrl + S`. When you edit a bundled example, Rabbit prompts you to save a copy. You can also drag a folder onto the window to work with your own files.

In 1.0.4, use the gear button and select **Preferences → Appearance → Interface language** to switch between English, Simplified Chinese, Japanese, Korean, French, German, Italian and Ukrainian. The change takes effect immediately. The bundled [quick start](assets/guide.md), [user guide](docs/使用指南.md), [shortcut reference](docs/快捷键.md) and sample documents remain in Chinese.

[View the preferences dialog](assets/screenshots/settings-en.png)

## Editing and navigation

Use `⌘` in place of `Ctrl` for most shortcuts on macOS.

| To | Action |
| --- | --- |
| Insert a table, diagram or table of contents | Type `/` on an empty line and search by name. |
| Find a command | Press `Ctrl + Shift + P` and type part of its name. |
| Edit the Markdown source | Press `Ctrl + /` to switch views or `Ctrl + Shift + /` to show both. Both panes support editing and share scrolling and undo history. |
| Reorganize a document | Drag headings in the outline to move entire sections. Insert `[TOC]` to create a table of contents that follows your headings. |
| Edit a table | Paste cells from a spreadsheet and use `Tab` to move between cells. For complex merged headers, insert an HTML `<table>` with `colspan` and `rowspan` — click any cell to edit source with live preview. [View example](assets/screenshots/html-table.png) |
| Work with code | Click the language name to change highlighting. Click the arrow next to it to collapse or expand just that block. Source view always shows the code. |
| Adjust the page | Open **Text width** in the status bar. Drag the slider or choose Auto, Reading, Wide or Full. Choose one of six accent colors under **Preferences → Appearance** — the interface logo adapts to the active color theme and light/dark mode. |

![Rendered Markdown and editable source side by side](assets/screenshots/split-en.png)

## LaTeX math, Mermaid diagrams and OpenUI

Write inline math with `$x^2$` or `\(x^2\)` and display math with `$$x^2$$` or `\[x^2\]`. In a formula, type `\fr` and press `Tab` to insert a fraction. Press `Tab` again to move between its arguments.

Choose a Mermaid template for a flowchart, sequence diagram, mind map or Gantt chart, or render declarative **OpenUI Lang** (`openui` / `openui-lang`) dashboards, charts, tables and forms completely offline in pure Rust. You can zoom in on diagrams, equations and OpenUI blocks, copy them or save them as SVG. [View OpenUI example](assets/screenshots/openui.png)

## Convert Markdown to Word, PDF, HTML and LaTeX

| Task | What Rabbit does |
| --- | --- |
| Collaborate in Word | Export DOCX with tables, images, links and task checkboxes. Supported equations remain editable in Word. |
| Print or share | Preview paper size, margins, headers and page numbers. Export a PDF with bookmarks, searchable text and vector diagrams, or a standalone HTML file. |
| Prepare a paper | Export LaTeX for XeLaTeX with math and multipage tables. |
| Process a collection | Convert files in batches, split a long document by section or size, or bundle Markdown and linked local images into a ZIP. |

Compare the same sample in [Markdown](docs/examples/研究笔记.md), [Word](docs/examples/研究笔记.docx), [PDF](docs/examples/研究笔记.pdf), [LaTeX](docs/examples/研究笔记.tex) and [HTML](docs/examples/研究笔记.html).

## Import Word documents and PDFs as Markdown

Open a DOCX file or select pages from a PDF to convert them to Markdown. For scanned PDFs, photos and multipage TIFFs, run OCR locally and compare the text with the original images. Rabbit also imports LaTeX, HTML, EPUB, ODT, spreadsheets and presentations.

Check complex columns, OCR, equations, tracked changes and custom macros after conversion. [Conversion tests in Chinese](docs/格式转换验证.md)

## Editing large Markdown files offline

Rabbit reads large UTF-8 documents in pages, lays out the visible text first and builds an index in the background. If another application changes the file, review the differences side by side before merging.

In a [published benchmark](docs/性能测试.md) on Windows with a Ryzen 7 8845HS and 32 GiB RAM, Rabbit 1.0.1 laid out the first screen of an **8 GiB** test file in **6.82 ms** in single view and **7.85 ms** in split view. These warm, offscreen timings exclude process startup, GPU drawing and full indexing.

Editing, conversion, diagrams and OCR run locally without a browser, Node.js, Office, Pandoc or a cloud OCR service. Manage recent files, reading positions and draft recovery in **Preferences → Files & recovery**.

**Remote images are off by default.** Choose **View options** to load one image or allow images for the current document. **Preferences → Images → Load remote images on demand** requests images from their hosts after they stay in view briefly. To keep an offline copy, hold `Ctrl`, click a loaded image, choose **Make local** and save the document.

## Download and install

[GitHub](https://github.com/BangBangLab/Rabbit-Markdown/releases/tag/v1.0.6) hosts every installer and portable archive for v1.0.6. The [Gitee mirror](https://gitee.com/anbang_wang/Rabbit/releases) carries the latest MSI, PKG and DEB files. Choose one file for your computer. Most Intel and AMD PCs use **AMD64**. Apple Silicon and Snapdragon PCs use **ARM64**. Choose **x86** for 32-bit systems only. Use a 64-bit build for multi-gigabyte files.

| System | Processor | Installer | Portable archive |
| --- | --- | --- | --- |
| Windows | AMD64 (64-bit Intel / AMD) | [EXE setup](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-amd64-setup.exe) · [MSI](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-amd64.msi) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-amd64.zip) |
| Windows | x86 (32-bit) | [EXE setup](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-x86-setup.exe) · [MSI](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-x86.msi) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-x86.zip) |
| Windows | ARM64 | [EXE setup](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-arm64-setup.exe) · [MSI](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-arm64.msi) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-windows-arm64.zip) |
| macOS | Apple Silicon (M series) | [DMG](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-arm64.dmg) · [PKG](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-arm64.pkg) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-arm64.zip) |
| macOS | Intel | [DMG](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-amd64.dmg) · [PKG](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-amd64.pkg) | [ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-macos-amd64.zip) |
| Linux | AMD64 (64-bit Intel / AMD) | [DEB](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-amd64.deb) | [TAR.GZ](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-amd64.tar.gz) |
| Linux | ARM64 | [DEB](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-arm64.deb) | [TAR.GZ](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-arm64.tar.gz) |
| Linux | x86 (32-bit) | [DEB](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-x86.deb) | [TAR.GZ](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-linux-x86.tar.gz) |

- **Windows** — Run the EXE or MSI. For the portable edition, extract the entire ZIP and open `Rabbit.exe`.
- **macOS** — Open the DMG and drag Rabbit to Applications, or run the PKG. macOS 12 or later is recommended.
- **Linux** — Install the DEB on Ubuntu 24.04 or a compatible system with glibc 2.39 and the desktop libraries. For a portable install, extract the TAR.GZ, enter the `Rabbit` directory and run `./rabbit`.

Keep the included fonts and OCR models with the application. The Windows downloads are unsigned. The macOS app is signed locally and has not been notarized by Apple. Your operating system may show a security warning. Verify the source and compare your download with [SHA256SUMS.txt](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/SHA256SUMS.txt) using `Get-FileHash` on Windows, `shasum -a 256` on macOS or `sha256sum` on Linux.

**Default editor** — The Windows installer and the first standalone launch of the installed macOS and Linux editions offer to make Rabbit the default Markdown editor. Clear the checkbox to keep your current choice. Windows asks for confirmation in Default apps. You can revisit this under **Preferences → App & updates**.

**Updates** — Open **Preferences → App & updates → Check for updates**. Choose **Update and restart** and follow your system’s prompts, or choose **Download only**. Starting with 1.0.3, Rabbit tries Gitee first. After the GitHub repository was renamed, 1.0.3 needs Gitee for in-app updates. From 1.0.4 onward, Rabbit can fall back to the new GitHub address. For versions up to 1.0.2, save your work, quit Rabbit and install the latest package manually. You can also follow these steps if the update check fails.

## Command line

Use `rabbit-cli` to convert Markdown to PDF, extract a PDF page as Markdown or split a document into HTML files by heading. Run these examples from the extracted portable directory. Use `.\rabbit-cli.exe` on Windows or `./Rabbit.app/Contents/MacOS/rabbit-cli` on macOS.

```sh
./rabbit-cli convert "docs/examples/研究笔记.md" "notes.pdf"
./rabbit-cli convert "notes.pdf" "page-two.md" --pages 2 --pdf-mode text
./rabbit-cli split "docs/examples/城市里的自然观察.md" "field-notes" html --level 2
```

See the [CLI reference in Chinese](docs/使用指南.md#命令行) for batch conversion, packaging and performance tests.

## Build from source

Download the [v1.0.6 source ZIP](https://github.com/BangBangLab/Rabbit-Markdown/releases/download/v1.0.6/Rabbit-1.0.6-source.zip) or clone the repository. Install [Rust](https://rustup.rs/) 1.100 or later and the platform toolchain. Use Visual Studio C++ Build Tools and the Windows SDK on Windows, Xcode Command Line Tools on macOS, or GCC and the desktop libraries on Linux. The repository includes the OCR models. See the [development guide in Chinese](docs/开发指南.md) for font setup and tests.

```sh
git clone https://github.com/BangBangLab/Rabbit-Markdown.git
cd Rabbit-Markdown
cargo build --release --locked --bins
cargo run --release --locked --bin rabbit
```

To build just the converter, run `cargo build --release --locked --no-default-features --bin rabbit-cli`. See the [packaging guide in Chinese](docs/发行说明.md) for platform requirements.

## License

Rabbit is available under the [MIT + No Capture License (`MITNC-1.1`)](LICENSE) ([upstream specification](https://github.com/the-shop/mitnc)), a source-available license (`LicenseRef-MITNC-1.1`, not OSI Open Source). Anyone who is not an Excluded Party may freely use, copy, modify, merge, publish, distribute, sublicense and sell copies (including commercial use), while retaining the copyright notice, full license text and identifiers in all copies or substantial portions. All rights — including text and data mining rights — are reserved against Excluded Parties as defined in Section 2 of [`LICENSE`](LICENSE). [Third-party components and fonts](licenses/README.md) and [OCR models](models/README.md) retain their own licenses.
