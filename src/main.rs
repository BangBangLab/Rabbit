#![cfg_attr(windows, windows_subsystem = "windows")]
#![forbid(unsafe_code)]
mod app;
use eframe::egui;
fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_title("Rabbit")
        .with_inner_size([1220., 832.])
        .with_min_inner_size([640., 420.])
        .with_drag_and_drop(true)
        .with_icon(app::icon());
    let options = eframe::NativeOptions {
        viewport,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Rabbit",
        options,
        Box::new(|cc| Ok(Box::new(app::Rabbit::new(cc)))),
    )
}
