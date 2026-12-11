//! High-FPS pure-Rust 2D RGBA software canvas built on `tiny-skia` + `ab_glyph` + `image`.
//! Optimized for HADES (i5-8250U AVX2) with zero Python/PIL overhead.

use ab_glyph::{Font, FontArc, PxScale, ScaleFont};
use image::{ImageBuffer, Rgba, RgbaImage};
use std::path::Path;
use std::sync::Arc;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, Rect,
    SpreadMode, Stroke, Transform,
};

pub const FRAME_W: u32 = 720;
pub const FRAME_H: u32 = 1280;

pub const FONT_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
    "/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
];

pub const FONT_REGULAR_CANDIDATES: &[&str] = &[
    "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
    "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
    "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
];

/// RGB color tuple (0..=255).
pub type Rgb = (u8, u8, u8);
/// RGBA color tuple (0..=255).
pub type RgbaColor = (u8, u8, u8, u8);

#[inline]
pub fn lerp_f32(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

#[inline]
pub fn lerp_rgb(c1: Rgb, c2: Rgb, t: f32) -> Rgb {
    let t = t.clamp(0.0, 1.0);
    (
        (c1.0 as f32 + (c2.0 as f32 - c1.0 as f32) * t).clamp(0.0, 255.0) as u8,
        (c1.1 as f32 + (c2.1 as f32 - c1.1 as f32) * t).clamp(0.0, 255.0) as u8,
        (c1.2 as f32 + (c2.2 as f32 - c1.2 as f32) * t).clamp(0.0, 255.0) as u8,
    )
}

#[inline]
fn to_skia_color(c: RgbaColor) -> Color {
    Color::from_rgba8(c.0, c.1, c.2, c.3)
}

/// Cached TrueType fonts loaded once per worker/renderer.
#[derive(Clone)]
pub struct FontBank {
    pub bold: Option<Arc<FontArc>>,
    pub regular: Option<Arc<FontArc>>,
}

impl Default for FontBank {
    fn default() -> Self {
        Self::load_system()
    }
}

impl FontBank {
    pub fn load_system() -> Self {
        let bold = Self::try_load_first(FONT_CANDIDATES).map(Arc::new);
        let regular = Self::try_load_first(FONT_REGULAR_CANDIDATES)
            .map(Arc::new)
            .or_else(|| bold.clone());
        Self { bold, regular }
    }

    fn try_load_first(candidates: &[&str]) -> Option<FontArc> {
        for path in candidates {
            if let Ok(bytes) = std::fs::read(path)
                && let Ok(font) = FontArc::try_from_vec(bytes)
            {
                return Some(font);
            }
        }
        None
    }

    pub fn font(&self, bold: bool) -> Option<&FontArc> {
        if bold {
            self.bold.as_deref().or(self.regular.as_deref())
        } else {
            self.regular.as_deref().or(self.bold.as_deref())
        }
    }

    /// Measure single-line text width in pixels.
    pub fn measure_width(&self, text: &str, size: f32, bold: bool) -> f32 {
        let Some(font) = self.font(bold) else {
            return text.chars().count() as f32 * size * 0.56;
        };
        let scaled = font.as_scaled(PxScale::from(size));
        let mut width = 0.0f32;
        let mut prev = None;
        for ch in text.chars() {
            let gid = scaled.glyph_id(ch);
            if let Some(p) = prev {
                width += scaled.kern(p, gid);
            }
            width += scaled.h_advance(gid);
            prev = Some(gid);
        }
        width
    }

    /// Wrap text to at most `max_lines` fitting within `max_w` pixels.
    pub fn wrap_text(&self, text: &str, size: f32, max_w: f32, max_lines: usize, bold: bool) -> Vec<String> {
        let words: Vec<&str> = text.split_whitespace().collect();
        if words.is_empty() || max_lines == 0 {
            return Vec::new();
        }
        let mut lines: Vec<String> = Vec::with_capacity(max_lines);
        let mut cur = String::new();
        for w in words {
            let cand = if cur.is_empty() {
                w.to_string()
            } else {
                format!("{cur} {w}")
            };
            if self.measure_width(&cand, size, bold) <= max_w {
                cur = cand;
            } else {
                if !cur.is_empty() {
                    lines.push(cur);
                }
                cur = w.to_string();
                if lines.len() >= max_lines - 1 {
                    break;
                }
            }
        }
        if !cur.is_empty() && lines.len() < max_lines {
            lines.push(cur);
        }
        if lines.len() == max_lines
            && let Some(last) = lines.last_mut()
        {
            while last.chars().count() > 4 && self.measure_width(last, size, bold) > max_w {
                let mut chars: Vec<char> = last.chars().collect();
                chars.truncate(chars.len().saturating_sub(2));
                chars.push('…');
                *last = chars.into_iter().collect();
            }
        }
        lines
    }
}

/// Reusable RGBA software canvas backed by `tiny_skia::Pixmap`.
pub struct Canvas {
    pixmap: Pixmap,
    width: u32,
    height: u32,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Self {
        let w = width.max(2);
        let h = height.max(2);
        let pixmap = Pixmap::new(w, h).expect("valid canvas dimensions");
        Self {
            pixmap,
            width: w,
            height: h,
        }
    }

    #[inline]
    pub fn width(&self) -> u32 {
        self.width
    }

    #[inline]
    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn clear(&mut self, color: RgbaColor) {
        self.pixmap.fill(to_skia_color(color));
    }

    /// Raw premultiplied RGBA bytes of the underlying pixmap (length = w * h * 4).
    #[inline]
    pub fn raw_premultiplied(&self) -> &[u8] {
        self.pixmap.data()
    }

    /// Convert to straight (unpremultiplied) RGBA bytes for FFmpeg `-pix_fmt rgba` or PNG encoding.
    pub fn to_rgba_bytes(&self) -> Vec<u8> {
        let src = self.pixmap.data();
        let mut out = vec![0u8; src.len()];
        for (dst_px, src_px) in out.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0.iter()) {
            let a = src_px[3];
            if a == 255 {
                dst_px.copy_from_slice(src_px);
            } else if a == 0 {
                dst_px[0] = 0;
                dst_px[1] = 0;
                dst_px[2] = 0;
                dst_px[3] = 0;
            } else {
                let inv = 255.0 / (a as f32);
                dst_px[0] = ((src_px[0] as f32) * inv).min(255.0) as u8;
                dst_px[1] = ((src_px[1] as f32) * inv).min(255.0) as u8;
                dst_px[2] = ((src_px[2] as f32) * inv).min(255.0) as u8;
                dst_px[3] = a;
            }
        }
        out
    }

    /// Fast copy into a pre-allocated straight RGBA buffer (zero per-frame allocation).
    pub fn write_rgba_into(&self, dst: &mut Vec<u8>) {
        let src = self.pixmap.data();
        dst.resize(src.len(), 0);
        for (dst_px, src_px) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0.iter()) {
            let a = src_px[3];
            if a == 255 {
                dst_px.copy_from_slice(src_px);
            } else if a == 0 {
                dst_px.fill(0);
            } else {
                let inv = 255.0 / (a as f32);
                dst_px[0] = ((src_px[0] as f32) * inv).min(255.0) as u8;
                dst_px[1] = ((src_px[1] as f32) * inv).min(255.0) as u8;
                dst_px[2] = ((src_px[2] as f32) * inv).min(255.0) as u8;
                dst_px[3] = a;
            }
        }
    }

    pub fn to_rgba_image(&self) -> RgbaImage {
        let bytes = self.to_rgba_bytes();
        ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(self.width, self.height, bytes)
            .expect("canvas buffer matches dimensions")
    }

    pub fn encode_png(&self) -> anyhow::Result<Vec<u8>> {
        let img = self.to_rgba_image();
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png)?;
        Ok(buf.into_inner())
    }

    pub fn save_png(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let img = self.to_rgba_image();
        img.save(path)?;
        Ok(())
    }

    /// Blit a straight-RGBA byte slice (e.g. decoded video frame or icon) at `(dx, dy)`.
    pub fn blit_rgba(&mut self, src: &[u8], sw: u32, sh: u32, dx: i32, dy: i32) {
        let cw = self.width as i32;
        let ch = self.height as i32;
        let dst = self.pixmap.data_mut();
        for sy in 0..sh as i32 {
            let ty = dy + sy;
            if ty < 0 || ty >= ch {
                continue;
            }
            for sx in 0..sw as i32 {
                let tx = dx + sx;
                if tx < 0 || tx >= cw {
                    continue;
                }
                let si = ((sy as u32 * sw + sx as u32) * 4) as usize;
                let sa = src[si + 3] as u32;
                if sa == 0 {
                    continue;
                }
                let di = ((ty as u32 * self.width + tx as u32) * 4) as usize;
                if sa == 255 {
                    dst[di] = src[si];
                    dst[di + 1] = src[si + 1];
                    dst[di + 2] = src[si + 2];
                    dst[di + 3] = 255;
                } else {
                    let sr = (src[si] as u32 * sa + 127) / 255;
                    let sg = (src[si + 1] as u32 * sa + 127) / 255;
                    let sb = (src[si + 2] as u32 * sa + 127) / 255;
                    let inv = 255 - sa;
                    dst[di] = (sr + (dst[di] as u32 * inv + 127) / 255).min(255) as u8;
                    dst[di + 1] = (sg + (dst[di + 1] as u32 * inv + 127) / 255).min(255) as u8;
                    dst[di + 2] = (sb + (dst[di + 2] as u32 * inv + 127) / 255).min(255) as u8;
                    dst[di + 3] = (sa + (dst[di + 3] as u32 * inv + 127) / 255).min(255) as u8;
                }
            }
        }
    }

    /// Blit a full-size RGB24 buffer directly onto the canvas (fast path for VTuber video frames).
    pub fn copy_rgb24_fullscreen(&mut self, rgb: &[u8]) {
        let expected = (self.width * self.height * 3) as usize;
        if rgb.len() < expected {
            return;
        }
        let dst = self.pixmap.data_mut();
        for (dst_px, src_px) in dst.as_chunks_mut::<4>().0.iter_mut().zip(rgb.as_chunks::<3>().0.iter()) {
            dst_px[0] = src_px[0];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[2];
            dst_px[3] = 255;
        }
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: RgbaColor) {
        if w <= 0.0 || h <= 0.0 || color.3 == 0 {
            return;
        }
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = false;
        self.pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }

    pub fn fill_vertical_gradient(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        top: RgbaColor,
        bot: RgbaColor,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let Some(rect) = Rect::from_xywh(x, y, w, h) else {
            return;
        };
        let Some(shader) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            vec![
                GradientStop::new(0.0, to_skia_color(top)),
                GradientStop::new(1.0, to_skia_color(bot)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let paint = Paint {
            shader,
            anti_alias: false,
            ..Default::default()
        };
        self.pixmap.fill_rect(rect, &paint, Transform::identity(), None);
    }

    pub fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, color: RgbaColor) {
        if w <= 0.0 || h <= 0.0 || color.3 == 0 {
            return;
        }
        let Some(path) = rounded_rect_path(x, y, w, h, r) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        stroke_width: f32,
        color: RgbaColor,
    ) {
        if w <= 0.0 || h <= 0.0 || stroke_width <= 0.0 || color.3 == 0 {
            return;
        }
        let Some(path) = rounded_rect_path(x, y, w, h, r) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: stroke_width,
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, color: RgbaColor) {
        if radius <= 0.0 || color.3 == 0 {
            return;
        }
        let Some(path) = PathBuilder::from_circle(cx, cy, radius) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn stroke_circle(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        stroke_width: f32,
        color: RgbaColor,
    ) {
        if radius <= 0.0 || stroke_width <= 0.0 || color.3 == 0 {
            return;
        }
        let Some(path) = PathBuilder::from_circle(cx, cy, radius) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: stroke_width,
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn fill_ellipse(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, color: RgbaColor) {
        if rx <= 0.0 || ry <= 0.0 || color.3 == 0 {
            return;
        }
        let Some(rect) = Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0) else {
            return;
        };
        let Some(path) = PathBuilder::from_oval(rect) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn stroke_ellipse(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        stroke_width: f32,
        color: RgbaColor,
    ) {
        if rx <= 0.0 || ry <= 0.0 || stroke_width <= 0.0 || color.3 == 0 {
            return;
        }
        let Some(rect) = Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0) else {
            return;
        };
        let Some(path) = PathBuilder::from_oval(rect) else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        let stroke = Stroke {
            width: stroke_width,
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    pub fn fill_polygon(&mut self, points: &[(f32, f32)], color: RgbaColor) {
        if points.len() < 3 || color.3 == 0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(points[0].0, points[0].1);
        for &(px, py) in &points[1..] {
            pb.line_to(px, py);
        }
        pb.close();
        let Some(path) = pb.finish() else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        self.pixmap
            .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    }

    pub fn draw_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        width: f32,
        color: RgbaColor,
    ) {
        if width <= 0.0 || color.3 == 0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(x0, y0);
        pb.line_to(x1, y1);
        let Some(path) = pb.finish() else {
            return;
        };
        let mut paint = Paint::default();
        paint.set_color(to_skia_color(color));
        paint.anti_alias = true;
        let stroke = Stroke {
            width,
            line_cap: tiny_skia::LineCap::Round,
            ..Default::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), None);
    }

    /// Rasterize text using `ab_glyph` at top-left `(x, y)` with alpha compositing.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_text(
        &mut self,
        fonts: &FontBank,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        color: RgbaColor,
        bold: bool,
    ) {
        if text.is_empty() || color.3 == 0 {
            return;
        }
        let Some(font) = fonts.font(bold) else {
            return;
        };
        let scale = PxScale::from(size);
        let scaled = font.as_scaled(scale);
        let baseline_y = y + scaled.ascent();
        let mut caret_x = x;
        let mut prev_id = None;
        let cw = self.width as i32;
        let ch = self.height as i32;
        let dst = self.pixmap.data_mut();

        for ch_char in text.chars() {
            let gid = scaled.glyph_id(ch_char);
            if let Some(p) = prev_id {
                caret_x += scaled.kern(p, gid);
            }
            let glyph = gid.with_scale_and_position(scale, ab_glyph::point(caret_x, baseline_y));
            if let Some(outlined) = font.outline_glyph(glyph) {
                let bounds = outlined.px_bounds();
                let gx0 = bounds.min.x as i32;
                let gy0 = bounds.min.y as i32;
                outlined.draw(|px, py, cov| {
                    let cov = cov.clamp(0.0, 1.0);
                    let alpha = (cov * color.3 as f32) as u32;
                    if alpha == 0 {
                        return;
                    }
                    let tx = gx0 + px as i32;
                    let ty = gy0 + py as i32;
                    if tx < 0 || tx >= cw || ty < 0 || ty >= ch {
                        return;
                    }
                    let di = ((ty as u32 * self.width + tx as u32) * 4) as usize;
                    let sr = (color.0 as u32 * alpha + 127) / 255;
                    let sg = (color.1 as u32 * alpha + 127) / 255;
                    let sb = (color.2 as u32 * alpha + 127) / 255;
                    let inv = 255 - alpha;
                    dst[di] = (sr + (dst[di] as u32 * inv + 127) / 255).min(255) as u8;
                    dst[di + 1] = (sg + (dst[di + 1] as u32 * inv + 127) / 255).min(255) as u8;
                    dst[di + 2] = (sb + (dst[di + 2] as u32 * inv + 127) / 255).min(255) as u8;
                    dst[di + 3] = (alpha + (dst[di + 3] as u32 * inv + 127) / 255).min(255) as u8;
                });
            }
            caret_x += scaled.h_advance(gid);
            prev_id = Some(gid);
        }
    }

    /// Draw text with a crisp dark outline for readability on mobile broadcasts.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_outlined_text(
        &mut self,
        fonts: &FontBank,
        text: &str,
        x: f32,
        y: f32,
        size: f32,
        fill: RgbaColor,
        outline: RgbaColor,
        stroke_px: f32,
        bold: bool,
    ) {
        if stroke_px > 0.0 && outline.3 > 0 {
            let s = stroke_px;
            for &(ox, oy) in &[
                (-s, 0.0),
                (s, 0.0),
                (0.0, -s),
                (0.0, s),
                (-s * 0.7, -s * 0.7),
                (s * 0.7, -s * 0.7),
                (-s * 0.7, s * 0.7),
                (s * 0.7, s * 0.7),
            ] {
                self.draw_text(fonts, text, x + ox, y + oy, size, outline, bold);
            }
        }
        self.draw_text(fonts, text, x, y, size, fill, bold);
    }

    /// Draw horizontally centered outlined text around `cx`.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_centered_text(
        &mut self,
        fonts: &FontBank,
        text: &str,
        cx: f32,
        y: f32,
        size: f32,
        fill: RgbaColor,
        outline: RgbaColor,
        stroke_px: f32,
        bold: bool,
    ) {
        let w = fonts.measure_width(text, size, bold);
        self.draw_outlined_text(fonts, text, cx - w * 0.5, y, size, fill, outline, stroke_px, bold);
    }

    /// Apply a full-screen additive/alpha flash (e.g. Nuke detonation or Goku transformation).
    pub fn apply_flash(&mut self, color: Rgb, alpha: f32) {
        let a = (alpha.clamp(0.0, 1.0) * 255.0) as u8;
        if a > 0 {
            self.fill_rect(0.0, 0.0, self.width as f32, self.height as f32, (color.0, color.1, color.2, a));
        }
    }
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    if r <= 0.01 {
        let rect = Rect::from_xywh(x, y, w, h)?;
        return Some(PathBuilder::from_rect(rect));
    }
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}
