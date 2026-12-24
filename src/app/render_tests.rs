//! No native handles, window server, or graphics driver needed. Test the same
//! layout code egui sends to the desktop renderer. The small software painter
//! below writes optional visual regression fixtures for local development.
mod locale;
mod settings;

use super::*;
use rabbit_markdown::{convert::Format as Export, edit::Format};
use std::collections::HashMap;
use std::time::Duration;

#[derive(Default)]
struct Canvas {
    textures: HashMap<TextureId, ColorImage>,
}
impl Canvas {
    fn update(&mut self, out: &FullOutput) {
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                let ImageData::Color(data) = &delta.image;
                if let Some([left, top]) = delta.pos {
                    let dest = self.textures.get_mut(id).unwrap();
                    let w = dest.width();
                    for (y, src) in data.pixels().chunks(data.width()).enumerate() {
                        let i = (y + top) * w + left;
                        dest.pixels_mut()[i..i + src.len()].copy_from_slice(src);
                    }
                } else {
                    self.textures.insert(*id, (**data).clone());
                }
            }
        }
    }
    fn raster(&self, ctx: &Context, out: FullOutput, size: [usize; 2]) -> image::RgbaImage {
        let [w, h] = size;
        let mut pixels = vec![255u8; w * h * 4];
        for clipped in ctx.tessellate(out.shapes, out.pixels_per_point) {
            let epaint::Primitive::Mesh(mesh) = clipped.primitive else {
                continue;
            };
            let clip = clipped
                .clip_rect
                .intersect(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32)));
            let Some(tex) = self.textures.get(&mesh.texture_id) else {
                continue;
            };
            let cross = |a: Vec2, b: Vec2| a.x * b.y - a.y * b.x;
            for tri in mesh.indices.as_chunks::<3>().0 {
                let [a, b, c] = tri.map(|i| mesh.vertices[i as usize]);
                let area = cross(b.pos - a.pos, c.pos - a.pos);
                if area.abs() < 0.00001 {
                    continue;
                }
                let min = clip.min.max(a.pos.min(b.pos).min(c.pos));
                let max = clip.max.min(a.pos.max(b.pos).max(c.pos));
                for y in (min.y.floor() as usize)..(max.y.ceil() as usize) {
                    for x in (min.x.floor() as usize)..(max.x.ceil() as usize) {
                        let rel = pos2(x as f32 + 0.5003, y as f32 + 0.5001) - a.pos;
                        let t = cross(rel, c.pos - a.pos) / area;
                        let u = cross(b.pos - a.pos, rel) / area;
                        let s = 1. - t - u;
                        if t < 0. || u < 0. || s < 0. {
                            continue;
                        }
                        let uv = a.uv.to_vec2() * s + b.uv.to_vec2() * t + c.uv.to_vec2() * u;
                        let tx =
                            (uv.x * tex.width() as f32 - 0.5).clamp(0., (tex.width() - 1) as f32);
                        let ty =
                            (uv.y * tex.height() as f32 - 0.5).clamp(0., (tex.height() - 1) as f32);
                        let (ix, iy) = (tx as usize, ty as usize);
                        let (fx, fy) = (tx.fract(), ty.fract());
                        let at = |dx: usize, dy: usize| {
                            tex.pixels()[(iy + dy).min(tex.height() - 1) * tex.width()
                                + (ix + dx).min(tex.width() - 1)]
                        };
                        let [aa, bb, cc, dd] = [at(0, 0), at(1, 0), at(0, 1), at(1, 1)];
                        let channel = |k: usize| {
                            let color = a.color[k] as f32 * s
                                + b.color[k] as f32 * t
                                + c.color[k] as f32 * u;
                            let upper = aa[k] as f32 * (1. - fx) + bb[k] as f32 * fx;
                            let lower = cc[k] as f32 * (1. - fx) + dd[k] as f32 * fx;
                            color * (upper * (1. - fy) + lower * fy) / 255.
                        };
                        let inv = 1. - channel(3) / 255.;
                        let i = (y * w + x) * 4;
                        for k in 0..3 {
                            pixels[i + k] = (channel(k) + pixels[i + k] as f32 * inv).round() as u8;
                        }
                    }
                }
            }
        }
        image::RgbaImage::from_raw(w as u32, h as u32, pixels).unwrap()
    }
}

