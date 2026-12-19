//! The editor and HTML writer share fragment generation. Number repeated
//! titles without rescanning the list of previously emitted identifiers.
use super::Structure;
use pulldown_cmark::{Event, Options, Parser};
use std::{borrow::Cow, collections::HashMap};

/// CommonMark closing hashes need whitespace. A heading named C# keeps
/// its last character. Attribute tokens remain part of the source range.
pub fn heading_parts(raw: &str) -> (&str, Option<&str>) {
    let s = raw.trim_end();
    let bare = s.trim_end_matches('#');
    let s = if bare.len() != s.len() && (bare.is_empty() || bare.ends_with([' ', '\t'])) {
        bare.trim_end()
    } else {
        s
    };
    let Some((title, tokens)) = s.strip_suffix('}').and_then(|s| s.rsplit_once(" {")) else {
        return (s, None);
    };
    let mut id = None;
    let mut found = false;
    for token in tokens.split_ascii_whitespace() {
        if token.len() < 2 || !token.starts_with(['#', '.']) || token.contains(['{', '}', '<', '>'])
        {
            return (s, None);
        }
        if let Some(value) = token.strip_prefix('#') {
            if id.is_some() {
                return (s, None);
            }
            id = Some(value);
        }
        found = true;
    }
    if found {
        (title.trim_end(), id)
    } else {
        (s, None)
    }
}
impl super::Heading {
    pub fn label(&self) -> &str {
        heading_parts(&self.title).0
    }
}

pub fn decode_fragment(fragment: &str) -> Cow<'_, str> {
    percent_encoding::percent_decode_str(fragment)
        .decode_utf8()
        .ok()
        .filter(|s| !s.chars().any(char::is_control))
        .unwrap_or(Cow::Borrowed(fragment))
}

pub fn anchor_name(text: &str) -> String {
    let mut id = String::new();
    let mut space = false;
    for c in text.chars() {
        if c.is_whitespace() {
            space = !id.is_empty();
        } else if c.is_alphanumeric() || matches!(c, '_' | '-' | '.') {
            if space {
                id.push('-');
                space = false;
            }
            id.extend(c.to_lowercase());
        }
    }
    if id.is_empty() { "section".into() } else { id }
}

#[derive(Default)]
pub struct Anchors(HashMap<String, usize>);
impl Anchors {
    /// None means that the unsuffixed name is still available. Remember
    /// skipped explicit names even for a probe that does not reserve an ID.
    fn suffix(&mut self, base: &str) -> Option<usize> {
        let mut n = *self.0.get(base)?;
        while self.0.contains_key(&format!("{base}-{n}")) {
            n += 1;
        }
        *self.0.get_mut(base).unwrap() = n;
        Some(n)
    }
    pub(crate) fn automatic(&mut self, title: &str, id: &str) -> bool {
        let base = anchor_name(title);
        match self.suffix(&base) {
            None => id == base,
            Some(n) => id == format!("{base}-{n}"),
        }
    }
    pub fn unique(&mut self, title: &str, explicit: Option<&str>) -> String {
        let base = explicit
            .filter(|s| !s.is_empty() && !s.chars().any(|c| c.is_control() || c.is_whitespace()))
            .map_or_else(|| anchor_name(title), ToOwned::to_owned);
        let id = if let Some(n) = self.suffix(&base) {
            let id = format!("{base}-{n}");
            self.0.insert(base, n + 1);
            id
        } else {
            base
        };
        self.0.insert(id.clone(), 1);
        id
    }
}

impl Structure {
    /// (heading, displayed name, fragment). Use one sequence for the link
    /// picker and navigation, including explicit IDs and duplicate titles.
    pub fn heading_links(&self) -> impl Iterator<Item = (&super::Heading, String, String)> {
        let mut anchors = Anchors::default();
        self.headings.iter().map(move |h| {
            let (title, specified) = heading_parts(&h.title);
            let visible = if title.contains(['*', '_', '`', '[', '~', '<', '\\', '$', '^']) {
                let mut text = String::new();
                for event in
                    Parser::new_ext(title, Options::ENABLE_STRIKETHROUGH | Options::ENABLE_MATH)
                {
                    match event {
                        Event::Text(s)
                        | Event::Code(s)
                        | Event::InlineMath(s)
                        | Event::DisplayMath(s) => text.push_str(&s),
                        _ => {}
                    }
                }
                text
            } else {
                title.to_owned()
            };
            let id = anchors.unique(&visible, specified);
            (h, visible, id)
        })
    }
    /// Resolve only when following a link, keeping the hot typing path free
    /// of slug generation and of a second full pass over every heading.
    pub fn heading_target(&self, fragment: &str) -> Option<usize> {
        let wanted = decode_fragment(fragment).to_lowercase();
        for (h, title, id) in self.heading_links() {
            if id.to_lowercase() == wanted || title.to_lowercase().replace(' ', "-") == wanted {
                return Some(h.at);
            }
        }
        None
    }
}
