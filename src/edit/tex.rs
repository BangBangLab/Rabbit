//! Formula command completions are byte edits. Placeholders exist only as
//! transient selections and never leak into text, exports or recovery files.
use super::{
    Editor,
    syntax::{self, BlockKind},
};
use std::ops::Range;

pub struct Command {
    pub name: &'static str,
    pub label: &'static str,
    pattern: &'static str,
}
impl Command {
    pub fn example(&self) -> String {
        self.example_with_placeholders(std::convert::identity)
    }
    pub fn example_with_placeholders(&self, text: super::Placeholder) -> String {
        expand(self, 0, text).0
    }
}

macro_rules! commands {
    ($($name:literal => $label:literal $(, $value:literal)?);+ $(;)?) => {
        const COMMANDS: &[Command] = &[
            $(Command {name:$name, label:$label, pattern:commands!(@pattern $name $(, $value)?)},)+
        ];
    };
    (@pattern $name:literal, $value:literal) => { $value };
    (@pattern $name:literal) => { concat!("\\",$name) };
}

commands! {
    "frac" => "分数", r"\frac{«a»}{«b»}";
    "sqrt" => "平方根", r"\sqrt{«x»}";
    "sum" => "求和", r"\sum_{«i=1»}^{«n»} «x_i»";
    "int" => "定积分", r"\int_{«a»}^{«b»} «f(x)»\,d«x»";
    "lim" => "极限", r"\lim_{«x»\to «0»} «f(x)»";
    "infty" => "无穷大";
    "prod" => "连乘", r"\prod_{«i=1»}^{«n»} «x_i»";
    "text" => "文字", r"\text{«文字»}";
    "left" => "伸缩圆括号", r"\left(«x»\right)";
    "begin" => "多行对齐", r"\begin{aligned} «a» &= «b» \\ «c» &= «d» \end{aligned}";
    "begin{pmatrix}" => "圆括号矩阵", r"\begin{pmatrix} «a» & «b» \\ «c» & «d» \end{pmatrix}";
    "begin{bmatrix}" => "方括号矩阵", r"\begin{bmatrix} «a» & «b» \\ «c» & «d» \end{bmatrix}";
    "begin{cases}" => "分段函数", r"\begin{cases} «x» & «x\geq 0» \\ «-x» & «x<0» \end{cases}";
    "binom" => "组合数", r"\binom{«n»}{«k»}";
    "dfrac" => "独立分数", r"\dfrac{«a»}{«b»}";
    "tfrac" => "行内分数", r"\tfrac{«a»}{«b»}";
    "vec" => "向量", r"\vec{«v»}";
    "hat" => "帽号", r"\hat{«x»}";
    "bar" => "上横线", r"\bar{«x»}";
    "tilde" => "波浪号", r"\tilde{«x»}";
    "overline" => "上划线", r"\overline{«AB»}";
    "underline" => "下划线", r"\underline{«x»}";
    "overbrace" => "上花括号", r"\overbrace{«x+y»}^{«n»}";
    "underbrace" => "下花括号", r"\underbrace{«x+y»}_{«n»}";
    "boxed" => "方框", r"\boxed{«x»}";
    "mathbb" => "双线体", r"\mathbb{«R»}";
    "mathbf" => "粗体", r"\mathbf{«x»}";
    "mathrm" => "正体", r"\mathrm{«d»}";
    "mathcal" => "花体", r"\mathcal{«F»}";
    "operatorname" => "自定义算子", r"\operatorname{«rank»}";
    "alpha" => "阿尔法"; "beta" => "贝塔"; "gamma" => "伽马"; "delta" => "德尔塔";
    "epsilon" => "艾普西龙"; "varepsilon" => "变体艾普西龙"; "zeta" => "泽塔"; "eta" => "伊塔";
    "theta" => "西塔"; "vartheta" => "变体西塔"; "iota" => "约塔"; "kappa" => "卡帕";
    "lambda" => "拉姆达"; "mu" => "缪"; "nu" => "纽"; "xi" => "克西"; "pi" => "圆周率";
    "rho" => "柔"; "sigma" => "西格玛"; "tau" => "陶"; "upsilon" => "宇普西龙";
    "phi" => "斐"; "varphi" => "变体斐"; "chi" => "凯"; "psi" => "普西"; "omega" => "欧米伽";
    "Gamma" => "大写伽马"; "Delta" => "大写德尔塔"; "Theta" => "大写西塔";
    "Lambda" => "大写拉姆达"; "Xi" => "大写克西"; "Pi" => "大写派";
    "Sigma" => "大写西格玛"; "Phi" => "大写斐"; "Psi" => "大写普西"; "Omega" => "大写欧米伽";
    "times" => "乘号"; "div" => "除号"; "cdot" => "点乘"; "pm" => "正负号";
    "leq" => "小于等于"; "geq" => "大于等于"; "neq" => "不等于"; "approx" => "约等于";
    "equiv" => "恒等于"; "propto" => "正比于"; "sim" => "相似"; "partial" => "偏导数";
    "nabla" => "梯度"; "iint" => "二重积分"; "iiint" => "三重积分"; "oint" => "曲线积分";
    "sin" => "正弦"; "cos" => "余弦"; "tan" => "正切"; "arcsin" => "反正弦";
    "arccos" => "反余弦"; "arctan" => "反正切"; "log" => "对数"; "ln" => "自然对数";
    "exp" => "指数"; "max" => "最大值"; "min" => "最小值"; "det" => "行列式";
    "to" => "趋向"; "rightarrow" => "右箭头"; "leftarrow" => "左箭头";
    "Rightarrow" => "推出"; "Leftrightarrow" => "等价"; "mapsto" => "映射到";
    "in" => "属于"; "notin" => "不属于"; "subset" => "真子集"; "subseteq" => "子集";
    "cup" => "并集"; "cap" => "交集"; "emptyset" => "空集"; "forall" => "任意";
    "exists" => "存在"; "land" => "逻辑与"; "lor" => "逻辑或"; "neg" => "逻辑非";
    "ldots" => "省略号"; "cdots" => "居中省略号"; "vdots" => "竖省略号";
    "ddots" => "斜省略号"; "quad" => "空格"; "qquad" => "宽空格";
}

