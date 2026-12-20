#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]
mod app;
use eframe::egui;
fn main() -> eframe::Result {
    let Some(startup) = app::updates::startup() else {
        return Ok(());
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title("Rabbit")
        .with_inner_size([1220., 832.])
        .with_min_inner_size([640., 420.])
        .with_drag_and_drop(true)
        .with_icon(app::icon());
    let options = eframe::NativeOptions {
        viewport: startup.viewport(viewport),
        centered: true,
        ..Default::default()
    };
    let ctx = egui::Context::default();
    #[cfg(target_os = "macos")]
    let _finder = app::association::listen(ctx.clone());
    eframe::run_native_ext(
        "Rabbit",
        options,
        Some(ctx),
        Box::new(move |cc| Ok(Box::new(app::Rabbit::new(cc, startup)))),
    )
}