fn render(ctx: &Context, app: &mut Rabbit, canvas: &mut Canvas, size: [usize; 2], name: &str) {
    let [w, h] = size;
    let mut out = FullOutput::default();
    for frame in 0..60 {
        let input = RawInput {
            time: Some(ctx.input(|i| i.time) + 0.16),
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(w as f32, h as f32))),
            max_texture_side: Some(8192),
            ..Default::default()
        };
        out = ctx.run_ui(input, |ui| app.frame(ui));
        canvas.update(&out);
        out.textures_delta.clear();
        if frame >= 2
            && app.media.ready()
            && !matches!(app.overlays.dialog.as_ref(),Some(Dialog::Review(panel)) if !panel.reviewing())
            && !matches!(app.overlays.dialog.as_ref(),Some(Dialog::Bundle(panel)) if !panel.ready())
            && app.overlays.print.as_ref().is_none_or(|d| d.ready())
            && (!app.volumes.visible || frame >= 6 && app.volumes.planned.is_some())
        {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!out.shapes.is_empty());
    if let Some(dir) = std::env::var_os("RABBIT_PREVIEW") {
        let path = std::path::Path::new(&dir);
        std::fs::create_dir_all(path).unwrap();
        canvas
            .raster(ctx, out, size)
            .save(path.join(format!("{name}.png")))
            .unwrap();
    }
}

