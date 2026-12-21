//! Slash commands do not capture typing. The prefix and filter remain plain
//! document text until the writer explicitly selects an item.
use super::*;
struct Item {
    icon: &'static str,
    title: &'static str,
    hint: &'static str,
    aliases: &'static str,
    snippet: &'static str,
    field: &'static str,
}
const fn item(
    icon: &'static str,
    title: &'static str,
    hint: &'static str,
    aliases: &'static str,
    snippet: &'static str,
    field: &'static str,
) -> Item {
    Item {
        icon,
        title,
        hint,
        aliases,
        snippet,
        field,
    }
}
const ITEMS: &[Item] = &[
    item(
        ph::TEXT_H_ONE,
        "一级标题",
        "H1",
        "h1 heading title biaoti",
        "# 一级标题",
        "一级标题",
    ),
    item(
        ph::TEXT_H_TWO,
        "二级标题",
        "H2",
        "h2 heading section biaoti",
        "## 小节标题",
        "小节标题",
    ),
    item(
        ph::LIST_CHECKS,
        "任务清单",
        "待办",
        "todo task checklist daiban renwu",
        "- [ ] 待办事项",
        "待办事项",
    ),
    item(
        ph::TABLE,
        "表格",
        "3 列",
        "table grid biaoge",
        "| 项目 | 说明 | 状态 |\n| --- | --- | --- |\n| 内容 | 补充说明 | 进行中 |\n| 示例 | 补充说明 | 已完成 |",
        "项目",
    ),
    item(
        ph::TABLE,
        "HTML 合并表格",
        "合并单元格",
        "htmltable html colspan rowspan hebing biaoge",
        "<table>\n  <thead>\n    <tr>\n      <th rowspan=\"2\">分组</th>\n      <th colspan=\"2\">季度统计</th>\n    </tr>\n    <tr>\n      <th>Q1</th>\n      <th>Q2</th>\n    </tr>\n  </thead>\n  <tbody>\n    <tr>\n      <td>示例</td>\n      <td>120</td>\n      <td>150</td>\n    </tr>\n  </tbody>\n</table>",
        "分组",
    ),
    item(
        ph::LAYOUT,
        "OpenUI 界面",
        "OpenUI",
        "openui oui ui dashboard card kanban jiemian",
        "```openui\nroot = Card([header, chart])\nheader = CardHeader(\"月度概览\", \"最近 4 个月\")\nchart = BarChart([\"1月\", \"2月\", \"3月\", \"4月\"], [Series(\"收入\", [120, 150, 180, 210])])\n```",
        "月度概览",
    ),
    item(
        ph::CODE_BLOCK,
        "代码块",
        "代码",
        "code block daima",
        "```\n代码\n```",
        "代码",
    ),
    item(
        ph::FUNCTION,
        "数学公式",
        "独立公式",
        "formula latex math equation gongshi",
        "$$\n\\frac{a}{b}\n$$",
        "\\frac{a}{b}",
    ),
    item(
        ph::FLOW_ARROW,
        "流程图",
        "Mermaid",
        "mermaid graph flow diagram liucheng tu",
        "```mermaid\nflowchart LR\n    A[开始] --> B[处理] --> C[完成]\n```",
        "开始",
    ),
    item(
        ph::QUOTES,
        "引用",
        "段落",
        "quote blockquote yinyong",
        "> 引用内容",
        "引用内容",
    ),
    item(
        ph::LIST_BULLETS,
        "无序列表",
        "项目符号",
        "ul bullet list liebiao",
        "- 列表项",
        "列表项",
    ),
    item(
        ph::LIST_NUMBERS,
        "有序列表",
        "自动编号",
        "ol numbered list liebiao",
        "1. 列表项",
        "列表项",
    ),
    item(
        ph::TEXT_H_THREE,
        "三级标题",
        "H3",
        "h3 heading biaoti",
        "### 三级标题",
        "三级标题",
    ),
    item(
        ph::LINK,
        "超链接",
        "网址",
        "link url lianjie",
        "[链接文字](https://)",
        "https://",
    ),
    item(
        ph::SIGMA,
        "行内公式",
        "LaTeX",
        "inline formula latex math gongshi",
        "$x^2$",
        "x^2",
    ),
    item(
        ph::MINUS,
        "分隔线",
        "水平线",
        "divider rule hr fengexian",
        "***\n",
        "",
    ),
    item(
        ph::LIST_DASHES,
        "自动目录",
        "跟随标题更新",
        "toc mulu tableofcontents",
        "[TOC]\n",
        "",
    ),
    item(
        ph::FILES,
        "分页符",
        "另起一页",
        "page pagebreak break fenye huanye",
        "<!-- pagebreak -->\n",
        "",
    ),
    item(
        ph::CODE_BLOCK,
        "Rust 代码",
        "Rust",
        "rs rust code",
        "```rust\nfn main() {\n    println!(\"你好，世界！\");\n}\n```",
        "你好，世界！",
    ),
    item(
        ph::CODE_BLOCK,
        "Python 代码",
        "Python",
        "py python code",
        "```python\nprint(\"你好，世界！\")\n```",
        "你好，世界！",
    ),
    item(
        ph::CODE_BLOCK,
        "JavaScript 代码",
        "JS",
        "js javascript code",
        "```javascript\nconsole.log('你好，世界！');\n```",
        "你好，世界！",
    ),
    item(
        ph::FLOW_ARROW,
        "时序图",
        "Mermaid",
        "sequence mermaid shixu",
        "```mermaid\nsequenceDiagram\n    读者->>编辑器: 打开笔记\n    编辑器-->>读者: 显示内容\n```",
        "打开笔记",
    ),
    item(
        ph::FLOW_ARROW,
        "思维导图",
        "Mermaid",
        "mindmap mermaid siwei daotu",
        "```mermaid\nmindmap\n  root((主题))\n    观察\n    分析\n    总结\n```",
        "主题",
    ),
];
pub(super) struct Quick {
    math: Option<rabbit_markdown::edit::tex::Completion>,
    at: usize,
    query: String,
    items: Vec<usize>,
    current: usize,
    first: usize,
    pub rect: Rect,
    revision: u64,
}
impl Quick {
    pub fn is_math(&self) -> bool {
        self.math.is_some()
    }
    pub fn formula(editor: &Editor) -> Option<Self> {
        let menu = editor.math_completion()?;
        Some(Self {
            at: editor.sel.head,
            query: String::new(),
            items: (0..menu.choices.len()).collect(),
            current: 0,
            first: 0,
            rect: Rect::NOTHING,
            revision: editor.revision,
            math: Some(menu),
        })
    }
    pub fn start(editor: &Editor) -> Option<Self> {
        let at = editor.sel.head.checked_sub(1)?;
        if !editor.sel.empty()
            || editor.buf.byte(at) != Some(b'/')
            || (at > 0 && editor.buf.byte(at - 1) != Some(b'\n'))
            || !matches!(editor.buf.byte(at + 1), None | Some(b'\r' | b'\n'))
            || editor.syntax.block(at).is_some()
        {
            return None;
        }
        Some(Self {
            at,
            math: None,
            query: String::new(),
            items: (0..ITEMS.len()).collect(),
            current: 0,
            first: 0,
            rect: Rect::NOTHING,
            revision: editor.revision,
        })
    }
    pub fn sync(&mut self, editor: &Editor) -> bool {
        if let Some(menu) = &self.math {
            return menu.valid(editor);
        }
        let head = editor.sel.head;
        if !editor.sel.empty()
            || !(self.at + 1..=self.at + 65).contains(&head)
            || editor.buf.byte(self.at) != Some(b'/')
            || !matches!(editor.buf.byte(head), None | Some(b'\r' | b'\n'))
        {
            return false;
        }
        if editor.revision == self.revision {
            return true;
        }
        let q = editor.buf.text(self.at + 1..head).to_lowercase();
        if q.contains(|c: char| !c.is_alphanumeric()) {
            return false;
        }
        self.items.clear();
        for (i, entry) in ITEMS.iter().enumerate() {
            if q.is_empty()
                || tr!(entry.title).to_lowercase().contains(&q)
                || tr!(entry.hint).to_lowercase().contains(&q)
                || entry
                    .aliases
                    .split_whitespace()
                    .any(|part| part.starts_with(&q))
            {
                self.items.push(i);
            }
        }
        if self.items.is_empty() {
            return false;
        }
        self.items.sort_by_key(|&i| {
            !ITEMS[i]
                .aliases
                .split_whitespace()
                .any(|keyword| keyword == q)
        });
        self.first = 0;
        self.current = 0;
        self.query = q;
        self.revision = editor.revision;
        true
    }
    pub fn step(&mut self, back: bool) {
        self.current =
            (self.current + if back { self.items.len() - 1 } else { 1 }) % self.items.len();
    }
    pub fn insert(self, editor: &mut Editor) {
        if let Some(menu) = self.math {
            editor.accept_math_with_placeholders(&menu, self.current, crate::app::i18n::tr);
            return;
        }
        if editor.revision != self.revision || editor.sel.head != self.at + 1 + self.query.len() {
            return;
        }
        let item = &ITEMS[self.items[self.current]];
        let snippet = tr!(item.snippet).replace('\n', editor.newline);
        let field = tr!(item.field);
        let selection = (!field.is_empty())
            .then(|| snippet.find(field))
            .flatten()
            .map_or(snippet.len()..snippet.len(), |start| {
                start..start + field.len()
            });
        editor.replace(self.at..editor.sel.head, &snippet);
        editor.select(self.at + selection.start, self.at + selection.end);
    }
    pub fn show(
        &mut self,
        ui: &Ui,
        theme: Palette,
        area: Rect,
        caret: Rect,
        media: &mut ArtCache,
    ) -> bool {
        let room = (area.bottom() - caret.bottom()).max(caret.top() - area.top());
        let visible = (((room - 65.) / 35.).floor() as usize)
            .clamp(2, 8)
            .min(self.items.len());
        let h = visible as f32 * 35. + 52.;
        let w = 342f32.min(area.width() - 8.).max(1.);
        let x = (caret.left() - 5.)
            .max(area.left() + 4.)
            .min(area.right() - w - 4.);
        let y = if area.bottom() - caret.bottom() > h + 8. {
            caret.bottom() + 5.
        } else {
            (caret.top() - h - 5.).max(area.top() + 3.)
        };
        self.rect = bounds(x, y, w, h);
        let p = ui.painter();
        p.rect_filled(
            self.rect.translate(vec2(0., 3.)).expand(3.),
            13,
            Color32::from_black_alpha(12),
        );
        p.rect_filled(self.rect, 11, theme.panel);
        stroke(p, self.rect, 11, theme.border);
        label(
            p,
            pos2(x + 16., y + 18.),
            if self.is_math() {
                tr!("Tab  补全")
            } else {
                tr!("回车插入")
            },
            bold(13.),
            theme.minor,
        );
        p.text(
            pos2(x + w - 14., y + 18.),
            Align2::RIGHT_CENTER,
            msg!("{0} / {1}    Esc  关闭", self.current + 1, self.items.len()),
            font(11.5),
            theme.muted,
        );
        let (pointer, down, dy) = ui.input(|i| {
            (
                i.pointer.hover_pos(),
                i.pointer.primary_pressed(),
                i.smooth_scroll_delta.y,
            )
        });
        if pointer.is_some_and(|pos| self.rect.contains(pos)) {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            if dy.abs() > 1. {
                self.first = self
                    .first
                    .saturating_add_signed(if dy > 0. { -1 } else { 1 })
                    .min(self.items.len() - visible);
                self.current = self.current.clamp(self.first, self.first + visible - 1);
            }
        }
        self.first = self
            .first
            .min(self.current)
            .max((self.current + 1).saturating_sub(visible))
            .min(self.items.len() - visible);
        for i in self.first..self.first + visible {
            let r = bounds(
                x + 7.,
                y + 35. + (i - self.first) as f32 * 35.,
                w - 14.,
                34.,
            );
            let hot = pointer.is_some_and(|pos| r.contains(pos));
            let selected = i == self.current;
            if hot || selected {
                p.rect_filled(
                    r,
                    6,
                    if selected {
                        theme.selected
                    } else {
                        theme.hover
                    },
                );
            }
            let color = if selected { theme.accent } else { theme.text };
            if let Some(menu) = &self.math {
                let cmd = &menu.choices[i];
                let icon = bounds(r.left() + 5., r.top() + 2., 36., 30.);
                if let crate::app::art::Status::Ready(tex) = media.get(ArtKey::Math(
                    cmd.example_with_placeholders(crate::app::i18n::tr),
                    false,
                    theme.dark,
                )) {
                    p.image(
                        tex.handle.id(),
                        Rect::from_center_size(icon.center(), tex.fit(1., icon.size())),
                        bounds(0., 0., 1., 1.),
                        Color32::WHITE,
                    );
                }
                let hint = text_width(p, tr!(cmd.label), font(12.)).min(r.width() * 0.52) + 20.;
                short(
                    p,
                    pos2(r.left() + 46., r.center().y),
                    &format!("\\{}", cmd.name),
                    mono(13.5),
                    color,
                    r.width() - 46. - hint,
                );
                short(
                    p,
                    pos2(r.right() - hint + 8., r.center().y),
                    tr!(cmd.label),
                    font(12.),
                    theme.minor,
                    hint - 18.,
                );
            } else {
                let entry = &ITEMS[self.items[i]];
                glyph(
                    p,
                    pos2(r.left() + 19., r.center().y),
                    entry.icon,
                    18.,
                    color,
                );
                let hint = text_width(p, tr!(entry.hint), font(12.)).min(r.width() * 0.38);
                short(
                    p,
                    pos2(r.left() + 39., r.center().y),
                    tr!(entry.title),
                    font(14.),
                    color,
                    r.width() - hint - 65.,
                );
                short(
                    p,
                    pos2(r.right() - hint - 12., r.center().y),
                    tr!(entry.hint),
                    font(12.),
                    theme.minor,
                    hint + 1.,
                );
            }
            if hot && down {
                self.current = i;
                return true;
            }
        }
        if visible < self.items.len() {
            let height = visible as f32 * 35.;
            let unit = height / self.items.len() as f32;
            p.rect_filled(
                bounds(
                    x + w - 5.,
                    y + 35. + self.first as f32 * unit,
                    2.5,
                    visible as f32 * unit,
                ),
                3,
                theme.marker,
            );
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::i18n::Language;
    #[test]
    fn formula_examples_and_selected_text_use_the_same_language() {
        for lang in Language::ALL {
            let _language = lang.enter();
            let mut editor = Editor::text(r"$\tex$");
            editor.mov(5, false);
            let menu = Quick::formula(&editor).unwrap();
            let command = menu.math.as_ref().unwrap().choices[0];
            let example = command.example_with_placeholders(crate::app::i18n::tr);
            assert_eq!(example, format!(r"\text{{{}}}", tr!("文字")));
            menu.insert(&mut editor);
            assert_eq!(editor.buf.full_text().unwrap(), format!("${example}$"));
            assert_eq!(editor.buf.text(editor.sel.range()), tr!("文字"));
        }
    }

    #[test]
    fn localized_snippets_keep_selectable_placeholders() {
        for lang in Language::ALL {
            let _language = lang.enter();
            for item in ITEMS {
                let text = tr!(item.snippet);
                assert!(text.contains(tr!(item.field)), "{lang:?}: {text}");
                assert_eq!(text.lines().count(), item.snippet.lines().count());
            }
        }
    }
}
