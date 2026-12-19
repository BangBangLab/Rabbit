//! Regenerate the Windows multi-resolution icon with `cargo run --release --example build_icon`.
use anyhow::{Result, ensure};
use image::{
    ExtendedColorType, RgbaImage,
    codecs::ico::{IcoEncoder, IcoFrame},
    imageops::{FilterType, resize},
};
use resvg::tiny_skia;

const SIZES: [u32; 10] = [16, 20, 24, 32, 40, 48, 64, 96, 128, 256];
const SVG: &str = include_str!("../assets/rabbit.svg");

fn master(side: u32) -> Result<RgbaImage> {
    let tree = rabbit_markdown::media::vector(SVG)?;
    let size = tree.size();
    ensure!(size.width() == size.height(), "Rabbit icon must be square");
    let mut pixels = tiny_skia::Pixmap::new(side, side).unwrap();
    let scale = pixels.width() as f32 / size.width();
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    Ok(RgbaImage::from_raw(pixels.width(), pixels.height(), pixels.take()).unwrap())
}

// Filter premultiplied pixels so transparent corners don't leave dark fringes.
// Windows ICO stores PNGs with straight alpha.
fn frame(master: &RgbaImage, side: u32) -> RgbaImage {
    let mut pixels = resize(master, side, side, FilterType::Lanczos3);
    for rgba in pixels.pixels_mut() {
        let a = u16::from(rgba[3]);
        if a < 255 {
            for c in &mut rgba.0[..3] {
                *c = (u16::from(*c) * 255 + a / 2)
                    .checked_div(a)
                    .unwrap_or_default()
                    .min(255) as u8;
            }
        }
    }
    pixels
}

// Windows Installer uses a 493x312 background and a 493x58 header.
// Keep the control area white and derive both bitmaps from the app icon.
fn installer_art(directory: &std::path::Path) -> Result<()> {
    std::fs::create_dir_all(directory)?;
    let source = master(512)?;
    for (name, height, side, x, y) in [("dialog", 312, 88, 38, 93), ("banner", 58, 38, 436, 8)] {
        let mut surface = RgbaImage::from_fn(493, height, |x, y| {
            if height == 312 && x < 164 {
                let shade = ((x + y) / 30) as u8;
                image::Rgba([247 - shade, 246 - shade, 255, 255])
            } else {
                image::Rgba([255, 255, 255, 255])
            }
        });
        image::imageops::overlay(&mut surface, &frame(&source, side), x, y);
        image::DynamicImage::ImageRgba8(surface)
            .into_rgb8()
            .save(directory.join(format!("{name}.bmp")))?;
    }
    Ok(())
}

fn main() -> Result<()> {
    if let Some(output) = std::env::args_os().nth(1) {
        if output == "--installer" {
            let directory = std::env::args_os()
                .nth(2)
                .ok_or_else(|| anyhow::anyhow!("missing artwork directory"))?;
            return installer_art(directory.as_ref());
        }
        // Feed iconutil or a Linux desktop entry without rewriting the ICO.
        frame(&master(1024)?, 1024).save_with_format(output, image::ImageFormat::Png)?;
        return Ok(());
    }
    let master = master(512)?;
    let mut icons = vec![];
    for side in SIZES {
        let pixels = frame(&master, side);
        icons.push(IcoFrame::as_png(
            &pixels,
            side,
            side,
            ExtendedColorType::Rgba8,
        )?);
    }
    IcoEncoder::new(std::fs::File::create("assets/rabbit.ico")?).encode_images(&icons)?;
    Ok(())
}

#[test]
fn explorer_icons_match_the_desktop_svg() -> Result<()> {
    let ico = include_bytes!("../assets/rabbit.ico");
    assert_eq!(&ico[..4], b"\x00\x00\x01\x00");
    assert_eq!(
        usize::from(u16::from_le_bytes([ico[4], ico[5]])),
        SIZES.len()
    );
    let source = master(512)?;
    for (entry, side) in ico[6..].chunks_exact(16).zip(SIZES) {
        // ICO uses zero for the largest (256 px) dimension.
        assert_eq!(&entry[..2], &[side as u8; 2]);
        let length = u32::from_le_bytes(entry[8..12].try_into()?) as usize;
        let offset = u32::from_le_bytes(entry[12..16].try_into()?) as usize;
        let stored = image::load_from_memory(&ico[offset..offset + length])?.into_rgba8();
        assert_eq!(stored.dimensions(), (side, side));
        let expected = frame(&source, side);
        // Allow rounding differences across architectures and PNG encoders.
        let error = stored
            .as_raw()
            .iter()
            .zip(expected.as_raw())
            .map(|(a, b)| u64::from(a.abs_diff(*b)))
            .sum::<u64>();
        assert!(
            error <= stored.as_raw().len() as u64,
            "stale {side}px icon, rebuild with cargo run --release --example build_icon"
        );
    }
    Ok(())
}