#[test]
fn editor_rendering() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    let mut canvas = Canvas::default();
    render(&ctx, &mut app, &mut canvas, [1220, 832], "editor");
    app.apply(Cmd::DefaultEditor);
    render(&ctx, &mut app, &mut canvas, [960, 630], "default-editor");
    app.overlays.dialog = Some(Dialog::DefaultEditor(false));
    render(
        &ctx,
        &mut app,
        &mut canvas,
        [640, 420],
        "default-editor-cancel",
    );
    app.overlays.dialog = None;
    app.apply(Cmd::Source);
    render(&ctx, &mut app, &mut canvas, [1220, 832], "source");
    app.apply(Cmd::Split);
    render(&ctx, &mut app, &mut canvas, [1430, 890], "split");
    render(&ctx, &mut app, &mut canvas, [640, 420], "split-small");
    app.apply(Cmd::Split);
    app.apply(Cmd::Source);
    app.apply(Cmd::Dark);
    render(&ctx, &mut app, &mut canvas, [1100, 760], "night");
    app.apply(Cmd::Dark);
    app.apply(Cmd::Find(true));
    render(&ctx, &mut app, &mut canvas, [680, 580], "narrow");
    app.find.dismiss();
    app.tab_mut().view.jump(GUIDE.find("## 记录").unwrap());
    render(&ctx, &mut app, &mut canvas, [1000, 675], "table");
    app.apply(Cmd::Menu(Menu::Export, pos2(940., 51.), true));
    render(&ctx, &mut app, &mut canvas, [1000, 675], "export");
    app.overlays.menu = None;
    app.apply(Cmd::Export(Export::Pdf));
    render(&ctx, &mut app, &mut canvas, [1150, 840], "pdf");
    render(&ctx, &mut app, &mut canvas, [640, 420], "pdf-small");
    app.overlays.print = None;
    app.preview_pdf(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/examples/研究笔记.pdf"));
    render(&ctx, &mut app, &mut canvas, [1150, 840], "import-pdf");
    render(&ctx, &mut app, &mut canvas, [640, 420], "import-pdf-small");
    app.overlays.print = None;
    app.reports
        .record(std::path::Path::new("临时文稿.docx"), false, Ok(&vec![]));
    app.reports.record(
        std::path::Path::new("研究笔记.pdf"),
        true,
        Ok(&vec![
            "已根据 PDF 标签、文字位置和字号恢复文档，请核对多栏、公式与表格。".into(),
            "共导入 1 页，所选范围为 2。".into(),
        ]),
    );
    app.apply(Cmd::Reports);
    render(&ctx, &mut app, &mut canvas, [1080, 760], "reports");
    render(&ctx, &mut app, &mut canvas, [640, 420], "reports-small");
    app.reports = Default::default();
    app.overlays.dialog = None;
    app.apply(Cmd::Help);
    render(&ctx, &mut app, &mut canvas, [800, 620], "keys");
    app.overlays.dialog = None;
    app.apply(Cmd::Commands(false));
    render(&ctx, &mut app, &mut canvas, [1100, 720], "commands");
    app.overlays.commands = None;
    app.apply(Cmd::Format(Format::Link));
    render(&ctx, &mut app, &mut canvas, [1080, 742], "link");
    render(&ctx, &mut app, &mut canvas, [640, 420], "link-small");
    app.overlays.link = None;
    app.apply(Cmd::Gallery(gallery::Kind::Diagram));
    render(&ctx, &mut app, &mut canvas, [1120, 780], "gallery");
    render(&ctx, &mut app, &mut canvas, [640, 420], "gallery-small");
    app.overlays.gallery = None;
    app.apply(Cmd::Gallery(gallery::Kind::Equation));
    render(&ctx, &mut app, &mut canvas, [1120, 780], "equations");
    app.overlays.gallery = None;
    app.apply(Cmd::Batch);
    render(&ctx, &mut app, &mut canvas, [1100, 740], "batch");
    app.batch.add(
        [
            "写作入门.docx",
            "项目记录.pdf",
            "研究笔记.tex",
            "阅读摘录.html",
        ]
        .map(PathBuf::from),
    );
    render(&ctx, &mut app, &mut canvas, [900, 680], "batch-files");
    render(&ctx, &mut app, &mut canvas, [640, 420], "batch-small");
    app.batch.visible = false;
    let start = GUIDE.find("flowchart").unwrap();
    let tab = app.tab_mut();
    tab.edit.mov(start, false);
    tab.view.jump(GUIDE.find("## 把").unwrap());
    tab.view.caret_changed();
    render(&ctx, &mut app, &mut canvas, [1120, 760], "live-preview");
    app.overlays.viewer=Some(viewer::Viewer::new(std::sync::Arc::new(art::Key::Diagram(
        "flowchart TD\n    A[新建草稿] --> B{选择格式}\n    B -->|发布到网页| C[HTML]\n    B -->|打印| D[PDF]\n    B -->|协作| E[Word]".to_string(),false)), None));
    render(&ctx, &mut app, &mut canvas, [980, 720], "diagram");
    render(&ctx, &mut app, &mut canvas, [640, 420], "diagram-small");
    app.overlays.viewer = None;
    app.tab_mut().view.jump(0);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("研究手册");
    for (name, body) in [
        (
            "01 写作与整理/图文编辑.md",
            "# 图文编辑\n在正文中直接修改公式，按住 Ctrl 点击即可查看大图。\n\n## 常用公式模板\n用模板录入分数、根号与矩阵。",
        ),
        (
            "02 实验记录/测量方法.md",
            "# 数据整理\n## 拟合方法\n把公式中的变量名写在表格第一列。",
        ),
        (
            "03 发布/交稿清单.md",
            "# 交稿清单\n- [ ] 核对公式编号和正文中的引用\n- [ ] 检查图注和导出后的分页",
        ),
        (
            "参考资料/数学排版.md",
            "# 数学排版\n\n行内公式适合短表达式，长等式可以单独占行。",
        ),
        ("项目计划.md", "# 时间安排\n\n完成图表与插图。"),
    ] {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, body).unwrap();
    }
    app.open_folder(dir);
    app.workspace.open(true, Some("公式".into()));
    render(&ctx, &mut app, &mut canvas, [1110, 770], "workspace");
    render(&ctx, &mut app, &mut canvas, [640, 420], "workspace-small");
    app.workspace = workspace::Workspace::default();
    let mut sheet = Tab::blank(3);
    sheet.title = "实验记录.md".into();
    sheet.edit = rabbit_markdown::edit::Editor::text(
        "# 秋季种植观察\n\n## 样品记录\n\n| 编号 | 采样地点 | 备注 |\n| ---: | --- | --- |\n| 01 | 北侧温室 | 采样前两小时浇水，叶片鲜绿，茎部有少量水珠。 |\n| 02 | 东侧苗床 | 向阳侧光照充足<br>下次采样时复查东侧枝条。 |\n\n## 每日测量\n\n| 样品 | 周一 | 周二 | 周三 | 周四 | 周五 | 周六 | 周日 | 均值 | 湿度 | 编号 | 备注 |\n| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- | --- |\n| 吊兰 | 20.1 | 21.3 | 22.5 | 23.2 | 25.3 | 25.9 | 25.9 | 23.5 | 60% | A | 温室 |\n| 文竹 | 18.0 | 18.5 | 18.8 | 19.6 | 20.7 | 21.0 | 22.0 | 19.8 | 68% | B | 苗床 |\n",
    );
    sheet.view.reveal = false;
    sheet.view.focused = false;
    app.add_tab(sheet);
    render(&ctx, &mut app, &mut canvas, [1100, 735], "grid");
    let mut draft = Tab::blank(4);
    draft.title = "小组周报.md".into();
    draft.edit = rabbit_markdown::edit::Editor::text(
        "# 小组周报\n\n## 本周进展\n\n- [x] 整理访谈记录\n- [ ] 核对实验结果\n\n## 数据分析\n\n",
    );
    draft.edit.mov(draft.edit.buf.len(), false);
    draft.view.input(
        &ctx,
        &mut draft.edit,
        &[Event::Text("/".into())],
        true,
        true,
        true,
    );
    app.add_tab(draft);
    render(&ctx, &mut app, &mut canvas, [1080, 756], "quick");
    let mut article = Tab::blank(5);
    article.title = "写作手记.md".into();
    let sample = "# 写作手记\n\n每天留一点时间，把脑海里的想法写下来。\n\n## 本周的阅读计划\n\n从书架上找出一本好书，读完以后写一份简短的笔记。\n\n- [x] 选好这周要读的书\n- [ ] 整理读书笔记里的关键段落\n- [ ] 把喜欢的句子分享给朋友\n\n> 阅读给我们材料，写作帮我们理清思路。";
    article.edit = rabbit_markdown::edit::Editor::text(sample);
    let start = sample.find("一本好书").unwrap();
    article.edit.select(start, start + "一本好书".len());
    article.edit.finish_visual_selection(None);
    article.view.focused = true;
    app.add_tab(article);
    render(&ctx, &mut app, &mut canvas, [1060, 706], "selection");
    let mut formula = Tab::blank(6);
    formula.title = "数学手记.md".into();
    let sample = "# 求和与积分\n\n把一个区间分成若干小段，先求和，再让每一段的长度趋近于零。\n\n$$\n\\int_0^1 x^2\\,dx=\\lim_{n\\to\\infty}\\sum_{k=1}^n \\frac{k^2}{n^3}\n$$\n\n## 计算极限\n\n先求前 $n$ 项的平方和，再除以 $n^3$。\n\n$$\nS_n = \n$$\n";
    formula.edit = rabbit_markdown::edit::Editor::text(sample);
    formula.edit.mov(sample.rfind("\n$$").unwrap(), false);
    formula.view.input(
        &ctx,
        &mut formula.edit,
        &[Event::Text(r"\f".into())],
        true,
        true,
        true,
    );
    app.add_tab(formula);
    render(&ctx, &mut app, &mut canvas, [1090, 780], "complete-math");
    let mut code = Tab::blank(7);
    code.title = "编程笔记.md".into();
    code.edit = rabbit_markdown::edit::Editor::text(
        "# 统计一组数的平均值\n\n空数组没有平均值，调用方需要单独处理这种情况。\n\n```rust\nfn mean(data: &[f64]) -> Option<f64> {\n    // 空数组不参与计算\n    if data.is_empty() {\n        return None;\n    }\n    Some(data.iter().sum::<f64>() / data.len() as f64)\n}\n```\n\n## 在 Python 中验证\n\n```python\nfrom statistics import mean\n\nsamples = [12, 18, 21]\nprint(f\"平均值为 {mean(samples):.1f}\")\n```\n\n> **复核清单**\n> - [x] 检查一般输入\n> - [ ] 补充空数组的测试\n",
    );
    code.view.reveal = false;
    code.view.focused = false;
    app.add_tab(code);
    render(&ctx, &mut app, &mut canvas, [1130, 912], "code");
    let fence = app.tab().edit.syntax.blocks[0].start;
    assert!(app.tab_mut().edit.toggle_code_fold(fence));
    app.tab_mut().view.invalidate();
    render(&ctx, &mut app, &mut canvas, [940, 680], "code-folded");
    assert!(app.tab_mut().edit.toggle_code_fold(fence));
    app.tab_mut().view.invalidate();
    let caret = app.tab().edit.syntax.blocks[0].body.start;
    app.tab_mut().edit.mov(caret, false);
    app.apply(Cmd::Language);
    render(&ctx, &mut app, &mut canvas, [1130, 822], "language");
    app.overlays.commands = None;
    let mut long = Tab::blank(8);
    long.title = "城市里的自然观察.md".into();
    long.edit = rabbit_markdown::edit::Editor::text(include_str!(
        "../../docs/examples/城市里的自然观察.md"
    ));
    long.view.reveal = false;
    long.view.focused = false;
    app.add_tab(long);
    render(&ctx, &mut app, &mut canvas, [1160, 866], "contents");
    app.apply(Cmd::Volumes);
    app.volumes.settings.level = 2;
    app.volumes.parent = Some(PathBuf::from("写作手记").join("自然观察"));
    render(&ctx, &mut app, &mut canvas, [1120, 810], "volumes");
    app.apply(Cmd::Dark);
    render(&ctx, &mut app, &mut canvas, [640, 420], "volumes-small");
    app.volumes = Default::default();
    app.apply(Cmd::Dark);
    app.apply(Cmd::Split);
    render(&ctx, &mut app, &mut canvas, [680, 520], "contents-small");

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("观察计划.md");
    let source = "# 城市里的自然观察\n\n## 周六的安排\n\n上午九点在公园东门集合，请带好笔记本。\n\n观察池塘边的蜻蜓和水鸟。\n\n- [ ] 准备相机\n- [ ] 整理观察表\n\n## 记录方法\n\n记录时间、天气和鸟类的活动。\n";
    std::fs::write(&path, source).unwrap();
    let (mut note, _) = Tab::open(&path).unwrap();
    let local = source
        .replace("公园东门", "湿地公园西门")
        .replace("蜻蜓", "蝴蝶")
        .replace("准备相机", "准备相机和望远镜");
    note.edit.replace(0..source.len(), &local);
    std::fs::write(
        &path,
        source
            .replace("公园东门", "植物园南门")
            .replace("水鸟", "白鹭")
            .replace("时间、天气", "时间、温度、天气"),
    )
    .unwrap();
    app.add_tab(note);
    app.apply(Cmd::Compare);
    render(&ctx, &mut app, &mut canvas, [1220, 832], "review");
    assert!(
        matches!(app.overlays.dialog.as_ref(),Some(Dialog::Review(panel)) if panel.reviewing())
    );
    app.apply(Cmd::Dark);
    render(&ctx, &mut app, &mut canvas, [640, 420], "review-small");

    app.overlays.dialog = None;
    app.apply(Cmd::Dark);
    let path = dir.path().join("山间散步.md");
    std::fs::write(&path,"# 山间散步\n\n## 湖边的早晨\n\n沿着碎石铺成的小路向北，阳光从树叶的缝隙中落下来。\n\n![北岸的日出](插图/北岸的日出.png)\n\n## 走进山谷\n\n![山谷](插图/山谷里的小路.png)\n\n![湖面][lake]\n\n[lake]: 插图/湖边的倒影.png\n\n![路线图](https://example.org/trail.png)\n").unwrap();
    let art = dir.path().join("插图");
    std::fs::create_dir(&art).unwrap();
    for (title, sky, sun, land) in [
        ("北岸的日出", "f3ca9c", "ffeed0", "81584f"),
        ("山谷里的小路", "b3d4c9", "fff9cd", "3b625a"),
        ("湖边的倒影", "b5cfea", "fcf9ec", "425577"),
    ] {
        let svg = format!(
            r##"<svg width="380" height="254" xmlns="http://www.w3.org/2000/svg"><rect width="380" height="254" fill="#{sky}"/><circle cx="249" cy="97" r="43" fill="#{sun}"/><path d="M0,163L112,65L187,120L236,75L380,202V254H0Z" fill="#{land}" opacity=".55"/><path d="M0,107L155,171L325,93L380,124V254H0Z" fill="#{land}"/><path d="M191,175Q115,211 235,254H299Q116,211 191,175" fill="#{sun}"/></svg>"##
        );
        let bytes = rabbit_markdown::media::svg(&svg, 1.)
            .unwrap()
            .png()
            .unwrap();
        std::fs::write(art.join(format!("{title}.png")), bytes).unwrap();
    }
    app.add_tab(Tab::open(&path).unwrap().0);
    app.apply(Cmd::Bundle);
    render(&ctx, &mut app, &mut canvas, [1120, 790], "bundle");
    assert!(matches!(app.overlays.dialog.as_ref(),Some(Dialog::Bundle(panel)) if panel.ready()));
    app.apply(Cmd::Dark);
    render(&ctx, &mut app, &mut canvas, [640, 420], "bundle-small");
}

