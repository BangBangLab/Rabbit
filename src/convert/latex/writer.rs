//! XeLaTeX emission. Generated links use reversible ASCII identifiers.
use super::{language, table};
use crate::{
    media::{self, Artwork},
    storage,
};
use anyhow::{Context, Result};
use md2star_rs::ast::{self, Block, Inline};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write as _,
    path::Path,
};

// hyperref's named destinations are byte strings in several PDF backends.
// Reversible ASCII keys keep Chinese and punctuation out of TeX control syntax.
fn label_key(id: &str) -> String {
    let mut key = String::from("rabbit-");
    for b in id.bytes() {
        let _ = write!(key, "{b:02x}");
    }
    key
}

fn esc(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars() {
        match c {
            '\\' => result.push_str(r"\textbackslash{}"),
            '~' => result.push_str(r"\textasciitilde{}"),
            '^' => result.push_str(r"\textasciicircum{}"),
            '&' | '$' | '%' | '#' | '_' | '{' | '}' => {
                result.push('\\');
                result.push(c);
            }
            _ => result.push(c),
        }
    }
    result
}

struct Writer<'a> {
    base: crate::assets::Resolver<'a>,
    output: &'a Path,
    notes: &'a mut Vec<String>,
    assets: usize,
    definitions: HashMap<String, Vec<Block>>,
    written_notes: HashSet<String>,
    toc: bool,
    multirow: bool,
    in_note: bool,
    in_cell: bool,
    ordered: usize,
}
impl Writer<'_> {
    fn asset(
        &mut self,
        image: Result<Artwork>,
        fallback: &str,
        markup: Option<String>,
    ) -> Result<String> {
        let art = match image {
            Ok(a) => a,
            Err(e) => {
                self.notes.push(e.to_string());
                return Ok(format!(r"\texttt{{{}}}", esc(fallback)));
            }
        };
        let png = match markup {
            Some(src) => art.editable_png(&src)?,
            None => art.png()?,
        };
        let dir = crate::assets::folder(storage::parent(self.output))
            .context("无法创建 LaTeX 图片目录")?;
        // Volume numbers are unique inside an export. Give each volume
        // its own prefix even when several are written at the same time.
        let volume = self
            .output
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("part-"))
            .filter(|s| s.len() == 5 && s.bytes().all(|c| c.is_ascii_digit()));
        let filename = loop {
            self.assets += 1;
            let name = match volume {
                Some(n) => format!("figure-{n}-{:03}.png", self.assets),
                None => format!("figure-{:03}.png", self.assets),
            };
            let path = dir.join(&name);
            if path.exists() {
                if path.symlink_metadata()?.file_type().is_file()
                    && path.metadata()?.len() == png.len() as u64
                    && std::fs::read(&path)? == png
                {
                    break name;
                }
                continue;
            }
            let mut temp = tempfile::NamedTempFile::new_in(&dir)?;
            std::io::Write::write_all(&mut temp, &png)?;
            match temp.persist_noclobber(&path) {
                Ok(_) => break name,
                Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        };
        let w = (art.size[0] * 0.75).clamp(5., 425.);
        Ok(format!(
            r"\includegraphics[width={w:.1}pt,height=0.65\textheight,keepaspectratio]{{rabbit-assets/{filename}}}"
        ))
    }
    fn inline(&mut self, content: &[Inline]) -> Result<String> {
        let mut out = String::new();
        let mut marked = false;
        let mut underlined = false;
        for x in content {
            match x {
                Inline::Text(s) => out.push_str(&esc(s)),
                Inline::SoftBreak => out.push(' '),
                Inline::HardBreak => out.push_str(if self.in_cell {
                    r"\newline{}"
                } else {
                    "\\\\\n"
                }),
                Inline::Code(s) => out.push_str(&format!(r"\texttt{{{}}}", esc(s))),
                Inline::Strong(s)
                | Inline::Emph(s)
                | Inline::Strikeout(s)
                | Inline::Superscript(s)
                | Inline::Subscript(s)
                | Inline::InlineNote(s) => {
                    let command = match x {
                        Inline::Strong(_) => "textbf",
                        Inline::Emph(_) => "emph",
                        Inline::Strikeout(_) => "sout",
                        Inline::Superscript(_) => "textsuperscript",
                        Inline::Subscript(_) => "textsubscript",
                        _ => "footnote",
                    };
                    out.push_str(&format!("\\{command}{{{}}}", self.inline(s)?));
                }
                Inline::Link { text, url, .. } => {
                    let label = self.inline(text)?;
                    if let Some(id) = url.strip_prefix('#') {
                        let key = label_key(&crate::syntax::decode_fragment(id));
                        out.push_str(&format!(r"\hyperref[{key}]{{{label}}}"));
                    } else if crate::convert::safe_link(url) {
                        out.push_str(&format!(r"\href{{{}}}{{{label}}}", esc(url)));
                    } else {
                        out.push_str(&label);
                    }
                }
                Inline::Image(i) => out.push_str(&self.asset(
                    media::picture(&i.src, self.base),
                    &i.alt_text(),
                    None,
                )?),
                Inline::Math { display, tex } => {
                    if *display {
                        if self.in_cell {
                            out.push_str(&format!("$\\displaystyle {}$", tex.trim()));
                        } else {
                            out.push_str(&format!("\\[\n{}\n\\]", tex.trim()));
                        }
                    } else {
                        out.push_str(&format!("${}$", tex.trim()));
                    }
                }
                Inline::Cite(c) => out.push_str(&esc(&ast::cite_text(c))),
                Inline::FootnoteRef(s) => {
                    let key = label_key(s);
                    if self.written_notes.contains(s) {
                        write!(out, r"\textsuperscript{{\ref{{rfn-{key}}}}}")?;
                    } else if !self.in_note
                        && let Some(blocks) = self.definitions.remove(s)
                    {
                        self.written_notes.insert(s.clone());
                        let mut note = String::new();
                        self.in_note = true;
                        self.blocks(&blocks, &mut note)?;
                        self.in_note = false;
                        write!(out, r"\footnote{{\label{{rfn-{key}}}{}}}", note.trim())?;
                    } else {
                        write!(out, r"\textsuperscript{{[{}]}}", esc(s))?;
                    }
                }
                Inline::RawHtml(s)
                    if matches!(s.to_ascii_lowercase().as_str(), "<br>" | "<br/>" | "<br />") =>
                {
                    out.push_str(if self.in_cell {
                        r"\newline{}"
                    } else {
                        "\\\\\n"
                    })
                }
                Inline::RawHtml(s) if !marked && s == "<mark>" => {
                    out.push_str(r"\RabbitMark{");
                    marked = true;
                }
                Inline::RawHtml(s) if marked && s == "</mark>" => {
                    out.push('}');
                    marked = false;
                }
                Inline::RawHtml(s) if !underlined && s == "<u>" => {
                    out.push_str(r"\underline{");
                    underlined = true;
                }
                Inline::RawHtml(s) if underlined && s == "</u>" => {
                    out.push('}');
                    underlined = false;
                }
                Inline::RawHtml(_) => {}
            }
        }
        if marked {
            out.push('}');
        }
        if underlined {
            out.push('}');
        }
        Ok(out)
    }
    fn blocks(&mut self, blocks: &[Block], out: &mut String) -> Result<()> {
        for (index, block) in blocks.iter().enumerate() {
            match block {
                Block::Heading {
                    level,
                    content,
                    attr,
                } => {
                    let cmd = match level {
                        1 => "section",
                        2 => "subsection",
                        3 => "subsubsection",
                        4 => "paragraph",
                        _ => "subparagraph",
                    };
                    if !self.in_note {
                        // A following code block may itself request a page break.
                        // Reserve its first lines before typesetting the heading.
                        let space = match blocks.get(index + 1) {
                            Some(Block::CodeBlock { code, .. }) => {
                                code.lines().take(12).count() + 7
                            }
                            Some(Block::Figure(_) | Block::Mermaid { .. }) => 12,
                            _ => 6,
                        };
                        writeln!(out, r"\Needspace{{{space}\baselineskip}}")?;
                    }
                    let star = if self.toc { "" } else { "*" };
                    write!(out, "\\{cmd}{star}{{{}}}", self.inline(content)?)?;
                    if let Some(id) = &attr.id {
                        write!(out, r"\label{{{}}}", label_key(id))?;
                    }
                    out.push('\n');
                }
                Block::Paragraph(s) => writeln!(out, "{}", self.inline(s)?)?,
                Block::CodeBlock {
                    lang: Some(lang),
                    code,
                    ..
                } if matches!(lang.as_str(), "math" | "latex" | "tex" | "katex") => {
                    writeln!(out, "\\[\n{}\n\\]", code.trim())?
                }
                Block::CodeBlock {
                    lang: Some(lang),
                    code,
                    ..
                } if ["openui", "openui-lang", "oui"]
                    .iter()
                    .any(|token| lang.eq_ignore_ascii_case(token)) =>
                {
                    let img = self.asset(
                        media::openui(code, false),
                        code,
                        Some(media::openui_markup(code)),
                    )?;
                    writeln!(out, "\\begin{{center}}\n{img}\n\\end{{center}}")?;
                }
                Block::CodeBlock { code, lang, .. } => {
                    // Keep short snippets together and allow long listings to
                    // flow across pages. Line wrapping is visual only.
                    let space = (code.lines().take(12).count() + 2).min(14);
                    writeln!(out, r"\Needspace{{{space}\baselineskip}}")?;
                    if let Some(lang) = lang.as_deref().and_then(language) {
                        writeln!(out, "% language={lang}")?;
                    }
                    let env = if code.contains(r"\end{Verbatim}") {
                        "RabbitCode"
                    } else {
                        "Verbatim"
                    };
                    let end = format!(r"\end{{{env}}}");
                    if code.contains(&end) {
                        self.notes.push(
                            "代码中包含与 LaTeX 环境重名的结束命令，已在命令后补空格。".into(),
                        );
                    }
                    writeln!(
                        out,
                        "\\begin{{{env}}}\n{}\n{end}",
                        code.strip_suffix('\n')
                            .unwrap_or(code)
                            .replace(&end, &format!("\\end {{{env}}}"))
                    )?;
                }
                Block::Figure(i) => {
                    let img = self.asset(media::picture(&i.src, self.base), &i.alt_text(), None)?;
                    writeln!(out, "\\begin{{center}}\n{img}\n\\end{{center}}")?;
                }
                Block::Mermaid { code, .. } => {
                    let img = self.asset(
                        media::diagram(code, false),
                        code,
                        Some(media::diagram_markup(code)),
                    )?;
                    writeln!(out, "\\begin{{center}}\n{img}\n\\end{{center}}")?;
                }
                Block::BlockQuote(content) => {
                    out.push_str("\\begin{quote}\n");
                    self.blocks(content, out)?;
                    out.push_str("\\end{quote}\n");
                }
                Block::List {
                    items,
                    ordered,
                    start,
                } => {
                    let env = if *ordered { "enumerate" } else { "itemize" };
                    writeln!(out, "\\begin{{{env}}}")?;
                    if *ordered {
                        if *start > 1
                            && let Some(name) =
                                ["enumi", "enumii", "enumiii", "enumiv"].get(self.ordered)
                        {
                            writeln!(out, r"\setcounter{{{name}}}{{{}}}", start - 1)?;
                        }
                        self.ordered += 1;
                    }
                    out.push_str("\\setlength{\\itemsep}{0.15em}\\setlength{\\parskip}{0pt}\\setlength{\\parsep}{0pt}\n");
                    for item in items {
                        let prefix = match item.task {
                            Some(true) => r"[$\boxtimes$]",
                            Some(false) => r"[$\square$]",
                            None => "",
                        };
                        write!(out, "\\item{prefix} ")?;
                        self.blocks(&item.content, out)?;
                    }
                    writeln!(out, "\\end{{{env}}}")?;
                    if *ordered {
                        self.ordered -= 1;
                    }
                }
                Block::Table {
                    headers,
                    rows,
                    caption,
                    aligns,
                    ..
                } => {
                    let spec = table::spec(aligns, headers.len());
                    // The unstarred xltabular reuses the rows up to \endhead
                    // on each page without duplicating source table cells.
                    let env = if self.in_note || self.in_cell {
                        "tabularx"
                    } else {
                        "xltabular"
                    };
                    writeln!(
                        out,
                        "\\begin{{{env}}}{{\\linewidth}}{{|{spec}}}\n\\hline\n\\rowcolor{{RabbitTint}}"
                    )?;
                    for (index, row) in std::iter::once(headers).chain(rows).enumerate() {
                        for (j, cell) in row.iter().enumerate() {
                            if j > 0 {
                                out.push_str(" & ");
                            }
                            let previous = std::mem::replace(&mut self.in_cell, true);
                            let text = self.inline(cell)?;
                            self.in_cell = previous;
                            if index == 0 {
                                write!(out, "\\textbf{{{text}}}")?;
                            } else {
                                out.push_str(&text);
                            }
                        }
                        out.push_str(" \\\\\n\\hline\n");
                        if index == 0 && env == "xltabular" {
                            out.push_str("\\endhead\n");
                        }
                    }
                    writeln!(out, r"\end{{{env}}}")?;
                    if !caption.is_empty() {
                        writeln!(out, "{}", self.inline(caption)?)?;
                    }
                }
                Block::Div { content, .. } | Block::Notes(content) => self.blocks(content, out)?,
                Block::ThematicBreak => out.push_str("\\noindent\\rule{\\linewidth}{0.4pt}\n"),
                Block::FootnoteDef { .. } => continue,
                Block::RawHtml(s) if s.trim() == crate::syntax::TOC_BLOCK => {
                    out.push_str("\\tableofcontents\n")
                }
                Block::RawHtml(s) if crate::syntax::page_break(s) => out.push_str("\\newpage\n"),
                Block::RawHtml(s) if crate::html_table::is_table_html(s) => {
                    match crate::html_table::parse(s) {
                        Ok(tbl) => self.html_table(&tbl, out)?,
                        Err(e) => {
                            self.notes.push(e.to_string());
                            if let Ok(text) = htmd::convert(s) {
                                writeln!(out, "{}", esc(&text))?;
                            }
                        }
                    }
                }
                Block::RawHtml(s) => {
                    if let Ok(text) = htmd::convert(s) {
                        writeln!(out, "{}", esc(&text))?;
                    }
                }
            }
            out.push('\n');
        }
        Ok(())
    }

    fn html_table(&mut self, table: &crate::html_table::HtmlTable, out: &mut String) -> Result<()> {
        use crate::html_table::{RowSection, to_ast_inlines};
        use md2star_rs::ast::Align;

        if table.has_spans() && table.cells.iter().any(|c| c.rowspan > 1) {
            self.multirow = true;
        }
        let aligns = vec![Align::Default; table.cols];
        let spec = table::spec(&aligns, table.cols);
        let env = if self.in_note || self.in_cell || table.has_spans() {
            "tabularx"
        } else {
            "xltabular"
        };
        let grid = table.grid();
        writeln!(out, "\\begin{{{env}}}{{\\linewidth}}{{|{spec}}}\n\\hline")?;
        for (r, grid_row) in grid.iter().enumerate() {
            let mut c = 0;
            let mut first = true;
            let all_header = table.row_sections.get(r) == Some(&RowSection::Head);
            if all_header
                && !table
                    .cells
                    .iter()
                    .any(|cell| cell.row < r && cell.row + cell.rowspan > r)
            {
                writeln!(out, "\\rowcolor{{RabbitTint}}")?;
            }
            while c < table.cols {
                if !first {
                    out.push_str(" & ");
                }
                first = false;
                if let Some(idx) = grid_row[c] {
                    let cell = &table.cells[idx];
                    if cell.col == c {
                        let span = cell.colspan.min(table.cols - c).max(1);
                        let inner = if cell.row == r {
                            let previous = std::mem::replace(&mut self.in_cell, true);
                            let inlines = to_ast_inlines(&cell.runs);
                            let mut text = self.inline(&inlines)?;
                            self.in_cell = previous;
                            if cell.header {
                                text = format!("\\textbf{{{text}}}");
                            }
                            if cell.rowspan > 1 {
                                format!("\\multirow{{{}}}{{*}}{{{text}}}", cell.rowspan)
                            } else {
                                text
                            }
                        } else {
                            String::new()
                        };
                        if span > 1 {
                            let align_ch = match cell.effective_align() {
                                Align::Center => 'c',
                                Align::Right => 'r',
                                _ => 'l',
                            };
                            let col_spec = if c == 0 {
                                format!("|{align_ch}|")
                            } else {
                                format!("{align_ch}|")
                            };
                            write!(out, "\\multicolumn{{{span}}}{{{col_spec}}}{{{inner}}}")?;
                        } else {
                            out.push_str(&inner);
                        }
                        c += span;
                        continue;
                    }
                }
                c += 1;
            }
            out.push_str(" \\\\\n");
            // Draw \cline only under columns whose cell ends on this row (not cutting rowspan cells).
            let mut start = None;
            let mut full_line = true;
            for (col, slot) in grid_row.iter().enumerate() {
                let continues = slot.is_some_and(|idx| {
                    let cell = &table.cells[idx];
                    r + 1 < cell.row + cell.rowspan
                });
                if continues {
                    full_line = false;
                    if let Some(s) = start.take() {
                        write!(out, "\\cline{{{}-{}}}", s + 1, col)?;
                    }
                } else if start.is_none() {
                    start = Some(col);
                }
            }
            if full_line {
                out.push_str("\\hline\n");
            } else {
                if let Some(s) = start {
                    write!(out, "\\cline{{{}-{}}}", s + 1, table.cols)?;
                }
                out.push('\n');
            }
        }
        writeln!(out, r"\end{{{env}}}")?;
        if let Some(caption) = &table.caption {
            let inlines = to_ast_inlines(caption);
            writeln!(out, "{}", self.inline(&inlines)?)?;
        }
        Ok(())
    }
}
pub fn write(
    doc: &ast::Document,
    base: crate::assets::Resolver<'_>,
    target: &Path,
    notes: &mut Vec<String>,
) -> Result<String> {
    let mut writer = Writer {
        base,
        output: target,
        notes,
        assets: 0,
        definitions: doc
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::FootnoteDef { label, content } => Some((label.clone(), content.clone())),
                _ => None,
            })
            .collect(),
        written_notes: HashSet::new(),
        toc: doc
            .blocks
            .iter()
            .any(|b| matches!(b,Block::RawHtml(t) if t.trim() == crate::syntax::TOC_BLOCK)),
        multirow: false,
        in_note: false,
        in_cell: false,
        ordered: 0,
    };
    let mut out = String::from(
        r#"% !TeX program = xelatex
\documentclass[UTF8,11pt]{ctexart}
\usepackage[a4paper,margin=25mm]{geometry}
\usepackage[table]{xcolor}
\usepackage{amsmath,amssymb,graphicx,xltabular,fvextra,needspace,hyperref}
\usepackage[normalem]{ulem}
\definecolor{RabbitInk}{HTML}{23283E}
\definecolor{RabbitLink}{HTML}{5949B1}
\definecolor{RabbitYellow}{HTML}{FFEFAC}
\definecolor{RabbitTint}{HTML}{F0F2F9}
\definecolor{RabbitGrid}{HTML}{C2C8DB}
\arrayrulecolor{RabbitGrid}
\renewcommand{\arraystretch}{1.14}
\fvset{breaklines=true,breakanywhere=true,breaksymbolleft={},breaksymbolright={},breakanywheresymbolpre={},fontsize=\small,formatcom=\color{RabbitInk}}
\DefineVerbatimEnvironment{RabbitCode}{Verbatim}{}
\DeclareRobustCommand{\RabbitMark}[1]{\begingroup\setlength{\fboxsep}{1.5pt}\colorbox{RabbitYellow}{#1}\endgroup}
\hypersetup{colorlinks=true,linkcolor=RabbitLink,urlcolor=RabbitLink}
\ctexset{
  section={format=\Large\bfseries\raggedright\color{RabbitInk},beforeskip=1.1em,afterskip=.5em},
  subsection={format=\large\bfseries\raggedright\color{RabbitInk},beforeskip=.85em,afterskip=.35em},
  subsubsection={beforeskip=.7em,afterskip=.3em}
}
\pagestyle{plain}
\raggedbottom
\setlength{\parindent}{0pt}
\setlength{\parskip}{0.4em}
\setlength{\emergencystretch}{1.5em}
\begin{document}

"#,
    );
    if writer.toc
        && let Some(at) = out.find(r"\begin{document}")
    {
        out.insert_str(
            at,
            "\\setcounter{tocdepth}{5}\n\\setcounter{secnumdepth}{-1}\n",
        );
    }
    if let Some(title) = &doc.meta.title {
        writeln!(out, "\\section*{{{}}}\n", esc(title))?;
    }
    writer.blocks(&doc.blocks, &mut out)?;
    if writer.multirow
        && let Some(at) = out.find(r"\usepackage{amsmath")
    {
        out.insert_str(at, "\\usepackage{multirow}\n");
    }
    for block in &doc.blocks {
        if let Block::FootnoteDef { label, content } = block
            && !writer.written_notes.contains(label)
        {
            write!(out, "[{}] ", esc(label))?;
            writer.blocks(content, &mut out)?;
        }
    }
    out.push_str("\\end{document}\n");
    if writer.assets > 0 {
        writer
            .notes
            .push("配图保存在同目录的 rabbit-assets 文件夹，请和 .tex 一起移动。".into());
    }
    Ok(out)
}
