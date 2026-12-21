//! Parse command arguments before opening the source or creating any output.
use anyhow::{Context, Result, bail, ensure};
use rabbit_markdown::convert::{
    self, Format,
    job::{BatchOptions, Scope},
    pdf::{Paper, PdfImport, PdfMode, PdfSettings},
    volumes,
};
use std::{ffi::OsString, path::PathBuf};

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
        args: &mut impl Iterator<Item = OsString>,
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
fn jobs(args: &mut impl Iterator<Item = OsString>) -> Result<usize> {
    let n = args
        .next()
        .context("缺少并行任务数")?
        .to_string_lossy()
        .parse()
        .context("请输入并行任务数 0 至 8")?;
    ensure!(n <= 8, "并行任务数应为 0 至 8。");
    Ok(n)
}

pub(super) struct Convert {
    pub src: PathBuf,
    pub dst: PathBuf,
    pub scope: Scope,
    pub force: bool,
    pub input: Option<PdfImport>,
    pub output: Option<PdfSettings>,
}

pub(super) fn convert(mut args: impl Iterator<Item = OsString>) -> Result<Convert> {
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
    Ok(Convert {
        src,
        dst,
        scope,
        force,
        input: pdf.input,
        output: pdf.output,
    })
}

pub(super) struct Bundle {
    pub src: PathBuf,
    pub dest: PathBuf,
    pub force: bool,
    pub strict: bool,
    pub list: bool,
}

pub(super) fn bundle(mut args: impl Iterator<Item = OsString>) -> Result<Bundle> {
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
    Ok(Bundle {
        src,
        dest,
        force,
        strict,
        list,
    })
}

pub(super) struct Split {
    pub src: PathBuf,
    pub dest: PathBuf,
    pub settings: volumes::Settings,
    pub input: Option<PdfImport>,
}

pub(super) fn split(mut args: impl Iterator<Item = OsString>) -> Result<Split> {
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
    Ok(Split {
        src,
        dest,
        settings,
        input: pdf.input,
    })
}

pub(super) struct Batch {
    pub dir: PathBuf,
    pub dest: PathBuf,
    pub format: Format,
    pub options: BatchOptions,
}

pub(super) fn batch(mut args: impl Iterator<Item = OsString>) -> Result<Batch> {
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
    let options = BatchOptions {
        jobs: limit,
        pdf: pdf.output,
        input: pdf.input,
    };
    Ok(Batch {
        dir,
        dest,
        format,
        options,
    })
}

pub(super) fn bench_size(mut args: impl Iterator<Item = OsString>) -> Result<usize> {
    let size = args
        .next()
        .map(|s| s.to_string_lossy().parse::<usize>())
        .transpose()?
        .unwrap_or(256);
    ensure!(
        args.next().is_none() && (1..=8192).contains(&size),
        "大小范围为 1 至 8192 MiB。"
    );
    Ok(size)
}