#[test]
fn remote_image_previews() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    let mut canvas = Canvas::default();
    let url = "https://images.example.org/figure.png";
    let mut tab = Tab::blank(1);
    tab.title = "研究笔记.md".into();
    let text = format!(
        "# 一张图的两种用法\n\n## 预览远程配图\n\n![实验记录]({url})\n\n在段落中也能放一张 ![结果图](https://images.example.org/summary.png) 作为参考。\n\n## 离线阅读\n\n将图片转为本地配图后，保存文稿时会一并保存 PNG。"
    );
    tab.edit = rabbit_markdown::edit::Editor::text(&text);
    tab.view.focused = false;
    app.add_tab(tab);
    app.media.remote.set_fetch(|_, _| {
        Ok(include_bytes!("../../docs/examples/rabbit-assets/figure-001.png").to_vec())
    });
    render(&ctx, &mut app, &mut canvas, [1060, 650], "remote-paused");
    app.overlays.viewer = Some(viewer::Viewer::new(
        std::sync::Arc::new(art::Key::Remote(url.into())),
        text.find("实验记录"),
    ));
    render(&ctx, &mut app, &mut canvas, [640, 420], "remote-choice");
    app.apply(Cmd::RemoteDocument);
    render(&ctx, &mut app, &mut canvas, [1000, 720], "remote-preview");
    app.overlays.viewer = None;
    app.apply(Cmd::Dark);
    app.overlays.toast = None;
    render(&ctx, &mut app, &mut canvas, [900, 660], "remote-night");
}

