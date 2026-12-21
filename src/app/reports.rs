//! Session-only conversion feedback. A short toast is easy to miss, and
//! one file can produce several warnings (e.g. both fonts and images).
use super::{Rabbit, model::file_name, theme::*};
use eframe::egui::*;
use rabbit_markdown::convert::{ext, pdf::PdfStage};
use std::{
    collections::VecDeque,
    path::{Path, PathBuf},
};

enum Outcome {
    Done,
    Cancelled,
    Failed,
}

struct Report {
    path: PathBuf,
    input: bool,
    outcome: Outcome,
    notes: Vec<String>,
}

#[derive(Default)]
pub(super) struct Reports(VecDeque<Report>);

pub(super) fn describe(stage: PdfStage) -> String {
    match stage {
        PdfStage::Opening => tr!("正在打开 PDF").into(),
        PdfStage::Preparing(n, total) => msg!("准备页面 {0}/{1}", n, total),
        PdfStage::Reading(n, total) => msg!("读取文字 {0}/{1}", n, total),
        PdfStage::Recognizing(page) => msg!("识别第 {0} 页", page),
        PdfStage::Finishing => tr!("整理文稿和配图").into(),
        PdfStage::Cancelled => tr!("正在取消…").into(),
    }
}

impl Reports {
    pub(super) fn available(&self) -> bool {
        !self.0.is_empty()
    }
    pub(super) fn record(
        &mut self,
        path: &Path,
        input: bool,
        result: Result<&Vec<String>, &String>,
    ) {
        let (outcome, mut notes) = match result {
            Ok(notes) => (
                Outcome::Done,
                notes.iter().take(80).cloned().collect::<Vec<_>>(),
            ),
            Err(e) => (Outcome::Failed, vec![e.clone()]),
        };
        if let Ok(all) = result
            && all.len() > notes.len()
        {
            notes.push(msg!("另有 {0} 条提示。", all.len() - notes.len()));
        }
        for s in &mut notes {
            if s.len() > 4096 {
                s.truncate(s.floor_char_boundary(4096));
                s.push('…');
                s.shrink_to_fit();
            }
        }
        self.push(Report {
            path: path.to_owned(),
            input,
            outcome,
            notes,
        });
    }
    pub(super) fn cancelled(&mut self, path: &Path) {
        self.push(Report {
            path: path.to_owned(),
            input: true,
            outcome: Outcome::Cancelled,
            notes: vec![],
        });
    }
    fn push(&mut self, report: Report) {
        self.0.push_front(report);
        self.0.truncate(32);
    }
}

impl Rabbit {
    pub(super) fn report_panel(&mut self, ui: &mut Ui, t: Palette, height: f32) -> Option<PathBuf> {
        let mut retry = None;
        let running = self
            .loading
            .iter()
            .filter_map(|job| Some((&job.path, job.pdf.as_ref()?)));
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(tr!("仅保留本次运行的单篇转换记录"))
                    .font(font(13.))
                    .color(t.minor),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.reports.available()
                    && ui
                        .link(tr!("清除记录"))
                        .on_hover_text(tr!("保留文稿与文件"))
                        .clicked()
                {
                    self.reports.0.clear();
                }
            });
        });
        ui.spacing_mut().item_spacing = vec2(8., 7.);
        ScrollArea::vertical()
            .id_salt("conversion-log")
            .auto_shrink([false, true])
            .max_height(height)
            .show(ui, |ui| {
                let mut empty = true;
                for (path, progress) in running {
                    empty = false;
                    let stage = progress.stage();
                    ui.push_id(path, |ui| {
                        ui.separator();
                        ui.label(RichText::new(file_name(path)).font(bold(14.)).color(t.ink))
                            .on_hover_text(path.to_string_lossy());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(describe(stage))
                                    .color(t.accent)
                                    .font(font(13.)),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if stage != PdfStage::Cancelled
                                    && ui.link(tr!("取消导入")).clicked()
                                {
                                    progress.cancel();
                                }
                            });
                        });
                    });
                }
                for report in &self.reports.0 {
                    empty = false;
                    ui.separator();
                    ui.label(
                        RichText::new(file_name(&report.path))
                            .font(bold(14.))
                            .color(t.ink),
                    )
                    .on_hover_text(report.path.to_string_lossy());
                    let (name, col) = match report.outcome {
                        Outcome::Done if report.input => (tr!("已导入"), t.ok),
                        Outcome::Done => (tr!("已导出"), t.ok),
                        Outcome::Cancelled => (tr!("已取消"), t.minor),
                        Outcome::Failed => (tr!("未完成"), t.error),
                    };
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(name).font(font(13.)).color(col));
                        if report.input && ext(&report.path) == "pdf" {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .link(tr!("重新选页…"))
                                    .on_hover_text(tr!("重新读取原 PDF，在新文稿中导入"))
                                    .clicked()
                                {
                                    retry = Some(report.path.clone());
                                }
                            });
                        }
                    });
                    for note in &report.notes {
                        ui.label(
                            RichText::new(crate::app::i18n::diagnostic(note))
                                .font(font(13.))
                                .color(t.text),
                        );
                    }
                    ui.add_space(4.);
                }
                if empty {
                    ui.add_space(24.);
                    ui.vertical_centered(|ui| {
                        ui.label(RichText::new(tr!("还没有转换记录")).color(t.muted));
                    });
                    ui.add_space(24.);
                }
            });
        retry
    }
}