pub struct Completion {
    revision: u64,
    range: Range<usize>,
    pub choices: Vec<&'static Command>,
}
impl Completion {
    pub fn valid(&self, editor: &Editor) -> bool {
        self.revision == editor.revision && editor.sel.empty() && editor.sel.head == self.range.end
    }
}

pub(super) struct Fields {
    ranges: Vec<Range<usize>>,
    active: usize,
    end: usize,
}
impl Fields {
    fn contains(&self, range: &Range<usize>) -> bool {
        let here = &self.ranges[self.active];
        here.start <= range.start && range.end <= here.end
    }
    pub(super) fn adjust(&mut self, range: &Range<usize>, len: usize) -> bool {
        if !self.contains(range) {
            return false;
        }
        let delta = len as isize - range.len() as isize;
        self.ranges[self.active].end = self.ranges[self.active].end.saturating_add_signed(delta);
        for other in &mut self.ranges[self.active + 1..] {
            other.start = other.start.saturating_add_signed(delta);
            other.end = other.end.saturating_add_signed(delta);
        }
        self.end = self.end.saturating_add_signed(delta);
        true
    }
}

fn expand(command: &Command, base: usize, text: super::Placeholder) -> (String, Vec<Range<usize>>) {
    let mut out = String::new();
    let mut ranges = vec![];
    let mut pattern = command.pattern;
    while let Some((before, rest)) = pattern.split_once('«') {
        out.push_str(before);
        let (field, tail) = rest.split_once('»').expect("valid template");
        let start = out.len() + base;
        out.push_str(if field == "文字" {
            text(field)
        } else {
            field
        });
        ranges.push(start..out.len() + base);
        pattern = tail;
    }
    out.push_str(pattern);
    (out, ranges)
}

fn context(editor: &Editor, line: &str, line_start: usize, slash: usize) -> bool {
    if let Some(block) = editor.syntax.block(line_start) {
        match block.kind {
            BlockKind::Math => {
                return (block.body.start..=block.body.end).contains(&(line_start + slash));
            }
            BlockKind::Code(_) | BlockKind::Mermaid | BlockKind::OpenUi | BlockKind::HtmlTable => {
                return false;
            }
            _ => {}
        }
    }
    let marks = syntax::math_marks(line);
    if marks.iter().any(|m| m.inner.contains(&slash)) {
        return true;
    }
    // Offer help before the writer has entered the closing delimiter too.
    let tail = marks
        .iter()
        .rev()
        .find(|m| m.whole.end <= slash)
        .map_or(0, |m| m.whole.end);
    let prefix = &line[tail..slash];
    let mut tick = 0;
    let mut open = None;
    let mut start = 0;
    let mut i = 0;
    let b = prefix.as_bytes();
    while i < b.len() {
        if b[i] == b'`' {
            let n = b[i..].iter().take_while(|&&c| c == b'`').count();
            if tick == n {
                tick = 0
            } else if tick == 0 {
                tick = n
            }
            i += n;
            continue;
        }
        if tick == 0 {
            if let Some(end) = open {
                if b[i..].starts_with(end) {
                    open = None;
                    i += end.len();
                    continue;
                }
            } else {
                for (left, right) in [
                    (br"\(" as &[u8], br"\)" as &[u8]),
                    (br"\[", br"\]"),
                    (br"\\(", br"\\)"),
                    (br"\\[", br"\\]"),
                    (b"$$", b"$$"),
                    (b"$", b"$"),
                ] {
                    if b[i..].starts_with(left) {
                        open = Some(right);
                        start = i + left.len();
                        i += left.len() - 1;
                        break;
                    }
                }
            }
            if b[i] == b'\\' {
                i += 1;
            }
        }
        i += 1;
    }
    if tick != 0 || open.is_none() {
        return false;
    }
    let part = &prefix[start..];
    if part.contains(['，', '。', '；', '！', '？'])
        || part
            .as_bytes()
            .windows(2)
            .any(|s| s[0].is_ascii_alphabetic() && s[1] == b':')
    {
        return false;
    }
    if open == Some(b"$") {
        // An unfinished formula and a currency value can start the same
        // way. Require an operator before free prose following a price.
        let raw = part.trim_start();
        let number = raw.trim_start_matches(|c: char| c.is_ascii_digit() || matches!(c, '.' | ','));
        if number.len() != raw.len()
            && number.starts_with(char::is_whitespace)
            && number.trim_start().starts_with(char::is_alphabetic)
        {
            return false;
        }
    }
    true
}

