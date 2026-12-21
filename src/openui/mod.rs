//! Pure-Rust OpenUI Lang 1.0/1.1 parser, evaluator, and offline SVG renderer.
//! Shares the same offline, zero-unsafe, zero-network guarantees as Rabbit's
//! math and Mermaid engines.
pub mod ast;
mod catalog;
mod eval;
mod lexer;
mod parser;
mod render;
mod theme;

use anyhow::{Result, ensure};

pub const MAX_BYTES: usize = 96 * 1024;
pub const MAX_LINES: usize = 1500;

/// Parse OpenUI Lang source into an AST program.
pub fn parse(source: &str) -> ast::Program {
    parser::parse(source)
}

/// Parse and evaluate an OpenUI Lang program to its root component element.
pub fn evaluate(source: &str) -> Result<ast::Element> {
    ensure!(
        source.len() <= MAX_BYTES && source.lines().count() <= MAX_LINES,
        "OpenUI 代码过大，请拆分成多个块"
    );
    ensure!(!source.trim().is_empty(), "OpenUI 代码为空");
    let program = parser::parse(source);
    eval::evaluate(&program)
}

/// Render an OpenUI Lang program to standalone, theme-aware vector SVG.
pub fn render_svg(source: &str, dark: bool) -> Result<String> {
    let root = evaluate(source)?;
    Ok(render::render_root(&root, dark))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn evaluates_hoisting_expressions_builtins_and_renders_valid_svg() {
        let src = r#"
// Sales dashboard using hoisting, $state, Query defaults, @Filter, @Count, @Sum, @Each
$region = "East"
sales = Query("getSales", { region: $region }, {
  rows: [
    { name: "Alpha", region: "East", amount: 120.4, status: "open" },
    { name: "Beta", region: "East", amount: 180.6, status: "closed" },
    { name: "Gamma", region: "West", amount: 90, status: "open" }
  ]
})
eastRows = @Filter(sales.rows, "region", "==", $region)
root = Card([header, kpis, chart, tbl])
header = CardHeader("季度营收概览", "华东大区 · 共 " + @Count(eastRows) + " 条记录")
kpis = Stack([kpiTotal, kpiAvg], "row", "m")
kpiTotal = Metric("总营收", "$" + @Round(@Sum(eastRows.amount), 1), "+12.4%")
kpiAvg = Metric("均值", "$" + @Round(@Avg(eastRows.amount), 1))
chart = BarChart(eastRows.name, [Series("金额", eastRows.amount)], "grouped")
tbl = Table([
  Col("项目", eastRows.name),
  Col("金额", eastRows.amount, "number"),
  Col("状态", @Each(eastRows, "r", Tag(r.status, null, "sm", r.status == "open" ? "success" : "neutral")))
])
"#;
        let root = evaluate(src).unwrap();
        assert_eq!(root.kind, "Card");
        for dark in [false, true] {
            let svg = render_svg(src, dark).unwrap();
            assert!(svg.contains("<svg") && svg.contains("季度营收概览") && svg.contains("$301"));
            let tree = crate::media::vector(&svg).unwrap();
            assert!(tree.size().width() > 600.0 && tree.size().height() > 200.0);
        }
    }

    #[test]
    fn renders_official_openui_examples_for_charts_forms_tabs_and_cards() {
        let examples = [
            // Pie + Tabs + Callout
            r#"
root = Stack([title, tabs, pie])
title = TextContent("框架对比", "large-heavy")
tabs = Tabs([t1, t2])
t1 = TabItem("react", "React", [TextContent("React 界面库"), Callout("info", "提示", "支持组件化")])
t2 = TabItem("vue", "Vue", [TextContent("Vue 渐进式框架")])
pie = PieChart(["文档", "图表", "表格"], [50, 30, 20], "donut")
"#,
            // Form with controls
            r#"
root = Stack([hdr, form])
hdr = InlineHeader("反馈表单", "填写后提交")
form = Form("feedback", btns, [fc1, fc2, fc3])
fc1 = FormControl("姓名", Input("name", "请输入姓名", "text", { required: true }))
fc2 = FormControl("类型", Select("kind", [SelectItem("bug", "缺陷"), SelectItem("feat", "建议")], "请选择"))
fc3 = FormControl("评分", Slider("score", "discrete", 1, 5, 1, [4], "满意度"))
btns = Buttons([Button("提交", @ToAssistant("Submit"), "primary"), Button("取消", @ToAssistant("Cancel"), "secondary")])
"#,
            // SnippetCardBlock + LineChart + Steps
            r#"
root = Card([kpis, line, steps])
kpis = SnippetCardBlock([k1, k2])
k1 = SnippetCardItem("rev", IconText(Icon("dollar", "finance"), "neutral", "m", "收入", "本月"), BoldText("number", "$48,200", "+8.1%", "metric"))
k2 = SnippetCardItem("usr", IconText(Icon("users", "people"), "neutral", "m", "活跃用户", "本月"), BoldText("number", "1,204", "-0.3%", "metric"))
line = LineChart(["1月", "2月", "3月", "4月"], [Series("访问", [12, 19, 25, 31])], "natural")
steps = Steps([StepsItem("收集数据", "汇总渠道指标"), StepsItem("生成看板", "自动渲染图表")])
"#,
        ];
        for src in examples {
            let svg = render_svg(src, false).unwrap();
            let art = crate::media::svg(&svg, 1.5).unwrap();
            assert!(art.width > 100 && art.height > 80);
        }
    }

    #[test]
    fn handles_cycle_and_missing_root_gracefully() {
        let cycle = "root = Card([a])\na = Card([b])\nb = Card([a])";
        let svg = render_svg(cycle, false).unwrap();
        assert!(crate::media::vector(&svg).is_ok());

        let fallback = "title = CardHeader(\"Fallback\")\npage = Card([title])";
        let root = evaluate(fallback).unwrap();
        assert_eq!(root.kind, "Card");

        assert!(evaluate("x = 1 + 2").is_err());
        assert!(evaluate("   ").is_err());
    }
}
