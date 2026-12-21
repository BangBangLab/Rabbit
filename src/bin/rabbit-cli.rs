//! Optional command line entry point for batch conversions and measurements.
#[path = "cli/args.rs"]
mod args;
#[path = "cli/bench.rs"]
mod bench;
#[path = "cli/source.rs"]
mod source;

use anyhow::{Result, bail, ensure};
use rabbit_markdown::{
    convert::{
        self,
        job::{self, Job},
        volumes,
    },
    storage,
};
use source::source_document;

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

fn execute(args: args::Convert) -> Result<()> {
    let job = Job::new(args.src, args.dst, args.force)?;
    let notes = job.run_with_options(&args.scope, args.output, args.input.as_ref())?;
    show(&job, notes)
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

fn bundle(
    args::Bundle {
        src,
        dest,
        force,
        strict,
        list,
    }: args::Bundle,
) -> Result<()> {
    use rabbit_markdown::assets::bundle::Plan;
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

fn split(
    args::Split {
        src,
        dest,
        settings,
        input,
    }: args::Split,
) -> Result<()> {
    let title = src.file_stem().unwrap_or_default().to_string_lossy();
    let (buf, images) = source_document(&src, input)?;
    let out = volumes::export(&buf, &images, &dest, &title, settings, &Default::default())?;
    for note in out.notes {
        eprintln!("提示 · {note}");
    }
    println!("共 {} 卷　{}", out.count, out.index.display());
    Ok(())
}

fn batch(
    args::Batch {
        dir,
        dest,
        format,
        options,
    }: args::Batch,
) -> Result<()> {
    let inputs = job::inputs(&dir)?;
    std::fs::create_dir_all(&dest)?;
    let jobs = job::plan(&inputs, &dest, format)?;
    let mut failures = 0;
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
    Ok(())
}

fn run() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let cmd = args.next().unwrap_or_default();
    match cmd.to_str().unwrap_or_default() {
        "convert" => execute(args::convert(args)?)?,
        "split" => split(args::split(args)?)?,
        "bundle" => bundle(args::bundle(args)?)?,
        "batch" => batch(args::batch(args)?)?,
        "bench" => bench::bench(args::bench_size(args)?)?,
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