#[test]
fn update_indicators() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    let mut canvas = Canvas::default();
    app.updates.sample("1.2.3");
    render(&ctx, &mut app, &mut canvas, [1060, 650], "updates-dot");
    assert!(app.overlays.dialog.is_none() && app.overlays.toast.is_none());
    app.apply(Cmd::Updates);
    render(&ctx, &mut app, &mut canvas, [640, 420], "updates-available");
    app.prefs.ignored_update = Some("1.2.3".into());
    app.apply(Cmd::Dark);
    render(&ctx, &mut app, &mut canvas, [960, 640], "updates-ignored");
    app.prefs.ignored_update = None;
    app.apply(Cmd::Dark);
    let finish = app.updates.sample_transfer();
    render(
        &ctx,
        &mut app,
        &mut canvas,
        [640, 420],
        "updates-downloading",
    );
    finish();
    render(&ctx, &mut app, &mut canvas, [640, 420], "updates-ready");
}

#[test]
fn colors_in_reading_and_split_modes() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    let mut canvas = Canvas::default();
    let assert_logo = |canvas: &Canvas, app: &Rabbit, theme: ColorTheme, dark: bool| {
        assert_eq!(
            canvas
                .textures
                .get(&app.logo.id())
                .expect("logo texture uploaded")
                .pixels(),
            art::logo_image(theme, dark).pixels()
        );
    };
    app.set_colors(ColorTheme::Mist, false);
    app.apply(Cmd::Colors);
    render(&ctx, &mut app, &mut canvas, [1590, 840], "colors-mist");
    assert_logo(&canvas, &app, ColorTheme::Mist, false);
    app.overlays.menu = None;
    app.set_colors(ColorTheme::Leaf, false);
    render(&ctx, &mut app, &mut canvas, [1050, 720], "colors-leaf");
    assert_logo(&canvas, &app, ColorTheme::Leaf, false);
    app.apply(Cmd::Split);
    app.apply(Cmd::Dark);
    render(&ctx, &mut app, &mut canvas, [1350, 820], "colors-split");
    assert_logo(&canvas, &app, ColorTheme::Leaf, true);
    app.apply(Cmd::Split);
    app.set_colors(ColorTheme::Almond, false);
    render(&ctx, &mut app, &mut canvas, [1050, 720], "colors-almond");
    assert_logo(&canvas, &app, ColorTheme::Almond, false);
    app.set_colors(ColorTheme::Graphite, true);
    app.overlays.dialog = Some(Dialog::Settings(crate::app::settings::Page::Application));
    render(
        &ctx,
        &mut app,
        &mut canvas,
        [900, 640],
        "colors-graphite-settings",
    );
    assert_logo(&canvas, &app, ColorTheme::Graphite, true);
    app.overlays.dialog = None;
    app.set_colors(ColorTheme::Rose, true);
    app.apply(Cmd::Updates);
    render(
        &ctx,
        &mut app,
        &mut canvas,
        [900, 640],
        "colors-rose-updates",
    );
    assert_logo(&canvas, &app, ColorTheme::Rose, true);
    app.overlays.dialog = None;
    app.apply(Cmd::Colors);
    render(&ctx, &mut app, &mut canvas, [640, 420], "colors-compact");
    assert_logo(&canvas, &app, ColorTheme::Rose, true);
}

