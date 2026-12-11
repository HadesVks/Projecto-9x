//! Transparent 4-row TikTok LIVE Gift Widget PNG overlay renderer for `roblox_live`.
//! Faithful Rust port of `dance_party/roblox_widget.py`.

use crate::canvas::{Canvas, FontBank};
use image::imageops::FilterType;
use image::RgbaImage;
use std::path::{Path, PathBuf};

pub const WIDGET_ROWS: &[(&str, &str)] = &[
    ("gift_bravo.png", "Priority Plus"),
    ("gift_doughnut.png", "Meteor"),
    ("gift_hand_hearts.png", "Fatality"),
    ("gift_corgi.png", "Statue"),
];

/// Render the Roblox live 4-gift overlay widget into a transparent `RgbaImage`.
pub fn render_widget_image(assets_dir: &Path, target_width: u32, fonts: &FontBank) -> RgbaImage {
    let scale = (target_width as f32 / 720.0).max(0.6);
    let icon_sz = (38.0 * scale).round() as u32;
    let row_h = (48.0 * scale).round() as u32;
    let pad_x = (12.0 * scale).round() as u32;
    let pad_y = (8.0 * scale).round() as u32;
    let gap_x = (12.0 * scale).round() as u32;
    let font_sz = (22.0 * scale).round();

    let mut max_txt_w = 0.0f32;
    for &(_, label) in WIDGET_ROWS {
        let w = fonts.measure_width(label, font_sz, true);
        if w > max_txt_w {
            max_txt_w = w;
        }
    }

    let mut canvas_w = pad_x * 2 + icon_sz + gap_x + max_txt_w.ceil() as u32 + (10.0 * scale).round() as u32;
    let mut canvas_h = pad_y * 2 + row_h * (WIDGET_ROWS.len() as u32);
    // Even dimensions for FFmpeg
    canvas_w += canvas_w % 2;
    canvas_h += canvas_h % 2;

    let mut canvas = Canvas::new(canvas_w, canvas_h);
    canvas.clear((0, 0, 0, 0));

    let stroke_w = (2.0 * scale).round().max(1.0);

    for (idx, &(icon_file, label)) in WIDGET_ROWS.iter().enumerate() {
        let y_top = pad_y + (idx as u32) * row_h;
        let mut icon_path = assets_dir.join(icon_file);
        if !icon_path.exists() {
            icon_path = assets_dir.join("gift_rose.png");
        }
        if icon_path.exists()
            && let Ok(img) = image::open(&icon_path)
        {
            let resized = img
                .resize_exact(icon_sz, icon_sz, FilterType::Lanczos3)
                .to_rgba8();
            let iy = y_top + (row_h.saturating_sub(icon_sz)) / 2;
            canvas.blit_rgba(resized.as_raw(), icon_sz, icon_sz, pad_x as i32, iy as i32);
        } else {
            // Fallback glowing badge if icon asset is absent on disk
            let cx = pad_x as f32 + icon_sz as f32 * 0.5;
            let cy = y_top as f32 + row_h as f32 * 0.5;
            canvas.fill_circle(cx, cy, icon_sz as f32 * 0.42, (250, 204, 21, 220));
        }

        let tx = (pad_x + icon_sz + gap_x) as f32;
        let ty = y_top as f32 + (row_h as f32 - font_sz) * 0.5;
        canvas.draw_outlined_text(
            fonts,
            label,
            tx,
            ty,
            font_sz,
            (255, 255, 255, 255),
            (0, 0, 0, 220),
            stroke_w,
            true,
        );
    }

    canvas.to_rgba_image()
}

/// Render and save `roblox_gift_widget_{target_width}.png` into `out_dir`.
pub fn render_roblox_gift_widget(
    assets_dir: &Path,
    out_dir: &Path,
    target_width: u32,
) -> anyhow::Result<PathBuf> {
    let fonts = FontBank::load_system();
    let img = render_widget_image(assets_dir, target_width, &fonts);
    std::fs::create_dir_all(out_dir)?;
    let out_path = out_dir.join(format!("roblox_gift_widget_{target_width}.png"));
    img.save(&out_path)?;
    Ok(out_path)
}
