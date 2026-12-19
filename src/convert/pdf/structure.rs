//! Logical order is independent of the paint order. A paragraph or a table
//! can cross pages. Cells are painted in line order and tagged in column order.
//! IDs carry boundaries, column alignments and code languages only. Text
//! continues to come from actual visible glyphs on import.
use super::*;
use krilla::tagging::{ListNumbering, TableHeaderScope, TagId};

pub(super) enum Op {
    Begin(Box<TagGroup>),
    End,
    Row(Vec<Cell>),
    Cell(usize, usize),
    EndRow,
}

fn id(value: String) -> Option<TagId> {
    Some(TagId::from(value.into_bytes()))
}

pub(super) struct Cell {
    tag: TagGroup,
    name: String,
    line: Option<(usize, TagGroup)>,
}
impl Cell {
    fn flush(&mut self) {
        if let Some((_, p)) = self.line.take() {
            self.tag.push(p);
        }
    }
    fn paragraph(&mut self, logical: usize) {
        if self.line.as_ref().is_none_or(|(n, _)| *n != logical) {
            self.flush();
            let ident = id(format!("{}:{logical}", self.name));
            self.line = Some((logical, TagGroup::new(Tag::P.with_id(ident))));
        }
    }
}
pub(super) struct Tags {
    pub tree: TagTree,
    stack: Vec<TagGroup>,
    row: Option<(Vec<Cell>, usize)>,
}
impl Tags {
    pub fn new() -> Self {
        Self {
            tree: TagTree::new(),
            stack: vec![],
            row: None,
        }
    }
    pub fn step(&mut self, op: Op) {
        match op {
            Op::Begin(group) => self.stack.push(*group),
            Op::End => {
                let group = self.stack.pop().expect("unbalanced PDF structure");
                self.push(group)
            }
            Op::Row(cells) => self.row = Some((cells, 0)),
            Op::Cell(n, line) => {
                let (cells, col) = self.row.as_mut().unwrap();
                *col = n;
                cells[n].paragraph(line);
            }
            Op::EndRow => {
                let mut tr = TagGroup::new(Tag::TR);
                for mut cell in self.row.take().unwrap().0 {
                    cell.flush();
                    tr.push(cell.tag);
                }
                self.push(tr);
            }
        }
    }
    pub fn push(&mut self, group: TagGroup) {
        if let Some((row, n)) = &mut self.row {
            let cell = &mut row[*n];
            if let Some((_, p)) = &mut cell.line {
                p.push(group)
            } else {
                cell.tag.push(group)
            }
        } else if let Some(parent) = self.stack.last_mut() {
            parent.push(group);
        } else {
            self.tree.push(group);
        }
    }
}
impl Layout<'_> {
    pub(super) fn next_id(&mut self) -> usize {
        self.sequence += 1;
        self.sequence
    }
    pub(super) fn start(&mut self, group: TagGroup) {
        self.draw(Draw::Structure(Op::Begin(Box::new(group))))
    }
    pub(super) fn close(&mut self) {
        self.draw(Draw::Structure(Op::End))
    }
    pub(super) fn start_paragraph(&mut self, number: usize, line: usize, style: Style) {
        let custom = if style.heading > 0 {
            self.bookmarks
                .last()
                .filter(|b| {
                    !b.anchor.is_empty()
                        && b.anchor.len() <= 90
                        && b.anchor != crate::syntax::anchor_name(&b.title)
                        && b.anchor
                            .chars()
                            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.'))
                })
                .map_or("", |b| b.anchor.as_str())
        } else {
            ""
        };
        let ident = id(format!(
            "rb1:{number}:p:{line}:{}:{}:{custom}",
            style.heading,
            u8::from(style.quote)
        ));
        self.start(
            if let Some(level) = std::num::NonZeroU16::new(style.heading.into()) {
                TagGroup::new(Tag::Hn(level, None).with_id(ident))
            } else if style.quote {
                TagGroup::new(Tag::BlockQuote.with_id(ident))
            } else {
                TagGroup::new(Tag::P.with_id(ident))
            },
        );
    }
    pub(super) fn start_code(&mut self, number: usize, line: usize, language: &str) {
        let language = if language.len() <= 48
            && language
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '#' | '+' | '-' | '_' | '.'))
        {
            language
        } else {
            ""
        };
        self.start(TagGroup::new(
            Tag::Code.with_id(id(format!("rb1:{number}:k:{line}:{language}"))),
        ));
    }
    pub(super) fn start_list(&mut self, ordered: bool) {
        self.start(TagGroup::new(Tag::L(if ordered {
            ListNumbering::Decimal
        } else {
            ListNumbering::Disc
        })));
        self.list_depth += 1;
    }
    pub(super) fn start_label(&mut self, note: bool) -> usize {
        let n = self.next_id();
        let kind = if note { "n" } else { "l" };
        let ident = id(format!("rb1:{n}:{kind}:{}", self.list_depth));
        self.start(TagGroup::new(Tag::Lbl.with_id(ident)));
        n
    }
    pub(super) fn start_row(
        &mut self,
        number: usize,
        index: usize,
        band: &table::Band,
        duplicate: bool,
    ) {
        let mut cells = Vec::with_capacity(band.columns.len());
        for column in &band.columns {
            let col = column.index;
            let name = if duplicate || col < band.first {
                format!("rb1:{number}:x:{index}:{}:{col}", band.first)
            } else if band.total == band.columns.len() && band.total <= 20 {
                format!("rb1:{number}:t:{index}:{col}:{}", band.spec)
            } else {
                format!(
                    "rb1:{number}:b:{index}:{col}:{}:{}:{}",
                    band.total, band.first, band.spec
                )
            };
            let tag = if index == 0 {
                TagGroup::new(Tag::TH(TableHeaderScope::Column))
            } else {
                TagGroup::new(Tag::TD)
            };
            cells.push(Cell {
                tag,
                name,
                line: None,
            });
        }
        self.draw(Draw::Structure(Op::Row(cells)));
    }
}