#[test]
fn body_width_fullscreen_and_compact_controls() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    let mut canvas = Canvas::default();
    let tab = Tab::open(std::path::Path::new("docs/使用指南.md"))
        .unwrap()
        .0;
    app.session.restore(vec![tab], 0);
    app.session.current_mut().id = 1;
    // 3840x2160 at 150% desktop scaling, allowing for window decorations.
    render(&ctx, &mut app, &mut canvas, [2560, 1390], "width-4k");
    app.apply(Cmd::BodyWidth);
    render(&ctx, &mut app, &mut canvas, [1350, 840], "width-panel");
    app.apply(Cmd::Dark);
    app.prefs.body_width = width::Width::Percent(85);
    app.apply(Cmd::BodyWidth);
    render(&ctx, &mut app, &mut canvas, [640, 420], "width-compact");
}

#[test]
fn html_tables_and_openui_rendering() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    let mut canvas = Canvas::default();
    let doc = concat!(
        "# 复杂合并表格与 OpenUI 界面\n\n",
        "支持原生渲染带 `colspan` / `rowspan`、多级表头、对齐与富文本的 HTML 表格，点击单元格即可进入源码编辑。\n\n",
        "<table>\n",
        "  <caption>2026 年 Q1 研发交付与性能基线</caption>\n",
        "  <thead>\n",
        "    <tr>\n",
        "      <th rowspan=\"2\">子系统</th>\n",
        "      <th colspan=\"2\" align=\"center\">吞吐与延迟</th>\n",
        "      <th rowspan=\"2\" align=\"center\">状态</th>\n",
        "    </tr>\n",
        "    <tr>\n",
        "      <th align=\"right\">吞吐 (ops/s)</th>\n",
        "      <th align=\"right\">P99 延迟</th>\n",
        "    </tr>\n",
        "  </thead>\n",
        "  <tbody>\n",
        "    <tr>\n",
        "      <td rowspan=\"2\"><strong>排版引擎</strong></td>\n",
        "      <td align=\"right\"><code>14,200</code></td>\n",
        "      <td align=\"right\">1.8 ms</td>\n",
        "      <td align=\"center\">已达标</td>\n",
        "    </tr>\n",
        "    <tr>\n",
        "      <td colspan=\"2\" align=\"center\">增量重排覆盖 <em>100%</em> 热路径<br>零外部依赖</td>\n",
        "      <td align=\"center\">持续优化</td>\n",
        "    </tr>\n",
        "    <tr>\n",
        "      <td><strong>OpenUI 渲染</strong></td>\n",
        "      <td align=\"right\"><code>6,850</code></td>\n",
        "      <td align=\"right\">4.2 ms</td>\n",
        "      <td align=\"center\">已达标</td>\n",
        "    </tr>\n",
        "  </tbody>\n",
        "  <tfoot>\n",
        "    <tr>\n",
        "      <td>综合评估</td>\n",
        "      <td colspan=\"3\" align=\"right\">全部指标达到 <strong>1.0.5</strong> 发布要求</td>\n",
        "    </tr>\n",
        "  </tfoot>\n",
        "</table>\n\n",
        "## OpenUI 声明式界面预览\n\n",
        "```openui\n",
        "root = Stack([header, metrics, chart, table])\n",
        "header = CardHeader(\"产品运营看板\", \"OpenUI Lang 离线原生渲染\")\n",
        "metrics = Stack([\n",
        "  Card([TextContent(\"月活跃用户\", \"small\"), TextContent(\"48,920\", \"large-heavy\"), Tag(\"+18.4%\", null, null, \"success\")]),\n",
        "  Card([TextContent(\"导出成功率\", \"small\"), TextContent(\"99.94%\", \"large-heavy\"), Tag(\"稳定\", null, null, \"info\")]),\n",
        "  Card([TextContent(\"平均响应\", \"small\"), TextContent(\"3.1 ms\", \"large-heavy\"), Tag(\"-22%\", null, null, \"success\")])\n",
        "], \"row\", \"m\")\n",
        "chart = Card([CardHeader(\"季度增长趋势\"), BarChart([\"Q1\", \"Q2\", \"Q3\", \"Q4\"], [Series(\"新增文档\", [120, 165, 210, 268]), Series(\"导出次数\", [85, 130, 175, 232])], \"grouped\", \"季度\", \"千次\")])\n",
        "table = Card([CardHeader(\"平台构建状态\"), Table([Col(\"目标平台\", \"string\"), Col(\"安装包\", \"string\"), Col(\"状态\", \"string\")], [\n",
        "  [\"Windows (amd64 / x86 / arm64)\", \".msi + .zip\", Tag(\"已就绪\", null, null, \"success\")],\n",
        "  [\"macOS (arm64 / amd64)\", \".pkg + .tar.gz\", Tag(\"已就绪\", null, null, \"success\")],\n",
        "  [\"Linux (amd64 / arm64 / x86)\", \".deb + .tar.gz\", Tag(\"已就绪\", null, null, \"success\")]\n",
        "])])\n",
        "```\n",
    );
    let mut tab = Tab::blank(1);
    tab.edit = rabbit_markdown::edit::Editor::text(doc);
    tab.id = 1;
    tab.view.reveal = false;
    tab.view.focused = false;
    app.session.restore(vec![tab], 0);
    render(&ctx, &mut app, &mut canvas, [1200, 960], "html-table-light");

    // Scroll down to showcase OpenUI block cleanly in light mode.
    app.tab_mut().view.jump(doc.find("## OpenUI").unwrap());
    render(&ctx, &mut app, &mut canvas, [1200, 960], "openui-light");

    // Dark mode views of both HTML table and OpenUI.
    app.apply(Cmd::Dark);
    app.tab_mut().view.jump(0);
    render(&ctx, &mut app, &mut canvas, [1200, 960], "html-table-dark");
    app.tab_mut().view.jump(doc.find("## OpenUI").unwrap());
    render(&ctx, &mut app, &mut canvas, [1200, 960], "openui-dark");

    // Expanded HTML table editing with live preview below in light mode.
    app.apply(Cmd::Dark);
    let cell = doc.find("14,200").unwrap();
    app.tab_mut().edit.mov(cell, false);
    app.tab_mut().view.jump(doc.find("<table>").unwrap());
    app.tab_mut().view.caret_changed();
    render(&ctx, &mut app, &mut canvas, [1180, 920], "html-table-edit");

    // OpenUI Gallery modal in light mode.
    app.apply(Cmd::Gallery(gallery::Kind::OpenUi));
    render(&ctx, &mut app, &mut canvas, [1120, 780], "openui-gallery");
    app.overlays.gallery = None;
}

