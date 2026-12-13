//! High-FPS pure-Rust pseudo-3D perspective software renderer for War/Arena/Beyblade modes.
//! Optimized for HADES (i5-8250U AVX2) using `tiny-skia` without Python/PIL/OpenGL overhead.

use crate::canvas::{Canvas, FRAME_H, FRAME_W, Rgb, RgbaColor};
use std::f32::consts::PI;

pub const RENDER_W: f32 = FRAME_W as f32;
pub const RENDER_H: f32 = FRAME_H as f32;

/// 3D vector helper.
#[derive(Debug, Clone, Copy, Default)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    #[inline]
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }

    #[inline]
    pub fn minus(self, o: Self) -> Self {
        Self::new(self.x - o.x, self.y - o.y, self.z - o.z)
    }

    #[inline]
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    #[inline]
    pub fn cross(self, o: Self) -> Self {
        Self::new(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }

    #[inline]
    pub fn normalize(self) -> Self {
        let len = (self.x * self.x + self.y * self.y + self.z * self.z).sqrt().max(1e-6);
        Self::new(self.x / len, self.y / len, self.z / len)
    }
}

/// Column-major 4x4 projection/view matrix.
#[derive(Debug, Clone, Copy)]
pub struct Mat4(pub [[f32; 4]; 4]);

impl Mat4 {
    pub fn perspective(fov_deg: f32, aspect: f32, near: f32, far: f32) -> Self {
        let f = 1.0 / (fov_deg.to_radians() * 0.5).tan();
        let mut m = [[0.0f32; 4]; 4];
        m[0][0] = f / aspect.max(1e-4);
        m[1][1] = f;
        m[2][2] = (far + near) / (near - far);
        m[2][3] = -1.0;
        m[3][2] = (2.0 * far * near) / (near - far);
        Self(m)
    }

    pub fn look_at(eye: Vec3, target: Vec3, up: Vec3) -> Self {
        let f = target.minus(eye).normalize();
        let s = f.cross(up).normalize();
        let u = s.cross(f);
        Self([
            [s.x, u.x, -f.x, 0.0],
            [s.y, u.y, -f.y, 0.0],
            [s.z, u.z, -f.z, 0.0],
            [-s.dot(eye), -u.dot(eye), f.dot(eye), 1.0],
        ])
    }

    pub fn mul_mat(self, rhs: Self) -> Self {
        let mut out = [[0.0f32; 4]; 4];
        for c in 0..4 {
            for r in 0..4 {
                out[c][r] = self.0[0][r] * rhs.0[c][0]
                    + self.0[1][r] * rhs.0[c][1]
                    + self.0[2][r] * rhs.0[c][2]
                    + self.0[3][r] * rhs.0[c][3];
            }
        }
        Self(out)
    }
}

/// Project a 3D world point `(x, y, z)` to 2D screen coordinates `(sx, sy, depth, scale)`.
pub fn project_world_to_screen(pos: Vec3, vp: &Mat4, width: f32, height: f32) -> Option<(f32, f32, f32, f32)> {
    let m = &vp.0;
    let cx = m[0][0] * pos.x + m[1][0] * pos.y + m[2][0] * pos.z + m[3][0];
    let cy = m[0][1] * pos.x + m[1][1] * pos.y + m[2][1] * pos.z + m[3][1];
    let cz = m[0][2] * pos.x + m[1][2] * pos.y + m[2][2] * pos.z + m[3][2];
    let cw = m[0][3] * pos.x + m[1][3] * pos.y + m[2][3] * pos.z + m[3][3];
    if cw <= 0.1 {
        return None;
    }
    let inv_w = 1.0 / cw;
    let ndc_x = cx * inv_w;
    let ndc_y = cy * inv_w;
    let ndc_z = cz * inv_w;
    let sx = (ndc_x * 0.5 + 0.5) * width;
    let sy = (0.5 - ndc_y * 0.5) * height;
    let px_scale = (height * 0.85 * inv_w).clamp(4.0, 260.0);
    Some((sx, sy, ndc_z, px_scale))
}

/// Concave Beystadium bowl floor height at `(x, z)` matching `war_renderer_3d.py`.
#[inline]
pub fn spinner_bowl_height(x: f32, z: f32) -> f32 {
    let r = x.hypot(z);
    let frac = (r / 6.2).clamp(0.0, 1.0);
    0.10 + frac * frac * 0.95
}

