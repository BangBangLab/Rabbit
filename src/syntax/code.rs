//! Lightweight, line-oriented code scanning. The viewport only needs a
//! small lexical state at the start of each visible row.
use std::ops::Range;
mod lex;
pub use lex::{State, Tone, scan};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grammar {
    #[default]
    Generic,
    Plain,
    Rust,
    Python,
    JavaScript,
    TypeScript,
    C,
    Cpp,
    CSharp,
    Go,
    Java,
    Kotlin,
    Swift,
    Shell,
    Powershell,
    Sql,
    Json,
    Yaml,
    Toml,
    Markup,
    Css,
    Markdown,
    Lua,
    R,
    Ruby,
    Php,
    Diff,
    Mermaid,
    OpenUi,
    Tex,
}

pub struct Language {
    pub tag: &'static str,
    pub name: &'static str,
    pub aliases: &'static str,
    pub grammar: Grammar,
}

macro_rules! languages {
    ($($tag:literal, $name:literal, $aliases:literal, $grammar:ident;)*) => {
        pub const LANGUAGES: &[Language] = &[
            $(Language { tag: $tag, name: $name, aliases: $aliases, grammar: Grammar::$grammar },)*
        ];
    };
}

languages! {
    "", "不标记语言", "代码 自动 default", Generic;
    "text", "纯文本", "txt plaintext plain 无高亮", Plain;
    "rust", "Rust", "rs", Rust;
    "python", "Python", "py py3 python3", Python;
    "javascript", "JavaScript", "js jsx mjs cjs node nodejs", JavaScript;
    "typescript", "TypeScript", "ts tsx mts", TypeScript;
    "java", "Java", "", Java;
    "c", "C", "h", C;
    "cpp", "C++", "c++ cxx hpp cc", Cpp;
    "csharp", "C#", "cs c# dotnet", CSharp;
    "go", "Go", "golang", Go;
    "kotlin", "Kotlin", "kt kts", Kotlin;
    "swift", "Swift", "", Swift;
    "html", "HTML", "htm vue svelte", Markup;
    "css", "CSS", "scss less", Css;
    "xml", "XML", "svg xhtml", Markup;
    "json", "JSON", "jsonc json5", Json;
    "yaml", "YAML", "yml", Yaml;
    "toml", "TOML", "ini", Toml;
    "sql", "SQL", "postgresql mysql sqlite pgsql", Sql;
    "bash", "Bash / Shell", "shell sh zsh console shellscript", Shell;
    "powershell", "PowerShell", "ps1 pwsh ps", Powershell;
    "markdown", "Markdown", "md", Markdown;
    "php", "PHP", "", Php;
    "ruby", "Ruby", "rb", Ruby;
    "lua", "Lua", "", Lua;
    "r", "R", "rscript", R;
    "diff", "Diff", "patch 写入 删除 差异", Diff;
    "mermaid", "Mermaid 图表", "流程图 时序图", Mermaid;
    "openui", "OpenUI 界面", "openui-lang oui 界面 卡片 看板", OpenUi;
    "math", "LaTeX 公式", "latex katex tex 数学", Tex;
}

pub fn language(token: &str) -> Option<&'static Language> {
    let token = token.split([',', '{']).next().unwrap_or(token);
    LANGUAGES.iter().find(|entry| {
        entry.tag.eq_ignore_ascii_case(token)
            || entry
                .aliases
                .split_ascii_whitespace()
                .any(|alias| alias.eq_ignore_ascii_case(token))
    })
}
pub fn grammar(token: &str) -> Grammar {
    language(token).map_or(Grammar::Generic, |lang| lang.grammar)
}

/// Return the language token only. Editing it must leave the fence,
/// indentation, syntax attributes and document line endings intact.
pub fn header(line: &str) -> Option<Range<usize>> {
    let trimmed = line.trim_start();
    let &ch = trimmed.as_bytes().first()?;
    if !matches!(ch, b'`' | b'~') {
        return None;
    }
    let fence = trimmed.bytes().take_while(|&c| c == ch).count();
    if fence < 3 || ch == b'`' && trimmed[fence..].contains('`') {
        return None;
    }
    let info = trimmed[fence..].trim_start();
    let start = line.len() - info.len();
    let part = if let Some(attrs) = info.strip_prefix('{') {
        let Some(class) = attrs.split_whitespace().find(|s| s.starts_with('.')) else {
            return Some(start..start);
        };
        let n = attrs.find(class)? + 2;
        &info[n..]
    } else {
        info
    };
    let n = part
        .find(|c: char| c.is_whitespace() || matches!(c, ',' | '}' | '{'))
        .unwrap_or(part.len());
    let start = line.len() - part.len();
    if part[..n].contains('=') || part[..n].starts_with(['"', '\'']) {
        return Some(start..start);
    }
    Some(start..start + n)
}

pub fn valid_tag(tag: &str) -> bool {
    tag.len() <= 48
        && tag
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-.+#".contains(&b))
}

impl Grammar {
    pub fn indent(self) -> &'static str {
        use Grammar::*;
        match self {
            Go => "\t",
            JavaScript | TypeScript | Json | Yaml | Shell | Css | Ruby | Lua | Markup | Mermaid
            | OpenUi => "  ",
            _ => "    ",
        }
    }
}

impl Tone {
    /// Shared colors for live editing and portable documents. Exported
    /// code always uses the palette for light paper.
    pub fn ink(self, dark: bool) -> u32 {
        use Tone::*;
        let (day, night) = match self {
            Plain => (0x373b50, 0xd8dbe9),
            Comment => (0x666b82, 0x9399af),
            Keyword => (0x604cc8, 0xb5a9ff),
            String | Added => (0x137457, 0x9cdbbc),
            Number => (0xad5328, 0xf2ba80),
            Function => (0x226aac, 0x81bffd),
            Type => (0x006d7e, 0x6dd2db),
            Variable => (0x93447e, 0xeba5da),
            Removed => (0xba3444, 0xff9096),
        };
        if dark { night } else { day }
    }
}

/// A line of (exclusive byte offset, RGB) pairs. Stop adding formatting
/// to huge examples so a single snippet cannot expand into millions of
/// Word runs, PDF tags or HTML spans. Always preserve the complete text.
pub fn runs(lang: &str, text: &str) -> Vec<Vec<(usize, u32)>> {
    const BUDGET: usize = 24_000;
    if text.len() > 512 * 1024 || lang.is_empty() {
        return vec![];
    }
    let grammar = grammar(lang);
    if matches!(grammar, Grammar::Plain | Grammar::Generic) {
        return vec![];
    }
    let mut count = 0;
    let mut state = State::Normal;
    let mut rows = vec![];
    for line in text.split('\n') {
        let mut row = vec![];
        let mut at = 0;
        scan(grammar, line, &mut state, |tone, s| {
            at += s.len();
            if count < BUDGET && !s.is_empty() {
                row.push((at, tone.ink(false)));
                count += 1;
            }
        });
        if count >= BUDGET || rows.len() >= BUDGET {
            return vec![];
        }
        rows.push(row);
    }
    rows
}
