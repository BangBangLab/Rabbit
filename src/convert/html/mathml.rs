//! Presentation MathML without a TeX annotation. Translate known structures
//! explicitly. Leave unsupported markup to the normal HTML text importer.
use htmd::node::Node;

fn literal(s: &str) -> String {
    let mut result = String::new();
    for c in s.chars() {
        match c {
            '$' | '%' | '&' | '#' | '_' | '{' | '}' => {
                result.push('\\');
                result.push(c);
            }
            '\\' => result.push_str(r"\backslash "),
            '^' => result.push_str(r"\hat{}"),
            '~' => result.push_str(r"\sim "),
            '−' => result.push('-'),
            '×' => result.push_str(r"\times "),
            '⋅' | '·' => result.push_str(r"\cdot "),
            '÷' => result.push_str(r"\div "),
            '±' => result.push_str(r"\pm "),
            '≤' => result.push_str(r"\le "),
            '≥' => result.push_str(r"\ge "),
            '≠' => result.push_str(r"\ne "),
            '≈' => result.push_str(r"\approx "),
            '→' => result.push_str(r"\to "),
            '∞' => result.push_str(r"\infty "),
            '∑' => result.push_str(r"\sum "),
            '∫' => result.push_str(r"\int "),
            '∏' => result.push_str(r"\prod "),
            '∂' => result.push_str(r"\partial "),
            '√' => result.push_str(r"\surd "),
            '∈' => result.push_str(r"\in "),
            '∉' => result.push_str(r"\notin "),
            '⟶' => result.push_str(r"\longrightarrow "),
            '\u{2061}'..='\u{2064}' => {}
            c if c.is_control() => result.push(' '),
            _ => result.push(c),
        }
    }
    result
}
pub(super) fn read(node: &Node<'_>) -> Option<String> {
    let mut remaining = 8192;
    expr(node, 0, &mut remaining).filter(|s| !s.trim().is_empty())
}
fn expr(node: &Node<'_>, d: usize, remaining: &mut usize) -> Option<String> {
    if d > 64 || *remaining == 0 {
        return None;
    }
    *remaining -= 1;
    let tag = node.tag_name()?;
    let mut children = Vec::new();
    for c in node.children().iter() {
        if matches!(
            c.tag_name(),
            Some("annotation" | "annotation-xml" | "mphantom" | "none")
        ) {
            continue;
        }
        if c.tag_name().is_some() {
            children.push(expr(&c, d + 1, remaining)?);
        } else if let Some(text) = c.text()
            && !text.trim().is_empty()
        {
            if text.len() > 16384 {
                return None;
            }
            children.push(literal(text.trim()));
        }
    }
    let parts = children.as_slice();
    let tex = match (tag, parts) {
        ("math" | "mrow" | "mstyle" | "mpadded" | "semantics" | "mtd" | "mn" | "mo" | "mi", _) => {
            children.concat()
        }
        ("mtext" | "ms", _) => format!(r"\text{{{}}}", children.concat()),
        ("mspace", _) => r"\,".to_string(),
        ("mfrac", [a, b]) => format!(r"\frac{{{a}}}{{{b}}}"),
        ("msqrt", _) => format!(r"\sqrt{{{}}}", children.concat()),
        ("mroot", [a, b]) => format!(r"\sqrt[{b}]{{{a}}}"),
        ("msub" | "munder", [base, index]) => format!("{{{base}}}_{{{index}}}"),
        ("msup", [base, power]) => format!("{{{base}}}^{{{power}}}"),
        ("msubsup" | "munderover", [base, index, power]) => {
            format!("{{{base}}}_{{{index}}}^{{{power}}}")
        }
        ("mover", [base, over]) => match over.trim() {
            "¯" | "‾" | "―" => format!(r"\overline{{{base}}}"),
            "→" | r"\to" => format!(r"\vec{{{base}}}"),
            "ˆ" | r"\hat{}" => format!(r"\hat{{{base}}}"),
            _ => format!(r"\overset{{{over}}}{{{base}}}"),
        },
        ("mfenced", _) => {
            let open = literal(node.attr("open").as_deref().unwrap_or("("));
            let close = literal(node.attr("close").as_deref().unwrap_or(")"));
            let sep = literal(node.attr("separators").as_deref().unwrap_or(","));
            if sep.len() > 64 || open.len() > 64 || close.len() > 64 {
                return None;
            }
            format!("{open}{}{close}", children.join(&sep))
        }
        ("mtr", _) => children.join(" & "),
        ("mtable", _) => format!(r"\begin{{matrix}}{}\end{{matrix}}", children.join(r" \\ ")),
        _ => return None,
    };
    (tex.len() <= 24 * 1024).then_some(tex)
}