impl Editor {
    pub fn math_completion(&self) -> Option<Completion> {
        if !self.sel.empty() || !self.buf.writable() {
            return None;
        }
        let line = self.current();
        let at = self.sel.head.checked_sub(line.start)?;
        let prefix = line.text.get(..at)?;
        let slash = prefix.rfind('\\')?;
        let token = &prefix[slash + 1..];
        if token.len() > 38
            || !token.chars().all(char::is_alphabetic)
            || prefix[..slash]
                .bytes()
                .rev()
                .take_while(|&b| b == b'\\')
                .count()
                % 2
                == 1
            || !context(self, &line.text, line.start, slash)
        {
            return None;
        }
        let mut choices: Vec<_> = COMMANDS
            .iter()
            .filter(|cmd| {
                cmd.name.starts_with(token)
                    || cmd
                        .name
                        .strip_prefix("begin{")
                        .is_some_and(|s| !token.is_empty() && s.starts_with(token))
                    || !token.is_ascii() && cmd.label.contains(token)
            })
            .collect();
        if choices.is_empty() {
            return None;
        }
        choices.sort_by_key(|cmd| (cmd.name != token, !cmd.name.starts_with(token)));
        Some(Completion {
            revision: self.revision,
            range: line.start + slash..self.sel.head,
            choices,
        })
    }
    pub fn accept_math(&mut self, menu: &Completion, selected: usize) -> bool {
        self.accept_math_with_placeholders(menu, selected, std::convert::identity)
    }
    pub fn accept_math_with_placeholders(
        &mut self,
        menu: &Completion,
        selected: usize,
        text: super::Placeholder,
    ) -> bool {
        if !menu.valid(self) || !self.buf.writable() {
            return false;
        }
        let Some(cmd) = menu.choices.get(selected) else {
            return false;
        };
        let (mut out, ranges) = expand(cmd, menu.range.start, text);
        if ranges.is_empty()
            && self
                .buf
                .byte(self.sel.head)
                .is_some_and(|c| c.is_ascii_alphabetic())
        {
            out.push(' ');
        }
        if self.buf.text(menu.range.clone()) != out {
            self.replace(menu.range.clone(), &out);
        }
        if let Some(first) = ranges.first() {
            self.select(first.start, first.end);
            if self.fields.len() >= 32 {
                self.fields.remove(0);
            }
            self.fields.push(Fields {
                ranges,
                active: 0,
                end: menu.range.start + out.len(),
            });
        }
        true
    }
    pub fn math_step(&mut self, backwards: bool) -> bool {
        let selection = self.sel.range();
        while let Some(mut group) = self.fields.pop() {
            if !group.contains(&selection) {
                continue;
            }
            if backwards {
                group.active = group.active.saturating_sub(1);
            } else {
                group.active += 1;
            }
            if let Some(next) = group.ranges.get(group.active) {
                self.select(next.start, next.end);
                self.fields.push(group);
            } else {
                self.mov(group.end, false);
            }
            return true;
        }
        false
    }
    pub fn dismiss_math_fields(&mut self) -> bool {
        let active = self
            .fields
            .iter()
            .any(|group| group.contains(&self.sel.range()));
        self.fields.clear();
        active
    }
}

#[test]
fn render_every_suggestion() {
    let mut failed = vec![];
    for cmd in COMMANDS {
        let (example, ranges) = expand(cmd, 0, std::convert::identity);
        assert!(ranges.iter().all(|r| !example[r.clone()].is_empty()));
        assert!(!example.contains(['«', '»']));
        if let Err(e) = crate::media::formula(&format!("a {example} b"), true, false) {
            failed.push(format!("{example}: {e}"));
        }
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}
