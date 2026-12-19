//! Regenerate the Windows multi-resolution icon with `cargo run --example build_icon`.
use image::{
    ExtendedColorType,
    codecs::ico::{IcoEncoder, IcoFrame},
};
fn main() -> anyhow::Result<()> {
    let mut icons = vec![];
    for side in [16, 20, 24, 32, 40, 48, 64, 96, 128, 256] {
        let icon =
            rabbit_markdown::media::svg(include_str!("../assets/rabbit.svg"), side as f32 / 128.)?;
        icons.push(IcoFrame::as_png(
            &icon.pixels,
            side,
            side,
            ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(std::fs::File::create("assets/rabbit.ico")?).encode_images(&icons)?;
    Ok(())
}