/// Drawable 3D entity instance submitted to `WarRenderer3D`.
#[derive(Debug, Clone)]
pub struct DrawInstance {
    pub kind: InstanceKind,
    pub pos: Vec3,
    pub yaw: f32,
    pub turret_yaw: f32,
    pub scale: f32,
    pub color: Rgb,
    pub accent: Rgb,
    pub hp_ratio: Option<f32>,
    pub shield: bool,
    pub hit_flash: bool,
    pub label: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstanceKind {
    Trooper,
    Tank,
    Heli,
    Artillery,
    Titan,
    FighterJet,
    Outpost,
    OutpostRuins,
    BaseCitadel,
    Beyblade,
    ProjectileShell,
    ProjectileMissile,
    ProjectileNuke,
    VfxExplosion,
    VfxRing,
    VfxSmoke,
    VfxMushroom,
    VfxBeam,
    Crater,
    SupplyCrate,
}

/// Pure-Rust software 3D scene renderer.
pub struct WarRenderer3D {
    pub width: f32,
    pub height: f32,
}

impl Default for WarRenderer3D {
    fn default() -> Self {
        Self::new(RENDER_W, RENDER_H)
    }
}

impl WarRenderer3D {
    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }

    pub fn compute_camera(
        &self,
        style: &str,
        now: f64,
        shake_power: f32,
        frontline_z: f32,
    ) -> Mat4 {
        let t = now as f32;
        let sx = (t * 47.0).sin() * shake_power * 0.22;
        let sy = (t * 61.0).cos() * shake_power * 0.16;
        let (eye, target, fov) = match style {
            "faction_war" => {
                let z_bias = frontline_z.clamp(-2.0, 2.0) * 0.25;
                (
                    Vec3::new(sx, 14.8 + sy, 14.2 + z_bias),
                    Vec3::new(0.0, 0.3, z_bias * 0.5),
                    46.0,
                )
            }
            "spinner_clash" => (
                Vec3::new((t * 0.18).sin() * 1.4 + sx, 13.5 + sy, 10.6),
                Vec3::new(0.0, 0.4, 0.0),
                44.0,
            ),
            "king_duel" => (
                Vec3::new((t * 0.15).sin() * 1.6 + sx, 13.2 + sy, 11.4),
                Vec3::new(0.0, 0.6, 0.0),
                45.0,
            ),
            _ => (
                Vec3::new((t * 0.14).sin() * 1.2 + sx, 13.6 + sy, 11.2),
                Vec3::new(0.0, 0.3, 0.0),
                45.0,
            ),
        };
        let proj = Mat4::perspective(fov, self.width / self.height, 0.4, 80.0);
        let view = Mat4::look_at(eye, target, Vec3::new(0.0, 1.0, 0.0));
        proj.mul_mat(view)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render_scene(
        &self,
        canvas: &mut Canvas,
        style: &str,
        now: f64,
        vp: &Mat4,
        instances: &[DrawInstance],
        storm_radius: f32,
        sector_control: f32,
        nuke_flash_alpha: f32,
    ) {
        // 1. Tactical sky / atmosphere backdrop
        let (top_c, bot_c) = match style {
            "faction_war" => ((14, 22, 34, 255), (28, 36, 46, 255)),
            "spinner_clash" => ((12, 16, 38, 255), (24, 22, 54, 255)),
            "king_duel" => ((22, 16, 30, 255), (42, 26, 36, 255)),
            _ => ((16, 20, 30, 255), (34, 30, 38, 255)),
        };
        canvas.fill_vertical_gradient(0.0, 0.0, self.width, self.height, top_c, bot_c);

        // 2. Environment geometry (ground, river, bridges, arena rings)
        self.draw_environment(canvas, style, now, vp, storm_radius, sector_control);

        // 3. Project & depth-sort all 3D instances back-to-front (painter's algorithm)
        let mut projected: Vec<(f32, f32, f32, f32, &DrawInstance)> = Vec::with_capacity(instances.len());
        for inst in instances {
            if let Some((sx, sy, depth, scale)) = project_world_to_screen(inst.pos, vp, self.width, self.height) {
                projected.push((depth, sx, sy, scale, inst));
            }
        }
        projected.sort_by(|a, b| b.0.total_cmp(&a.0));

        for &(_, sx, sy, px_scale, inst) in &projected {
            self.draw_instance(canvas, sx, sy, px_scale, inst, now as f32);
        }

        // 4. Optional nuke detonation flash
        if nuke_flash_alpha > 0.01 {
            canvas.apply_flash((255, 244, 214), nuke_flash_alpha);
        }
    }

    fn draw_environment(
        &self,
        canvas: &mut Canvas,
        style: &str,
        now: f64,
        vp: &Mat4,
        storm_radius: f32,
        sector_control: f32,
    ) {
        let project_poly = |pts: &[(f32, f32, f32)]| -> Vec<(f32, f32)> {
            pts.iter()
                .filter_map(|&(x, y, z)| {
                    project_world_to_screen(Vec3::new(x, y, z), vp, self.width, self.height)
                        .map(|(sx, sy, _, _)| (sx, sy))
                })
                .collect()
        };

        if style == "faction_war" {
            // Valley floor
            let ground = project_poly(&[
                (-6.2, 0.0, -9.2),
                (6.2, 0.0, -9.2),
                (6.2, 0.0, 9.2),
                (-6.2, 0.0, 9.2),
            ]);
            canvas.fill_polygon(&ground, (46, 56, 48, 255));

            // Tactical grid lines
            for gx in -5..=5 {
                let x = gx as f32;
                if let (Some(a), Some(b)) = (
                    project_world_to_screen(Vec3::new(x, 0.01, -8.5), vp, self.width, self.height),
                    project_world_to_screen(Vec3::new(x, 0.01, 8.5), vp, self.width, self.height),
                ) {
                    canvas.draw_line(a.0, a.1, b.0, b.1, 1.0, (255, 255, 255, 22));
                }
            }

            // Central river canyon
            let wave = ((now as f32) * 2.5).sin() * 8.0;
            let river = project_poly(&[
                (-6.2, -0.05, -1.35),
                (6.2, -0.05, -1.35),
                (6.2, -0.05, 1.35),
                (-6.2, -0.05, 1.35),
            ]);
            canvas.fill_polygon(
                &river,
                (
                    (22.0 + wave * 0.4).clamp(0.0, 255.0) as u8,
                    (78.0 + wave).clamp(0.0, 255.0) as u8,
                    124,
                    255,
                ),
            );

            // Twin Steel Truss Bridges at x = -2.65 and +2.65
            for &bx in &[-2.65f32, 2.65f32] {
                let bridge = project_poly(&[
                    (bx - 0.85, 0.04, -1.65),
                    (bx + 0.85, 0.04, -1.65),
                    (bx + 0.85, 0.04, 1.65),
                    (bx - 0.85, 0.04, 1.65),
                ]);
                canvas.fill_polygon(&bridge, (88, 94, 102, 255));
                // Bridge guardrails
                for &side in &[-0.85f32, 0.85f32] {
                    if let (Some(a), Some(b)) = (
                        project_world_to_screen(Vec3::new(bx + side, 0.14, -1.65), vp, self.width, self.height),
                        project_world_to_screen(Vec3::new(bx + side, 0.14, 1.65), vp, self.width, self.height),
                    ) {
                        canvas.draw_line(a.0, a.1, b.0, b.1, 3.0, (195, 160, 52, 220));
                    }
                }
            }

            // Central Strategic Relay Ring
            let relay_col: RgbaColor = if sector_control > 12.0 {
                (225, 42, 54, 175)
            } else if sector_control < -12.0 {
                (37, 118, 246, 175)
            } else {
                (242, 186, 36, 150)
            };
            self.draw_world_ring(canvas, vp, 0.0, 0.06, 0.0, 1.55, 3.5, relay_col);
        } else if style == "spinner_clash" {
            // Circular Beystadium Bowl
            self.draw_world_disc(canvas, vp, 0.0, 0.0, 0.0, 6.4, (28, 34, 56, 255));
            self.draw_world_disc(canvas, vp, 0.0, 0.02, 0.0, 5.2, (38, 46, 74, 255));
            self.draw_world_disc(canvas, vp, 0.0, 0.04, 0.0, 2.6, (48, 58, 92, 255));
            // Xtreme Gear Rail
            self.draw_world_ring(canvas, vp, 0.0, 0.08, 0.0, 5.4, 4.5, (14, 212, 255, 220));
            self.draw_world_ring(canvas, vp, 0.0, 0.06, 0.0, 2.2, 2.5, (250, 196, 24, 180));
        } else if style == "king_duel" {
            // Outer siege ring + moat + inner fortress
            self.draw_world_disc(canvas, vp, 0.0, 0.0, 0.0, 6.4, (44, 42, 50, 255));
            self.draw_world_ring(canvas, vp, 0.0, 0.04, 0.0, 3.68, 8.0, (24, 96, 156, 210));
            self.draw_world_disc(canvas, vp, 0.0, 0.06, 0.0, 3.3, (64, 56, 48, 255));
            self.draw_world_ring(canvas, vp, 0.0, 0.10, 0.0, 1.8, 3.0, (250, 204, 21, 190));
        } else {
            // Arena Royale Colosseum + shrinking storm ring
            self.draw_world_disc(canvas, vp, 0.0, 0.0, 0.0, 6.6, (48, 46, 44, 255));
            self.draw_world_ring(canvas, vp, 0.0, 0.08, 0.0, storm_radius.clamp(1.6, 6.6), 4.5, (249, 115, 22, 220));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_world_disc(
        &self,
        canvas: &mut Canvas,
        vp: &Mat4,
        cx: f32,
        cy: f32,
        cz: f32,
        radius: f32,
        color: RgbaColor,
    ) {
        let segs = 28;
        let mut pts = Vec::with_capacity(segs);
        for i in 0..segs {
            let a = (i as f32 / segs as f32) * 2.0 * PI;
            let p = Vec3::new(cx + a.cos() * radius, cy, cz + a.sin() * radius);
            if let Some((sx, sy, _, _)) = project_world_to_screen(p, vp, self.width, self.height) {
                pts.push((sx, sy));
            }
        }
        canvas.fill_polygon(&pts, color);
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_world_ring(
        &self,
        canvas: &mut Canvas,
        vp: &Mat4,
        cx: f32,
        cy: f32,
        cz: f32,
        radius: f32,
        width: f32,
        color: RgbaColor,
    ) {
        let segs = 28;
        let mut prev: Option<(f32, f32)> = None;
        let mut first: Option<(f32, f32)> = None;
        for i in 0..segs {
            let a = (i as f32 / segs as f32) * 2.0 * PI;
            let p = Vec3::new(cx + a.cos() * radius, cy, cz + a.sin() * radius);
            if let Some((sx, sy, _, _)) = project_world_to_screen(p, vp, self.width, self.height) {
                if first.is_none() {
                    first = Some((sx, sy));
                }
                if let Some((px, py)) = prev {
                    canvas.draw_line(px, py, sx, sy, width, color);
                }
                prev = Some((sx, sy));
            }
        }
        if let (Some((px, py)), Some((fx, fy))) = (prev, first) {
            canvas.draw_line(px, py, fx, fy, width, color);
        }
    }

    fn draw_instance(
        &self,
        canvas: &mut Canvas,
        sx: f32,
        sy: f32,
        px_scale: f32,
        inst: &DrawInstance,
        t: f32,
    ) {
        let s = (px_scale * 0.42 * inst.scale).clamp(4.0, 140.0);
        let col = if inst.hit_flash {
            (255, 255, 255, 255)
        } else {
            (inst.color.0, inst.color.1, inst.color.2, 255)
        };
        let acc = (inst.accent.0, inst.accent.1, inst.accent.2, 255);

        match inst.kind {
            InstanceKind::Crater => {
                canvas.fill_ellipse(sx, sy, s * 1.1, s * 0.65, (20, 18, 18, 175));
                canvas.stroke_ellipse(sx, sy, s * 1.1, s * 0.65, 2.0, (70, 58, 48, 160));
            }
            InstanceKind::SupplyCrate => {
                canvas.fill_rounded_rect(sx - s * 0.6, sy - s * 0.6, s * 1.2, s * 1.2, 4.0, (190, 148, 52, 255));
                canvas.stroke_rounded_rect(sx - s * 0.6, sy - s * 0.6, s * 1.2, s * 1.2, 4.0, 2.0, (255, 232, 120, 255));
            }
            InstanceKind::Trooper => {
                canvas.fill_ellipse(sx, sy + s * 0.25, s * 0.65, s * 0.35, (0, 0, 0, 110));
                canvas.fill_circle(sx - s * 0.28, sy, s * 0.30, col);
                canvas.fill_circle(sx + s * 0.28, sy, s * 0.30, col);
                canvas.fill_circle(sx, sy - s * 0.25, s * 0.34, acc);
            }
            InstanceKind::Tank => {
                canvas.fill_ellipse(sx, sy + s * 0.3, s * 1.05, s * 0.62, (0, 0, 0, 130));
                canvas.fill_rounded_rect(sx - s * 0.85, sy - s * 0.55, s * 1.7, s * 1.1, 6.0, col);
                canvas.stroke_rounded_rect(sx - s * 0.85, sy - s * 0.55, s * 1.7, s * 1.1, 6.0, 2.0, (20, 24, 30, 220));
                // Rotating turret + cannon barrel
                canvas.fill_circle(sx, sy - s * 0.1, s * 0.45, acc);
                let bx = sx + inst.turret_yaw.sin() * s * 1.15;
                let by = sy - s * 0.1 - inst.turret_yaw.cos() * s * 0.72;
                canvas.draw_line(sx, sy - s * 0.1, bx, by, (s * 0.18).max(2.5), (220, 226, 234, 255));
            }
            InstanceKind::Heli => {
                canvas.fill_ellipse(sx, sy + s * 1.35, s * 0.9, s * 0.45, (0, 0, 0, 80));
                canvas.fill_ellipse(sx, sy, s * 0.85, s * 0.46, col);
                canvas.fill_ellipse(sx, sy - s * 0.1, s * 0.42, s * 0.24, (160, 220, 255, 220));
                // Spinning rotor blades
                let ang = t * 24.0;
                let r = s * 1.35;
                canvas.draw_line(
                    sx - ang.cos() * r,
                    sy - ang.sin() * r * 0.5,
                    sx + ang.cos() * r,
                    sy + ang.sin() * r * 0.5,
                    2.5,
                    (230, 238, 248, 210),
                );
                let ang2 = ang + PI * 0.5;
                canvas.draw_line(
                    sx - ang2.cos() * r,
                    sy - ang2.sin() * r * 0.5,
                    sx + ang2.cos() * r,
                    sy + ang2.sin() * r * 0.5,
                    2.5,
                    (230, 238, 248, 210),
                );
            }
            InstanceKind::Artillery => {
                canvas.fill_rounded_rect(sx - s * 0.82, sy - s * 0.52, s * 1.64, s * 1.04, 5.0, col);
                canvas.fill_rounded_rect(sx - s * 0.48, sy - s * 0.85, s * 0.96, s * 0.55, 3.0, acc);
            }
            InstanceKind::Titan => {
                // Commander Aura ring
                canvas.stroke_ellipse(sx, sy + s * 0.35, s * 1.55, s * 0.85, 3.0, (250, 204, 21, 165));
                canvas.fill_rounded_rect(sx - s * 0.95, sy - s * 1.15, s * 1.9, s * 1.65, 10.0, col);
                canvas.stroke_rounded_rect(sx - s * 0.95, sy - s * 1.15, s * 1.9, s * 1.65, 10.0, 2.5, (250, 204, 21, 235));
                canvas.fill_circle(sx, sy - s * 0.65, s * 0.42, acc);
            }
            InstanceKind::FighterJet => {
                canvas.fill_polygon(
                    &[
                        (sx, sy - s * 1.2),
                        (sx + s * 1.35, sy + s * 0.55),
                        (sx, sy + s * 0.2),
                        (sx - s * 1.35, sy + s * 0.55),
                    ],
                    (210, 220, 234, 245),
                );
                canvas.fill_circle(sx, sy + s * 0.45, s * 0.25, (255, 140, 24, 230));
            }
            InstanceKind::Outpost => {
                canvas.fill_rounded_rect(sx - s * 1.0, sy - s * 0.72, s * 2.0, s * 1.44, 8.0, (66, 72, 82, 255));
                canvas.stroke_rounded_rect(sx - s * 1.0, sy - s * 0.72, s * 2.0, s * 1.44, 8.0, 3.0, col);
                canvas.fill_circle(sx, sy - s * 0.1, s * 0.46, col);
            }
            InstanceKind::OutpostRuins => {
                canvas.fill_ellipse(sx, sy, s * 0.95, s * 0.55, (32, 30, 34, 200));
            }
            InstanceKind::BaseCitadel => {
                canvas.fill_rounded_rect(sx - s * 1.6, sy - s * 1.15, s * 3.2, s * 2.1, 12.0, (44, 50, 62, 255));
                canvas.stroke_rounded_rect(sx - s * 1.6, sy - s * 1.15, s * 3.2, s * 2.1, 12.0, 4.0, col);
                canvas.fill_circle(sx, sy - s * 0.2, s * 0.78, col);
                canvas.fill_circle(sx, sy - s * 0.2, s * 0.38, acc);
            }
            InstanceKind::Beyblade => {
                let spin = t * 18.0 + inst.yaw;
                canvas.fill_ellipse(sx, sy + s * 0.25, s * 1.1, s * 0.62, (0, 0, 0, 120));
                canvas.fill_circle(sx, sy, s * 0.95, col);
                canvas.stroke_circle(sx, sy, s * 0.95, 3.5, acc);
                for k in 0..3 {
                    let a = spin + (k as f32) * (2.0 * PI / 3.0);
                    canvas.draw_line(sx, sy, sx + a.cos() * s * 0.85, sy + a.sin() * s * 0.85, 3.5, (255, 255, 255, 215));
                }
                canvas.fill_circle(sx, sy, s * 0.32, (245, 248, 255, 245));
            }
            InstanceKind::ProjectileShell => {
                canvas.fill_circle(sx, sy, (s * 0.35).max(3.0), (255, 232, 120, 255));
            }
            InstanceKind::ProjectileMissile => {
                canvas.fill_circle(sx, sy, (s * 0.52).max(4.5), (255, 130, 34, 245));
                canvas.fill_circle(sx, sy, (s * 0.28).max(2.5), (255, 248, 210, 255));
            }
            InstanceKind::ProjectileNuke => {
                canvas.fill_circle(sx, sy, (s * 0.95).max(8.0), (255, 82, 24, 240));
                canvas.fill_circle(sx, sy, (s * 0.52).max(4.5), (255, 244, 180, 255));
            }
            InstanceKind::VfxExplosion => {
                canvas.fill_circle(sx, sy, s * 1.15, (255, 118, 22, 165));
                canvas.fill_circle(sx, sy, s * 0.65, (255, 238, 150, 215));
            }
            InstanceKind::VfxMushroom => {
                canvas.fill_ellipse(sx, sy - s * 0.6, s * 1.45, s * 0.9, (255, 108, 22, 195));
                canvas.fill_circle(sx, sy - s * 0.5, s * 0.85, (255, 226, 130, 215));
            }
            InstanceKind::VfxRing => {
                canvas.stroke_ellipse(sx, sy, s * 1.3, s * 0.72, 3.5, (inst.color.0, inst.color.1, inst.color.2, 210));
            }
            InstanceKind::VfxSmoke => {
                canvas.fill_circle(sx, sy, s * 0.85, (42, 46, 54, 125));
            }
            InstanceKind::VfxBeam => {
                canvas.fill_rect(sx - 6.0, 0.0, 12.0, sy, (255, 62, 42, 190));
            }
        }

        // Shield bubble if active
        if inst.shield {
            canvas.stroke_circle(sx, sy, s * 1.22, 2.5, (56, 189, 248, 210));
        }

        // Mini HP bar above units/structures
        if let Some(hp_ratio) = inst.hp_ratio {
            let bw = (s * 1.8).clamp(24.0, 88.0);
            let bh = 5.0;
            let bx = sx - bw * 0.5;
            let by = sy - s * 1.25 - 8.0;
            canvas.fill_rect(bx, by, bw, bh, (14, 18, 26, 200));
            let fill_c = if hp_ratio > 0.5 {
                (34, 197, 94, 245)
            } else if hp_ratio > 0.25 {
                (250, 204, 21, 245)
            } else {
                (239, 68, 68, 245)
            };
            canvas.fill_rect(bx, by, bw * hp_ratio.clamp(0.0, 1.0), bh, fill_c);
        }
    }
}
