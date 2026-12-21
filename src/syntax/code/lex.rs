use super::Grammar::{self, *};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Normal,
    Comment(&'static str),
    String(&'static str),
    Raw(u8),
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Plain,
    Keyword,
    String,
    Function,
    Number,
    Comment,
    Type,
    Variable,
    Added,
    Removed,
}

fn comment(lang: Grammar, text: &str) -> bool {
    match lang {
        Plain | Json | Markup | Css | Markdown | Diff => false,
        Python | Ruby | Toml | R | Shell | Powershell => text.starts_with('#'),
        Yaml => text.starts_with('#'),
        Sql | Lua => text.starts_with("--"),
        Tex => text.starts_with('%'),
        Mermaid => text.starts_with("%%"),
        OpenUi => text.starts_with("//") || text.starts_with('#'),
        Generic => text.starts_with("//") || text.starts_with("# ") || text.starts_with("-- "),
        Php => text.starts_with("//") || text.starts_with('#'),
        _ => text.starts_with("//"),
    }
}

fn block_comment(lang: Grammar, text: &str) -> Option<(&'static str, &'static str)> {
    let pair = match lang {
        Markup | Markdown => ("<!--", "-->"),
        Lua => ("--[[", "]]"),
        Powershell => ("<#", "#>"),
        Generic | Rust | JavaScript | TypeScript | C | Cpp | CSharp | Java | Go | Kotlin
        | Swift | Sql | Php | Css => ("/*", "*/"),
        _ => return None,
    };
    text.starts_with(pair.0).then_some(pair)
}

fn follows(word: &str, words: &str) -> bool {
    words.split_ascii_whitespace().any(|w| w == word)
}

fn keyword(lang: Grammar, w: &str) -> bool {
    if w.len() > 32 {
        return false;
    }
    let language = match lang {
        Plain | Diff | Markdown | Markup => return false,
        Json | Yaml | Toml => {
            return matches!(
                w,
                "true" | "false" | "null" | "yes" | "no" | "on" | "off" | "True" | "False" | "None"
            );
        }
        Tex => return w.starts_with('\\'),
        Mermaid => {
            return follows(
                w,
                "graph flowchart sequenceDiagram classDiagram erDiagram gantt timeline mindmap stateDiagram pie journey gitGraph quadrantChart requirementDiagram xychart block packet architecture kanban sankey participant actor Note note loop activate deactivate title subgraph end rect autonumber alt else opt par and section classDef class style linkStyle click direction",
            );
        }
        OpenUi => {
            return follows(w, "true false null Query Mutation Action");
        }
        Sql => {
            return follows(
                &w.to_ascii_lowercase(),
                "select distinct as from where having join inner cross left right outer with recursive union all on into insert ignore update set delete case when then else end and or null not is in like ilike between exists limit offset group by order desc asc create replace alter drop table view index primary key foreign references default values returning partition over count sum avg min max cast begin commit rollback constraint",
            );
        }
        Shell => {
            return follows(
                w,
                "source alias exit test local echo export eval exec read printf shift set unset if then fi else elif for in while do done until case esac function return break continue true false cd pwd",
            );
        }
        Powershell => {
            return follows(
                &w.to_ascii_lowercase(),
                "if else elseif for foreach while do until in function filter return break continue param begin process end default switch class try finally catch throw trap exit enum using data",
            );
        }
        Lua => {
            return follows(
                w,
                "and break do else elseif end false for function goto if in local nil not or repeat return then true until while",
            );
        }
        Python => {
            return follows(
                w,
                "as and assert async await break class continue def del elif else except finally for from global if import in is lambda nonlocal not or pass raise return try while with yield match case True False None",
            );
        }
        R => {
            return follows(
                w,
                "if else repeat while function for in next break TRUE FALSE NA NULL NaN Inf",
            );
        }
        Ruby => {
            return follows(
                w,
                "alias and begin break case class def defined do else elsif end ensure false for if in module next nil not or redo rescue retry return self super then true undef unless until when while yield",
            );
        }
        Css => {
            return follows(
                w,
                "important inherit initial auto none var calc rgb rgba url from to media supports",
            );
        }
        Rust => {
            "as async await crate const dyn enum extern false fn impl in let loop match mod move mut pub ref self Self static struct super trait true type union unsafe use where yield"
        }
        C => {
            "auto const inline register restrict signed static extern sizeof struct typedef enum union unsigned volatile"
        }
        Cpp => {
            "alignas auto class constexpr const consteval delete explicit extern false enum friend inline mutable namespace new noexcept nullptr operator override private protected public static struct sizeof template this true throw try catch typedef typename using virtual volatile default"
        }
        CSharp => {
            "as async await base bool class const delegate enum event extension finally get in interface internal is lock namespace new null object out override partial private public protected readonly ref sealed set static struct this throw try catch typeof using var virtual yield"
        }
        Go => {
            "chan const defer fallthrough func go import interface map package range select struct type var nil"
        }
        Java => {
            "abstract class enum extends final finally implements import instanceof interface native new package private protected public static super synchronized this throw throws transient try catch var volatile default record sealed"
        }
        Kotlin => {
            "as by class constructor data enum fun get import in init interface is null object open operator out override package private protected public sealed set super suspend this throw try typealias val var when"
        }
        Swift => {
            "as async await class enum extension func guard import in init internal let mutating nil open operator override private protocol public self static struct throws try var where"
        }
        Php => {
            "abstract array as catch class clone const echo enum extends final finally foreach function global implements include instanceof interface namespace new private protected public require static throw try use var yield"
        }
        JavaScript | TypeScript => {
            "as async await class const debugger default delete enum export extends finally from function import in instanceof interface let new of static super this throw try catch typeof undefined var with yield abstract declare implements keyof private protected public readonly type namespace is infer satisfies"
        }
        Generic => {
            "as async await class const def enum fn from function impl import in let match mod mut new None null pub self Some struct type use var"
        }
    };
    matches!(
        w,
        "if" | "else"
            | "for"
            | "while"
            | "return"
            | "break"
            | "continue"
            | "true"
            | "false"
            | "switch"
            | "case"
            | "do"
            | "null"
            | "default"
    ) || follows(w, language)
}

fn word(lang: Grammar, w: &str, after: &str) -> Tone {
    let next = after.trim_start();
    if matches!(lang, Json | Yaml | Css) && next.starts_with(':')
        || matches!(lang, Toml | Markup) && next.starts_with('=')
    {
        return Tone::Variable;
    }
    if lang == OpenUi {
        if w.starts_with('@') {
            return Tone::Function;
        }
        if w.starts_with('$') {
            return Tone::Variable;
        }
        if keyword(lang, w) {
            return Tone::Keyword;
        }
        if w.as_bytes().first().is_some_and(u8::is_ascii_uppercase) {
            return Tone::Type;
        }
        return Tone::Plain;
    }
    if w.starts_with('$') || matches!(lang, Python | Java | TypeScript) && w.starts_with('@') {
        return Tone::Variable;
    }
    if keyword(lang, w) {
        return Tone::Keyword;
    }
    if matches!(
        lang,
        Markup | Markdown | Tex | Mermaid | Css | Toml | Yaml | Json | Shell | Powershell
    ) {
        return Tone::Plain;
    }
    if matches!(
        w,
        "fn" | "int"
            | "uint"
            | "float"
            | "double"
            | "long"
            | "short"
            | "byte"
            | "void"
            | "char"
            | "bool"
            | "boolean"
            | "string"
            | "str"
            | "usize"
            | "isize"
            | "i8"
            | "i16"
            | "i32"
            | "i64"
            | "i128"
            | "u8"
            | "u16"
            | "u32"
            | "u64"
            | "u128"
            | "f32"
            | "f64"
            | "number"
            | "any"
            | "never"
            | "unknown"
    ) {
        return Tone::Type;
    }
    if next.starts_with('(') || (lang == Rust && next.starts_with('!')) {
        return Tone::Function;
    }
    if w.as_bytes().first().is_some_and(u8::is_ascii_uppercase) && !matches!(lang, Sql | R) {
        return Tone::Type;
    }
    Tone::Plain
}

fn string_end(text: &str, close: &str, escaping: bool) -> Option<usize> {
    let b = text.as_bytes();
    let mut at = 0;
    while at < b.len() {
        if b[at] == b'\\' && escaping {
            at += 2;
        } else if b[at..].starts_with(close.as_bytes()) {
            return Some(at + close.len());
        } else {
            at += 1;
        }
    }
    None
}
fn raw_end(text: &str, hashes: u8) -> Option<usize> {
    let n = usize::from(hashes);
    text.match_indices('"').find_map(|(i, _)| {
        let tail = text.as_bytes().get(i + 1..i + 1 + n)?;
        tail.iter().all(|b| *b == b'#').then_some(i + 1 + n)
    })
}

/// Classify a single line, emitting all of the input in source order.
/// Consumers may coalesce adjacent runs or just track the lexical state.
pub fn scan(lang: Grammar, s: &str, state: &mut State, mut emit: impl FnMut(Tone, &str)) {
    if lang == Plain || lang == Diff {
        let tone = if lang == Plain {
            Tone::Plain
        } else if s.starts_with('+') {
            Tone::Added
        } else if s.starts_with('-') {
            Tone::Removed
        } else if s.starts_with("@@") {
            Tone::Keyword
        } else {
            Tone::Plain
        };
        emit(tone, s);
        return;
    }
    if lang == Markdown && *state == State::Normal && s.trim_start().starts_with('#') {
        emit(Tone::Keyword, s);
        return;
    }
    let mut at = 0;
    let mut run = 0;
    let mut prev = Tone::Plain;
    while at < s.len() {
        let (len, tone) = token(lang, &s[at..], state);
        debug_assert!(len > 0 && s.is_char_boundary(at + len));
        if tone != prev {
            if at > run {
                emit(prev, &s[run..at]);
            }
            run = at;
            prev = tone;
        }
        at += len;
    }
    if at > run {
        emit(prev, &s[run..]);
    }
}

fn token(lang: Grammar, s: &str, state: &mut State) -> (usize, Tone) {
    let b = s.as_bytes();
    let first = b[0];
    if *state != State::Normal {
        let (end, tone) = match *state {
            State::Normal => unreachable!(),
            State::Comment(close) => (s.find(close).map(|n| n + close.len()), Tone::Comment),
            State::String(close) => (string_end(s, close, true), Tone::String),
            State::Raw(h) => (raw_end(s, h), Tone::String),
        };
        if end.is_some() {
            *state = State::Normal;
        }
        return (end.unwrap_or(s.len()), tone);
    }
    if first.is_ascii_whitespace() {
        return (
            b.iter().take_while(|c| c.is_ascii_whitespace()).count(),
            Tone::Plain,
        );
    }
    if let Some((open, close)) = block_comment(lang, s) {
        if let Some(n) = s[open.len()..].find(close) {
            return (open.len() + n + close.len(), Tone::Comment);
        }
        *state = State::Comment(close);
        return (s.len(), Tone::Comment);
    }
    if comment(lang, s) {
        return (s.len(), Tone::Comment);
    }
    if lang == Rust && first == b'r' {
        let hashes = b[1..].iter().take_while(|&&v| v == b'#').count();
        if hashes < 256 && b.get(1 + hashes) == Some(&b'"') {
            let prefix = hashes + 2;
            if let Some(n) = raw_end(&s[prefix..], hashes as u8) {
                return (prefix + n, Tone::String);
            }
            *state = State::Raw(hashes as u8);
            return (s.len(), Tone::String);
        }
    }
    if lang == Rust
        && first == b'\''
        && let Some(c) = s[1..].chars().next()
        && (c.is_alphabetic() || c == '_')
        && b.get(1 + c.len_utf8()) != Some(&b'\'')
    {
        let len = 1 + s[1..]
            .find(|c: char| !c.is_alphanumeric() && c != '_')
            .unwrap_or(s.len() - 1);
        return (len, Tone::Variable);
    }
    if matches!(first, b'\'' | b'"' | b'`') && lang != Tex && !(lang == Markdown && first != b'`') {
        let quote = match first {
            b'\'' => "'",
            b'"' => "\"",
            _ => "`",
        };
        let triple = matches!(lang, Python | Toml | Kotlin | Java | Swift)
            && b.get(1) == Some(&first)
            && b.get(2) == Some(&first);
        let quote = if triple && first == b'"' {
            "\"\"\""
        } else if triple && first == b'\'' {
            "'''"
        } else {
            quote
        };
        let prefix = quote.len();
        if let Some(n) = string_end(&s[prefix..], quote, true) {
            let end = prefix + n;
            if lang == Json && s[end..].trim_start().starts_with(':') {
                return (end, Tone::Variable);
            }
            return (end, Tone::String);
        }
        if triple || (first == b'`' && matches!(lang, TypeScript | JavaScript | Go)) {
            *state = State::String(quote);
        }
        return (s.len(), Tone::String);
    }
    if matches!(lang, Markup | Markdown) && first == b'<' {
        let prefix = 1 + usize::from(b.get(1) == Some(&b'/'));
        let n = b[prefix..]
            .iter()
            .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b':'))
            .count();
        return (prefix + n, Tone::Keyword);
    }
    if lang == Tex && first == b'\\' {
        let n = b[1..]
            .iter()
            .take_while(|c| c.is_ascii_alphabetic())
            .count();
        let n = if n == 0 {
            s[1..].chars().next().map_or(0, char::len_utf8)
        } else {
            n
        };
        return (1 + n, Tone::Keyword);
    }
    if first.is_ascii_digit() {
        let mut len = 1;
        while let Some(&ch) = b.get(len) {
            if ch.is_ascii_alphanumeric()
                || ch == b'_'
                || (ch == b'.' || matches!(ch, b'+' | b'-') && matches!(b[len - 1], b'e' | b'E'))
                    && b.get(len + 1).is_some_and(u8::is_ascii_digit)
            {
                len += 1;
            } else {
                break;
            }
        }
        return (len, Tone::Number);
    }
    if first.is_ascii_alphabetic() || matches!(first, b'_' | b'@' | b'$') || first >= 128 {
        let start = s.chars().next().unwrap().len_utf8();
        let len = s[start..]
            .find(|ch: char| {
                !ch.is_alphanumeric()
                    && ch != '_'
                    && !(ch == '-' && matches!(lang, Css | Powershell | Markup | Yaml))
            })
            .map_or(s.len(), |n| n + start);
        return (len, word(lang, &s[..len], &s[len..]));
    }
    (1, Tone::Plain)
}
