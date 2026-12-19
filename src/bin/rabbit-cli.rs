//! Optional command line entry point for batch conversions and measurements.
use anyhow::{Context, Result, bail, ensure};
use rabbit_markdown::{convert::Format, edit::Editor, storage, syntax::Structure};
use std::{
    io::Write,
    path::PathBuf,
    time::{Duration, Instant},
};

use rabbit_markdown::convert::pdf::{Paper, PdfImport, PdfMode, PdfSettings};
use rabbit_markdown::convert::{
    self,
    job::{self, Job, Scope},
    volumes,
};

fn main() -> std::process::ExitCode {
    let result = std::thread::Builder::new()
        .name("rabbit-cli".into())
        .stack_size(24 * 1024 * 1024)
        .spawn(run)
        .map_err(anyhow::Error::from)
        .and_then(|worker| {
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("文档处理出现异常"))?
        });
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Rabbit · {e:#}");
            std::process::ExitCode::FAILURE
        }
    }
}
fn execute(
    job: &Job,
    scope: &Scope,
    pdf: Option<PdfSettings>,
    input: Option<&PdfImport>,
) -> Result<()> {
    let notes = job.run_with_options(scope, pdf, input)?;
    show(job, notes)
}
fn show(job: &Job, notes: Vec<String>) -> Result<()> {
    for note in notes {
        eprintln!("提示 · {note}");
    }
    println!(
        "{} → {}  ({} B)",
        job.source.display(),
        job.target.display(),
        job.target.metadata()?.len()
    );
    Ok(())
}
fn output_format(ext: &std::ffi::OsStr) -> Result<Format> {
    let ext = ext.to_string_lossy();
    ensure!(
        ext.len() <= 10 && ext.chars().all(|c| c.is_ascii_alphanumeric() || c == '.'),
        "输出格式无效"
    );
    Format::from_path(&PathBuf::from(format!("out.{ext}")))
}
#[derive(Default)]
struct PdfArgs {
    input: Option<PdfImport>,
    output: Option<PdfSettings>,
}
impl PdfArgs {
    fn parse(
        &mut self,
        flag: &std::ffi::OsStr,
        args: &mut impl Iterator<Item = std::ffi::OsString>,
    ) -> Result<bool> {
        match flag.to_str().unwrap_or_default() {
            "--pages" => {
                let pages = args
                    .next()
                    .context("请指定 PDF 页码，例如 1,3-8")?
                    .to_string_lossy()
                    .into_owned();
                ensure!(!pages.trim().is_empty(), "页码不能为空。");
                self.input.get_or_insert_with(PdfImport::default).pages = pages;
            }
            "--pdf-mode" => {
                let mode = args.next().context("请选择 auto、text 或 ocr")?;
                self.input.get_or_insert_with(PdfImport::default).mode =
                    match mode.to_string_lossy().as_ref() {
                        "auto" => PdfMode::Auto,
                        "text" => PdfMode::Text,
                        "ocr" => PdfMode::Ocr,
                        _ => bail!("--pdf-mode 需要 auto、text 或 ocr。"),
                    };
            }
            "--landscape" | "--no-page-numbers" | "--header" | "--chapters" | "--fixed-tasks" => {
                let settings = self.output.get_or_insert_with(PdfSettings::default);
                if flag == "--landscape" {
                    settings.landscape = true;
                }
                if flag == "--no-page-numbers" {
                    settings.numbers = false;
                }
                if flag == "--header" {
                    settings.header = true;
                }
                if flag == "--chapters" {
                    settings.chapters = true;
                }
                if flag == "--fixed-tasks" {
                    settings.interactive_tasks = false;
                }
            }
            "--paper" | "--margin-mm" | "--font-pt" => {
                let settings = self.output.get_or_insert_with(PdfSettings::default);
                let value = args.next().context("请在页面选项后指定数值或纸张类型")?;
                let value = value.to_string_lossy();
                if flag == "--paper" {
                    settings.paper = Paper::ALL
                        .into_iter()
                        .find(|p| p.name().eq_ignore_ascii_case(&value))
                        .context("可用的纸张类型为 A3、A4、A5、Letter、Legal。")?;
                } else if flag == "--margin-mm" {
                    settings.margin_mm = value.parse().context("页边距需要整数毫米数。")?;
                } else {
                    settings.font_pt = value.parse().context("字号需要整数磅数。")?;
                }
                settings.validate()?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    }
}
fn jobs(args: &mut impl Iterator<Item = std::ffi::OsString>) -> Result<usize> {
    let n = args
        .next()
        .context("缺少并行任务数")?
        .to_string_lossy()
        .parse()
        .context("请输入并行任务数 0 至 8")?;
    ensure!(n <= 8, "并行任务数应为 0 至 8。");
    Ok(n)
}
fn source_document(
    src: &std::path::Path,
    options: Option<PdfImport>,
) -> Result<(
    rabbit_markdown::buffer::Buffer,
    rabbit_markdown::assets::Images,
)> {
    use rabbit_markdown::{assets::Images, buffer::Buffer};
    if convert::needs_import(src) {
        let imported = if let Some(options) = options {
            convert::pdf::PdfSource::open(src)?.import(src, &options)?
        } else {
            convert::import(src)?
        };
        for note in &imported.notes {
            eprintln!("提示 · {note}");
        }
        let mut images = Images::new(storage::parent(src));
        if let Some(dir) = imported.resources {
            images = Images::default();
            images.attach(dir)?;
        }
        Ok((Buffer::new(imported.text), images))
    } else {
        ensure!(
            Format::from_path(src)? == Format::Markdown,
            "请选择 Markdown 或纯文本文件。"
        );
        Ok((
            storage::open(src)?.buffer,
            Images::new(storage::parent(src)),
        ))
    }
}

fn bundle(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    use rabbit_markdown::assets::bundle::Plan;
    let src = PathBuf::from(args.next().context("缺少输入文件")?);
    let dest = PathBuf::from(args.next().context("缺少 ZIP 文件名")?);
    let (mut force, mut strict, mut list) = (false, false, false);
    for option in args {
        match option.to_str().unwrap_or_default() {
            "--force" => force = true,
            "--strict" => strict = true,
            "--list" => list = true,
            _ => bail!("未知打包参数 {}", option.to_string_lossy()),
        }
    }
    let expected = storage::Stamp::read(&dest);
    ensure!(
        list || force || expected.is_none(),
        "目标 ZIP 已存在。请换一个名称，或使用 --force。"
    );
    ensure!(convert::ext(&dest) == "zip", "请选择 .zip 文件名。");
    let (buf, images) = source_document(&src, None)?;
    let name = src.file_name().unwrap_or_default().to_string_lossy();
    let plan = Plan::inspect(buf, images, &name, |_| Ok(()))?;
    for item in plan.items() {
        if let Some(msg) = item.problem() {
            eprintln!("仅保留链接 · {} · {msg}", item.name());
        } else if list {
            println!("{}  ({} B)", item.name(), item.size());
        }
    }
    println!(
        "{} · {} 张配图 · 合计 {} B",
        plan.document(),
        plan.count(),
        plan.bytes()
    );
    ensure!(
        !strict || plan.count() == plan.items().len(),
        "部分配图无法打包，未写入文件。"
    );
    if !list {
        plan.write(&dest, expected, |_| Ok(()))?;
        println!("已打包 {}", dest.display());
    }
    Ok(())
}

fn split(mut args: impl Iterator<Item = std::ffi::OsString>) -> Result<()> {
    let src = PathBuf::from(args.next().context("缺少输入文件")?);
    let dest = PathBuf::from(args.next().context("缺少分卷文件夹名")?);
    let ext = args.next().context("缺少输出格式，如 md、html 或 pdf")?;
    let mut settings = volumes::Settings::new(output_format(&ext)?);
    let mut pdf = PdfArgs::default();
    while let Some(flag) = args.next() {
        if pdf.parse(&flag, &mut args)? {
            continue;
        }
        if flag == "--jobs" {
            settings.jobs = jobs(&mut args)?;
            continue;
        }
        let next = args.next().context("请在分卷选项后输入数值")?;
        match flag.to_str().unwrap_or_default() {
            "--level" => {
                settings.level = next
                    .to_string_lossy()
                    .parse()
                    .context("请输入标题层级 0 至 6")?
            }
            "--size-kib" => {
                settings.kib = next
                    .to_string_lossy()
                    .parse()
                    .context("请输入目标大小 64 至 16384 KiB")?
            }
            _ => bail!("未知分卷参数 {}", flag.to_string_lossy()),
        }
    }
    if let Some(output) = pdf.output {
        ensure!(
            settings.format == Format::Pdf,
            "纸张和页面选项仅适用于 PDF 输出。"
        );
        settings.pdf = output;
    }
    ensure!(
        pdf.input.is_none() || convert::ext(&src) == "pdf",
        "页码和识别选项仅适用于 PDF 输入。"
    );
    settings.validate()?;
    let title = src.file_stem().unwrap_or_default().to_string_lossy();
    let (buf, images) = source_document(&src, pdf.input)?;
    let out = volumes::export(&buf, &images, &dest, &title, settings, &Default::default())?;
    for note in out.notes {
        eprintln!("提示 · {note}");
    }
    println!("共 {} 卷　{}", out.count, out.index.display());
    Ok(())
}
fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let cmd = args.next().unwrap_or_default();
    match cmd.to_str().unwrap_or_default() {
        "convert" => {
            let src = PathBuf::from(args.next().context("缺少输入文件")?);
            let dst = PathBuf::from(args.next().context("缺少输出文件")?);
            let mut scope = Scope::All;
            let mut force = false;
            let mut pdf = PdfArgs::default();
            while let Some(flag) = args.next() {
                if pdf.parse(&flag, &mut args)? {
                    continue;
                }
                match flag.to_str().unwrap_or_default() {
                    "--force" => force = true,
                    "--lines" | "--section" => {
                        ensure!(matches!(scope, Scope::All), "请只指定一个导出范围。");
                        let arg = args.next().context("请在范围选项后输入行号对或标题")?;
                        let arg = arg.to_string_lossy();
                        if flag == "--lines" {
                            let (lo, hi) = arg
                                .split_once(':')
                                .context("请使用 --lines 起始行:末行，例如 --lines 10:25")?;
                            scope = Scope::Lines {
                                first: lo.parse()?,
                                last: hi.parse()?,
                            };
                        } else {
                            scope = Scope::Section(arg.into_owned());
                        }
                    }
                    _ => bail!("未知参数 {}", flag.to_string_lossy()),
                }
            }
            execute(
                &Job::new(src, dst, force)?,
                &scope,
                pdf.output,
                pdf.input.as_ref(),
            )?;
        }
        "split" => split(args)?,
        "bundle" => bundle(args)?,
        "batch" => {
            let dir = PathBuf::from(args.next().context("缺少输入文件夹")?);
            let dest = PathBuf::from(args.next().context("缺少输出文件夹")?);
            let ext = args.next().context("缺少输出格式，如 md、docx 或 pdf")?;
            let mut pdf = PdfArgs::default();
            let mut limit = 0;
            while let Some(flag) = args.next() {
                if pdf.parse(&flag, &mut args)? {
                    continue;
                }
                if flag == "--jobs" {
                    limit = jobs(&mut args)?
                } else {
                    bail!("未知批量参数 {}", flag.to_string_lossy())
                }
            }
            let format = output_format(&ext)?;
            let inputs = job::inputs(&dir)?;
            std::fs::create_dir_all(&dest)?;
            let jobs = job::plan(&inputs, &dest, format)?;
            let mut failures = 0;
            let options = job::BatchOptions {
                jobs: limit,
                pdf: pdf.output,
                input: pdf.input,
            };
            job::run_batch(&jobs, &options, &Default::default(), |event| {
                if let job::BatchEvent::Finished(item, result) = event
                    && let Err(e) = result.and_then(|notes| show(item, notes))
                {
                    failures += 1;
                    eprintln!("{} · {e:#}", item.source.display());
                }
            })?;
            println!(
                "共 {} 份，成功 {} 份，失败 {failures} 份",
                jobs.len(),
                jobs.len() - failures
            );
            ensure!(
                failures == 0,
                "部分文件转换失败，请查看上方的文件名和原因。"
            );
        }
        "bench" => {
            let size = args
                .next()
                .map(|s| s.to_string_lossy().parse::<usize>())
                .transpose()?
                .unwrap_or(256);
            ensure!(
                args.next().is_none() && (1..=8192).contains(&size),
                "大小范围为 1 至 8192 MiB。"
            );
            bench(size)?;
        }
        "--version" | "-V" => println!("Rabbit Markdown {}", env!("CARGO_PKG_VERSION")),
        "--help" | "-h" | "" => println!(
            "Rabbit Markdown {}\n  rabbit-cli convert 输入文件 输出文件 [--lines 10:25 | --section 标题] [--force]\n  rabbit-cli split 输入文件 新建文件夹 输出格式 [--level 0..6] [--size-kib 64..16384] [--jobs 0..8]\n  rabbit-cli batch 输入目录 输出目录 输出格式 [--jobs 0..8]\n  rabbit-cli bundle 输入文件 整理.zip [--list] [--strict] [--force]\n  rabbit-cli bench [MiB]\n\n输入支持 {}。\n输出支持 md、docx、pdf、tex、html。\n行号从 1 开始，包含末行。分卷默认按大小，--level 2 可按一、二级标题分卷。\n--jobs 0 自动选择并行任务数，--jobs 1 逐卷排版以节省内存。\n批量处理当前文件夹中的文档，重名自动编号。\nbundle 打包 Markdown 和引用的本地配图。--list 只列清单，--strict 遇到缺图或远程链接时不生成 ZIP。\n\nconvert、split、batch 输入 PDF 时还可添加\n  --pages 1,3-6,9   --pdf-mode auto|text|ocr\n  页码从 1 开始。auto 自动识别扫描件，text 仅读取文字层和配图，ocr 整页重新识别。\n\nconvert、split、batch 输出 PDF 时还可添加\n  --paper A4|A3|A5|Letter|Legal   --landscape   --margin-mm 8..34\n  --font-pt 9..16   --no-page-numbers   --header   --chapters   --fixed-tasks",
            env!("CARGO_PKG_VERSION"),
            rabbit_markdown::convert::all_inputs().join("、")
        ),
        _ => bail!("未知命令，请使用 rabbit-cli --help"),
    }
    Ok(())
}
fn bench(size: usize) -> Result<()> {
    let mut tmp = tempfile::Builder::new().suffix(".md").tempfile()?;
    let mut row = String::from("大文件阅读与编辑 · Rabbit Markdown | 0123456789 ");
    while row.len() < 127 {
        row.push('x');
    }
    row.push('\n');
    let mut block = row.repeat(8192);
    // Keep each generated line exactly 128 bytes, including its newline.
    let mut head = String::from("# 性能测试 Rabbit");
    while head.len() < 127 {
        head.push(' ');
    }
    head.push('\n');
    block.replace_range(..128, &head);
    assert_eq!(block.len(), 1024 * 1024);
    for _ in 0..size {
        tmp.write_all(block.as_bytes())?;
    }
    tmp.as_file().sync_all()?;
    let path = tmp.into_temp_path();
    let time = Instant::now();
    let opened = storage::open(&path)?;
    let open = time.elapsed();
    let mut editor = Editor::new(opened.buffer, opened.newline, true);
    let mut p = 0;
    for _ in 0..40 {
        let line = editor.buf.line_from(p);
        p = line.next;
        std::hint::black_box(line);
    }
    let first = time.elapsed();
    let start = Instant::now();
    let near_end = editor.buf.line_at(editor.buf.len() - 232);
    let seek = start.elapsed();
    let buf = editor.buf.clone();
    let worker = std::thread::spawn(move || Structure::scan(&buf));
    editor.mov(near_end.start + 3, false);
    let mut latencies = Vec::new();
    for _ in 0..500 {
        let t = Instant::now();
        editor.insert("文");
        std::hint::black_box(editor.current());
        latencies.push(t.elapsed());
    }
    latencies.sort();
    let structure = worker.join().unwrap();
    while editor.buf.indexed() < 1. {
        ensure!(
            !editor.buf.failed() && time.elapsed() < Duration::from_secs(180),
            "索引未完成"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
    let elapsed = time.elapsed();
    assert_eq!(editor.buf.line_count(), Some(8192 * size + 1));
    assert_eq!(structure.headings.len(), size);
    println!(
        "size={size} MiB, lines={}, generated locally (warm filesystem cache), no GUI",
        8192 * size + 1
    );
    println!("open={open:.3?}, editor+first 40 lines incl. open={first:.3?}, tail jump={seek:.3?}");
    println!(
        "500 insertions + read current row: p50={:.3?}, p95={:.3?}, max={:.3?}",
        latencies[249], latencies[474], latencies[499]
    );
    println!("elapsed incl. full outline, line index and edits={elapsed:.3?}");
    Ok(())
}