#[test]
fn table_formulas_rendering() {
    let ctx = Context::default();
    let mut app = Rabbit::build(ctx.clone(), false);
    let mut canvas = Canvas::default();
    let doc = concat!(
        "# 表格中的公式排版\n\n",
        "## Markdown 表格\n\n",
        "| 名称 | 公式 | 说明 |\n",
        "| :--- | :---: | ---: |\n",
        "| 绝对值与条件概率 | $|x|$ 与 $P(A|B) = \\frac{P(A \\cap B)}{P(B)}$ | 价格 $50 |\n",
        "| 转义与范数 | $\\|x\\|$ 与 $\\\\|x\\\\|_2$ | 欧氏范数 |\n",
        "| 二次求根 | 解：$x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}$ | 紧邻文本 |\n",
        "| 增广矩阵 | $\\begin{array}{c|c} 1 & 2 \\\\ 3 & 4 \\end{array}$ | 含竖线 |\n\n",
        "## HTML 合并表格\n\n",
        "<table>\n",
        "  <caption>常用公式汇总：$E = mc^2$</caption>\n",
        "  <thead>\n",
        "    <tr><th rowspan=\"2\">类别</th><th colspan=\"2\" align=\"center\">表达式</th></tr>\n",
        "    <tr><th align=\"center\">行内公式</th><th align=\"right\">独立公式</th></tr>\n",
        "  </thead>\n",
        "  <tbody>\n",
        "    <tr>\n",
        "      <td><strong>不等式</strong></td>\n",
        "      <td align=\"center\">$0<x<1$ 且 $a<b$</td>\n",
        "      <td align=\"right\">$$x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}$$</td>\n",
        "    </tr>\n",
        "    <tr>\n",
        "      <td><strong>分段与积分</strong></td>\n",
        "      <td align=\"center\">$\\int_0^1 x^2\\,dx = \\frac{1}{3}$</td>\n",
        "      <td align=\"right\">$$f(x) = \\begin{cases} -x & x<0 \\\\ x & x \\ge 0 \\end{cases}$$</td>\n",
        "    </tr>\n",
        "    <tr>\n",
        "      <td><strong>代码与 MathML</strong></td>\n",
        "      <td align=\"center\"><code>$a<b$</code></td>\n",
        "      <td align=\"right\"><math><mfrac><mrow><mi>a</mi><mo>+</mo><mi>b</mi></mrow><mn>2</mn></mfrac></math></td>\n",
        "    </tr>\n",
        "  </tbody>\n",
        "</table>\n",
    );
    let mut tab = Tab::blank(1);
    tab.edit = rabbit_markdown::edit::Editor::text(doc);
    tab.id = 1;
    tab.view.reveal = false;
    tab.view.focused = false;
    app.session.restore(vec![tab], 0);
    render(
        &ctx,
        &mut app,
        &mut canvas,
        [1180, 960],
        "table-formulas-light",
    );
    app.apply(Cmd::Dark);
    render(
        &ctx,
        &mut app,
        &mut canvas,
        [1180, 960],
        "table-formulas-dark",
    );
    app.apply(Cmd::Dark);
    app.prefs.zoom = 140;
    app.tab_mut().view.invalidate();
    render(
        &ctx,
        &mut app,
        &mut canvas,
        [680, 960],
        "table-formulas-zoom",
    );
}
