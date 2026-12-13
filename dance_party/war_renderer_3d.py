#!/usr/bin/env python3
"""
war_renderer_3d.py — v3 Tactical Realism GPU 3D Renderer (OpenGL 4.6 / ModernGL + EGL)
for Projecto 9x Interactive Live War Games on Intel UHD Graphics 620.

Replaces blocky toy primitives with:
  - Sculpted 3D canyon/valley terrain heightmaps with procedural PBR concrete, asphalt,
    rock strata, weathered grime, and animated GLSL river water with specular ripples.
  - Multi-part sloped-armor military 3D models: 3-soldier AT fireteams, sloped MBT tanks
    with roadwheels/ERA/bore-evacuator cannons, tandem-cockpit Apache gunships, elevated
    HIMARS/MLRS launchers, heavy dark-titanium Siege Coloso walkers, supersonic strike jets,
    destructible forward outpost bunkers, and reinforced military command headquarters.
  - Volumetric multi-puff smoke/explosion/shrapnel VFX, 1024x1024 rotated PCF shadows,
    atmospheric twilight lighting, and frontline-tracking tactical camera.
"""
import math
import numpy as np

try:
    import moderngl
except Exception:
    moderngl = None


# ---------------------------------------------------------------------------
# Fast 4x4 Matrix Math
# ---------------------------------------------------------------------------

def mat4_perspective(fov_y_deg, aspect, near, far):
    f = 1.0 / math.tan(math.radians(fov_y_deg) * 0.5)
    nf = 1.0 / (near - far)
    m = np.zeros((4, 4), dtype=np.float32)
    m[0, 0] = f / aspect
    m[1, 1] = f
    m[2, 2] = (far + near) * nf
    m[2, 3] = (2.0 * far * near) * nf
    m[3, 2] = -1.0
    return m


def mat4_ortho(left, right, bottom, top, near, far):
    m = np.eye(4, dtype=np.float32)
    m[0, 0] = 2.0 / (right - left)
    m[1, 1] = 2.0 / (top - bottom)
    m[2, 2] = -2.0 / (far - near)
    m[0, 3] = -(right + left) / (right - left)
    m[1, 3] = -(top + bottom) / (top - bottom)
    m[2, 3] = -(far + near) / (far - near)
    return m


def mat4_look_at(eye, target, up=(0.0, 1.0, 0.0)):
    eye = np.asarray(eye, dtype=np.float32)
    target = np.asarray(target, dtype=np.float32)
    up = np.asarray(up, dtype=np.float32)
    f = target - eye
    f = f / max(1e-6, float(np.linalg.norm(f)))
    s = np.cross(f, up)
    s = s / max(1e-6, float(np.linalg.norm(s)))
    u = np.cross(s, f)
    m = np.eye(4, dtype=np.float32)
    m[0, :3] = s
    m[1, :3] = u
    m[2, :3] = -f
    m[0, 3] = -float(np.dot(s, eye))
    m[1, 3] = -float(np.dot(u, eye))
    m[2, 3] = float(np.dot(f, eye))
    return m


def make_instance_row(x, y, z, yaw=0.0, pitch=0.0, roll=0.0, sx=1.0, sy=1.0, sz=1.0, team_rgb=(0.82, 0.14, 0.18), flash=0.0):
    """Builds a 20-float column-major instance row: [m0(4), m1(4), m2(4), m3(4), rgb(3), flash(1)]."""
    cy, sy_a = math.cos(yaw), math.sin(yaw)
    cp, sp = math.cos(pitch), math.sin(pitch)
    cr, sr = math.cos(roll), math.sin(roll)

    r00 = cy * cr + sy_a * sp * sr
    r01 = -cy * sr + sy_a * sp * cr
    r02 = sy_a * cp

    r10 = cp * sr
    r11 = cp * cr
    r12 = -sp

    r20 = -sy_a * cr + cy * sp * sr
    r21 = sy_a * sr + cy * sp * cr
    r22 = cy * cp

    return (
        r00 * sx, r10 * sx, r20 * sx, 0.0,
        r01 * sy, r11 * sy, r21 * sy, 0.0,
        r02 * sz, r12 * sz, r22 * sz, 0.0,
        x,        y,        z,        1.0,
        team_rgb[0], team_rgb[1], team_rgb[2], float(flash),
    )


def project_world_to_screen(vp_mat, x, y, z, width=720, height=1280):
    """Projects a 3D world coordinate to top-left 2D screen pixel coordinates."""
    v = np.array([x, y, z, 1.0], dtype=np.float32)
    clip = vp_mat @ v
    w = float(clip[3])
    if w <= 1e-4:
        return None
    ndc_x = float(clip[0]) / w
    ndc_y = float(clip[1]) / w
    sx = (ndc_x * 0.5 + 0.5) * width
    sy = (1.0 - (ndc_y * 0.5 + 0.5)) * height
    return sx, sy, w


# ---------------------------------------------------------------------------
# Procedural Military 3D Mesh Builder
# Vertex layout: [px, py, pz, nx, ny, nz, r, g, b, team_mix, mat_emissive] (11f)
# Special negative mat_emissive flags decoded by MAIN_FRAG:
#   -1.0 : Weathered military concrete / asphalt tactical deck
#   -2.0 : Animated dark river water with flowing ripples & specular sheen
#   -3.0 : Sculpted rocky earth / canyon cliff strata
#   >= 0 : Standard metallic/composite armor with emissive intensity = mat_emissive
# ---------------------------------------------------------------------------

MAT_CONCRETE = -1.0
MAT_WATER = -2.0
MAT_TERRAIN = -3.0


class MeshBuilder:
    def __init__(self):
        self.verts = []

    def add_tri(self, p0, p1, p2, col=(0.5, 0.5, 0.5), team_mix=0.0, emissive=0.0, normal=None):
        p0 = np.asarray(p0, dtype=np.float32)
        p1 = np.asarray(p1, dtype=np.float32)
        p2 = np.asarray(p2, dtype=np.float32)
        if normal is None:
            n = np.cross(p1 - p0, p2 - p0)
            ln = float(np.linalg.norm(n))
            n = (n / ln) if ln > 1e-6 else np.array([0.0, 1.0, 0.0], dtype=np.float32)
        else:
            n = np.asarray(normal, dtype=np.float32)
            ln = float(np.linalg.norm(n))
            if ln > 1e-6:
                n = n / ln
        r, g, b = float(col[0]), float(col[1]), float(col[2])
        tm, em = float(team_mix), float(emissive)
        for p in (p0, p1, p2):
            self.verts.append((float(p[0]), float(p[1]), float(p[2]), float(n[0]), float(n[1]), float(n[2]), r, g, b, tm, em))

    def add_quad(self, p0, p1, p2, p3, col=(0.5, 0.5, 0.5), team_mix=0.0, emissive=0.0):
        self.add_tri(p0, p1, p2, col, team_mix, emissive)
        self.add_tri(p0, p2, p3, col, team_mix, emissive)

    def add_sloped_box(
        self, cx, cy, cz, sx_b, sy, sz_b,
        sx_t=None, sz_t=None, x_shift_t=0.0, z_shift_t=0.0,
        col=(0.24, 0.27, 0.30), team_mix=0.0, emissive=0.0,
        top_col=None, top_emissive=None, front_col=None,
    ):
        """Asymmetric frustum/sloped armor block for realistic military hulls, turrets & cabins."""
        if sx_t is None:
            sx_t = sx_b
        if sz_t is None:
            sz_t = sz_b
        hxb, hy, hzb = sx_b * 0.5, sy * 0.5, sz_b * 0.5
        hxt, hzt = sx_t * 0.5, sz_t * 0.5
        y0, y1 = cy - hy, cy + hy
        tx_c, tz_c = cx + x_shift_t, cz + z_shift_t

        b0 = (cx - hxb, y0, cz + hzb)
        b1 = (cx + hxb, y0, cz + hzb)
        b2 = (cx + hxb, y0, cz - hzb)
        b3 = (cx - hxb, y0, cz - hzb)

        t0 = (tx_c - hxt, y1, tz_c + hzt)
        t1 = (tx_c + hxt, y1, tz_c + hzt)
        t2 = (tx_c + hxt, y1, tz_c - hzt)
        t3 = (tx_c - hxt, y1, tz_c - hzt)

        tc = top_col if top_col is not None else col
        te = emissive if top_emissive is None else top_emissive
        fc = front_col if front_col is not None else col
        self.add_quad(t0, t1, t2, t3, tc, team_mix, te)            # Top (+Y)
        self.add_quad(b3, b2, b1, b0, col, team_mix, emissive)     # Bottom (-Y)
        self.add_quad(b0, b1, t1, t0, fc, team_mix, emissive)      # Front (+Z)
        self.add_quad(b2, b3, t3, t2, col, team_mix, emissive)     # Back (-Z)
        self.add_quad(b1, b2, t2, t1, col, team_mix, emissive)     # Right (+X)
        self.add_quad(b3, b0, t0, t3, col, team_mix, emissive)     # Left (-X)

    def add_box(self, cx, cy, cz, sx, sy, sz, col=(0.30, 0.33, 0.36), team_mix=0.0, emissive=0.0, top_col=None, taper_top=1.0, top_emissive=None):
        self.add_sloped_box(
            cx, cy, cz, sx, sy, sz,
            sx_t=sx * taper_top, sz_t=sz * taper_top,
            col=col, team_mix=team_mix, emissive=emissive,
            top_col=top_col, top_emissive=top_emissive,
        )

    def add_angled_prism(self, cx, cy, cz, sx, sy, sz, pitch=0.0, col=(0.24, 0.27, 0.30), team_mix=0.0, emissive=0.0):
        """Box tilted around local X axis (ideal for elevated MLRS rocket pods & angled armor)."""
        hx, hy, hz = sx * 0.5, sy * 0.5, sz * 0.5
        cp, sp = math.cos(pitch), math.sin(pitch)

        def _rot(lx, ly, lz):
            ry = ly * cp - lz * sp
            rz = ly * sp + lz * cp
            return (cx + lx, cy + ry, cz + rz)

        b0 = _rot(-hx, -hy, +hz)
        b1 = _rot(+hx, -hy, +hz)
        b2 = _rot(+hx, -hy, -hz)
        b3 = _rot(-hx, -hy, -hz)
        t0 = _rot(-hx, +hy, +hz)
        t1 = _rot(+hx, +hy, +hz)
        t2 = _rot(+hx, +hy, -hz)
        t3 = _rot(-hx, +hy, -hz)

        self.add_quad(t0, t1, t2, t3, col, team_mix, emissive)
        self.add_quad(b3, b2, b1, b0, col, team_mix, emissive)
        self.add_quad(b0, b1, t1, t0, col, team_mix, emissive)
        self.add_quad(b2, b3, t3, t2, col, team_mix, emissive)
        self.add_quad(b1, b2, t2, t1, col, team_mix, emissive)
        self.add_quad(b3, b0, t0, t3, col, team_mix, emissive)

    def add_cylinder(self, cx, cy, cz, r_bot, r_top, height, segs=12, col=(0.38, 0.42, 0.46), team_mix=0.0, emissive=0.0, axis="y", cap_top=True, cap_bot=True, top_emissive=None, top_col=None):
        h2 = height * 0.5
        ring_b = []
        ring_t = []
        for i in range(segs):
            a = (i / segs) * math.tau
            ca, sa = math.cos(a), math.sin(a)
            if axis == "y":
                ring_b.append((cx + ca * r_bot, cy - h2, cz + sa * r_bot))
                ring_t.append((cx + ca * r_top, cy + h2, cz + sa * r_top))
            elif axis == "z":
                ring_b.append((cx + ca * r_bot, cy + sa * r_bot, cz - h2))
                ring_t.append((cx + ca * r_top, cy + sa * r_top, cz + h2))
            else:
                ring_b.append((cx - h2, cy + ca * r_bot, cz + sa * r_bot))
                ring_t.append((cx + h2, cy + ca * r_top, cz + sa * r_top))

        for i in range(segs):
            j = (i + 1) % segs
            if axis == "y":
                self.add_quad(ring_b[j], ring_b[i], ring_t[i], ring_t[j], col, team_mix, emissive)
            else:
                self.add_quad(ring_b[i], ring_b[j], ring_t[j], ring_t[i], col, team_mix, emissive)

        te = emissive if top_emissive is None else top_emissive
        tc = top_col if top_col is not None else col
        if cap_top and r_top > 1e-4:
            ct = (cx, cy + h2, cz) if axis == "y" else ((cx, cy, cz + h2) if axis == "z" else (cx + h2, cy, cz))
            for i in range(segs):
                j = (i + 1) % segs
                if axis == "y":
                    self.add_tri(ct, ring_t[j], ring_t[i], tc, team_mix, te)
                else:
                    self.add_tri(ct, ring_t[i], ring_t[j], tc, team_mix, te)
        if cap_bot and r_bot > 1e-4:
            cb = (cx, cy - h2, cz) if axis == "y" else ((cx, cy, cz - h2) if axis == "z" else (cx - h2, cy, cz))
            for i in range(segs):
                j = (i + 1) % segs
                if axis == "y":
                    self.add_tri(cb, ring_b[i], ring_b[j], col, team_mix, emissive)
                else:
                    self.add_tri(cb, ring_b[j], ring_b[i], col, team_mix, emissive)

    def add_sphere(self, cx, cy, cz, radius, lat=8, lon=14, col=(1.0, 0.5, 0.1), team_mix=0.0, emissive=0.0, y_scale=1.0, jitter=0.0):
        pts = []
        for i in range(lat + 1):
            phi = math.pi * i / lat
            sp, cp = math.sin(phi), math.cos(phi)
            row = []
            for j in range(lon):
                th = math.tau * j / lon
                # Deterministic organic lumpiness for smoke/rock clusters
                bump = 1.0 + jitter * math.sin(phi * 3.1 + th * 2.0) * math.cos(th * 3.0 - phi * 2.0) if jitter > 0.0 else 1.0
                r_eff = radius * bump
                px = cx + r_eff * sp * math.cos(th)
                py = cy + r_eff * cp * y_scale
                pz = cz + r_eff * sp * math.sin(th)
                row.append((px, py, pz))
            pts.append(row)

        for i in range(lat):
            for j in range(lon):
                jn = (j + 1) % lon
                p00, p01 = pts[i][j], pts[i][jn]
                p10, p11 = pts[i + 1][j], pts[i + 1][jn]
                if i > 0:
                    self.add_tri(p00, p01, p11, col, team_mix, emissive)
                if i < lat - 1:
                    self.add_tri(p00, p11, p10, col, team_mix, emissive)

    def add_ring(self, cx, cy, cz, r_in, r_out, height=0.08, segs=28, col=(0.85, 0.68, 0.22), team_mix=0.0, emissive=0.75):
        """CCW upward-facing ring with beveled outer & inner vertical rims."""
        h2 = height * 0.5
        for i in range(segs):
            a0 = (i / segs) * math.tau
            a1 = ((i + 1) / segs) * math.tau
            c0, s0 = math.cos(a0), math.sin(a0)
            c1, s1 = math.cos(a1), math.sin(a1)
            i0 = (cx + c0 * r_in, cy + h2, cz + s0 * r_in)
            o0 = (cx + c0 * r_out, cy + h2, cz + s0 * r_out)
            o1 = (cx + c1 * r_out, cy + h2, cz + s1 * r_out)
            i1 = (cx + c1 * r_in, cy + h2, cz + s1 * r_in)
            self.add_quad(i0, i1, o1, o0, col, team_mix, emissive)
            if height > 0.01:
                o0b = (o0[0], cy - h2, o0[2])
                o1b = (o1[0], cy - h2, o1[2])
                self.add_quad(o1b, o0b, o0, o1, col, team_mix, emissive)

    def add_swept_wing(self, side, y, z_front, z_back, root_x, tip_x, tip_sweep, thickness=0.06, col=(0.24, 0.27, 0.32), team_mix=0.35, emissive=0.0):
        """3D swept aircraft wing (side=+1 right, -1 left) with proper CCW outward winding."""
        s = 1.0 if side >= 0 else -1.0
        ht = thickness * 0.5
        r_f = (s * root_x, y, z_front)
        r_b = (s * root_x, y, z_back)
        t_f = (s * tip_x, y - 0.03, z_front + tip_sweep)
        t_b = (s * tip_x, y - 0.03, z_back + tip_sweep * 0.45)

        rf_u, rb_u, tf_u, tb_u = (r_f[0], r_f[1] + ht, r_f[2]), (r_b[0], r_b[1] + ht, r_b[2]), (t_f[0], t_f[1] + ht * 0.5, t_f[2]), (t_b[0], t_b[1] + ht * 0.5, t_b[2])
        rf_d, rb_d, tf_d, tb_d = (r_f[0], r_f[1] - ht, r_f[2]), (r_b[0], r_b[1] - ht, r_b[2]), (t_f[0], t_f[1] - ht * 0.5, t_f[2]), (t_b[0], t_b[1] - ht * 0.5, t_b[2])
        if s > 0:
            self.add_quad(rf_u, tf_u, tb_u, rb_u, col, team_mix, emissive)   # Top
            self.add_quad(rb_d, tb_d, tf_d, rf_d, col, team_mix, emissive)   # Bot
            self.add_quad(rf_d, tf_d, tf_u, rf_u, col, team_mix, emissive)   # Leading
            self.add_quad(rb_u, tb_u, tb_d, rb_d, col, team_mix, emissive)   # Trailing
            self.add_quad(tf_d, tb_d, tb_u, tf_u, col, team_mix, emissive)   # Tip
        else:
            self.add_quad(rb_u, tb_u, tf_u, rf_u, col, team_mix, emissive)   # Top
            self.add_quad(rf_d, tf_d, tb_d, rb_d, col, team_mix, emissive)   # Bot
            self.add_quad(tf_d, rf_d, rf_u, tf_u, col, team_mix, emissive)   # Leading
            self.add_quad(tb_u, rb_u, rb_d, tb_d, col, team_mix, emissive)   # Trailing
            self.add_quad(tb_d, tf_d, tf_u, tb_u, col, team_mix, emissive)   # Tip

    def build_array(self):
        if not self.verts:
            return np.zeros((0, 11), dtype=np.float32)
        return np.asarray(self.verts, dtype=np.float32)


# ---------------------------------------------------------------------------
# Realistic Military 3D Mesh Library (Zero Toy Lego Blocks!)
# ---------------------------------------------------------------------------

def _add_single_soldier(mb, ox, oz, has_at_launcher=False):
    """Sculpts one proportional modern tactical operator at local offset (ox, oz)."""
    boot = (0.07, 0.08, 0.09)
    fatigue = (0.12, 0.14, 0.13)
    vest = (0.10, 0.11, 0.14)
    gun = (0.07, 0.08, 0.10)
    mb.add_box(ox - 0.075, 0.15, oz + 0.02, 0.09, 0.30, 0.10, boot)
    mb.add_box(ox + 0.075, 0.15, oz - 0.03, 0.09, 0.30, 0.10, boot)
    mb.add_sloped_box(ox, 0.43, oz, 0.22, 0.28, 0.15, sx_t=0.25, sz_t=0.14, col=vest, team_mix=0.72)
    mb.add_sloped_box(ox, 0.44, oz - 0.10, 0.16, 0.20, 0.08, sx_t=0.14, sz_t=0.06, col=fatigue)
    mb.add_box(ox, 0.48, oz - 0.14, 0.11, 0.05, 0.025, vest, team_mix=0.98, emissive=0.80)
    mb.add_sphere(ox, 0.66, oz + 0.01, 0.105, lat=3, lon=6, col=vest, team_mix=0.78, y_scale=0.92)
    mb.add_box(ox, 0.66, oz + 0.095, 0.12, 0.04, 0.04, (0.95, 0.90, 0.72), team_mix=0.20, emissive=0.75)
    if has_at_launcher:
        mb.add_cylinder(ox + 0.14, 0.56, oz + 0.08, 0.042, 0.042, 0.58, segs=6, col=(0.16, 0.20, 0.16), axis="z")
        mb.add_box(ox + 0.14, 0.56, oz + 0.38, 0.08, 0.08, 0.07, (0.95, 0.54, 0.12), emissive=0.65)
    else:
        mb.add_box(ox + 0.11, 0.44, oz + 0.22, 0.045, 0.05, 0.42, gun)
        mb.add_box(ox + 0.11, 0.44, oz + 0.43, 0.032, 0.032, 0.05, (1.0, 0.80, 0.28), emissive=0.70)


def _mesh_trooper():
    """3-Soldier Anti-Tank Tactical Fireteam Squad in arrowhead combat formation!"""
    mb = MeshBuilder()
    _add_single_soldier(mb, 0.00, +0.20, has_at_launcher=True)
    _add_single_soldier(mb, -0.26, -0.16, has_at_launcher=False)
    _add_single_soldier(mb, +0.26, -0.16, has_at_launcher=False)
    return mb.build_array()


def _mesh_tank_hull():
    """Modern Sloped-Armor Main Battle Tank (dark gunmetal armor + crisp faction stripes + ERA)."""
    mb = MeshBuilder()
    rubber = (0.06, 0.07, 0.08)
    gunmetal = (0.12, 0.14, 0.17)
    steel = (0.16, 0.18, 0.21)
    era = (0.13, 0.15, 0.18)

    for sx in (-0.50, 0.50):
        mb.add_sloped_box(sx, 0.20, 0.0, 0.25, 0.30, 1.56, sx_t=0.25, sz_t=1.34, col=rubber)
        for wz in (-0.52, 0.0, 0.52):
            mb.add_cylinder(sx, 0.14, wz, 0.13, 0.13, 0.27, segs=6, col=(0.12, 0.14, 0.16), axis="x")
        # Reactive armor side skirts with pure faction tactical stripe (zero pastel wash!)
        mb.add_sloped_box(sx + (0.11 if sx > 0 else -0.11), 0.29, 0.0, 0.08, 0.18, 1.44, sx_t=0.05, sz_t=1.32, col=era, team_mix=0.20)
        mb.add_box(sx + (0.14 if sx > 0 else -0.14), 0.32, 0.0, 0.03, 0.065, 1.24, (0.08, 0.08, 0.10), team_mix=0.96, emissive=0.45)

    # Low-slung dark composite main chassis + sloped front glacis
    mb.add_sloped_box(0.0, 0.33, -0.05, 0.84, 0.28, 1.44, sx_t=0.76, sz_t=1.08, z_shift_t=-0.12, col=steel, team_mix=0.18)
    mb.add_sloped_box(0.0, 0.26, 0.68, 0.80, 0.18, 0.34, sx_t=0.72, sz_t=0.14, z_shift_t=-0.10, col=gunmetal, team_mix=0.16)
    mb.add_box(0.0, 0.38, 0.50, 0.62, 0.03, 0.12, (0.08, 0.08, 0.10), team_mix=0.96, emissive=0.35)
    # Warm tactical headlights
    mb.add_box(-0.28, 0.33, 0.72, 0.10, 0.05, 0.04, (1.0, 0.90, 0.64), emissive=0.95)
    mb.add_box(0.28, 0.33, 0.72, 0.10, 0.05, 0.04, (1.0, 0.90, 0.64), emissive=0.95)
    # Rear dark turbine grille + thermal exhaust vents
    mb.add_sloped_box(0.0, 0.42, -0.58, 0.68, 0.14, 0.36, sx_t=0.60, sz_t=0.28, col=(0.08, 0.09, 0.11))
    mb.add_box(-0.20, 0.42, -0.77, 0.16, 0.07, 0.04, (1.0, 0.42, 0.08), emissive=0.95)
    mb.add_box(0.20, 0.42, -0.77, 0.16, 0.07, 0.04, (1.0, 0.42, 0.08), emissive=0.95)
    return mb.build_array()


def _mesh_tank_turret():
    """Chamfered Angular MBT Turret (dark gunmetal steel + crisp faction chevron + 120mm cannon)."""
    mb = MeshBuilder()
    steel = (0.17, 0.19, 0.23)
    dark = (0.10, 0.11, 0.14)
    gun = (0.08, 0.09, 0.11)

    mb.add_sloped_box(0.0, 0.61, -0.06, 0.76, 0.28, 0.84, sx_t=0.58, sz_t=0.66, z_shift_t=-0.06, col=steel, team_mix=0.26)
    mb.add_sloped_box(0.0, 0.60, 0.40, 0.64, 0.22, 0.28, sx_t=0.42, sz_t=0.14, z_shift_t=-0.06, col=steel, team_mix=0.32)
    mb.add_sloped_box(0.0, 0.64, -0.56, 0.60, 0.19, 0.28, sx_t=0.54, sz_t=0.22, col=dark, team_mix=0.18)
    # Bold pure faction identification panel on turret roof & rear bustle (instant readability!)
    mb.add_box(0.0, 0.755, -0.10, 0.46, 0.03, 0.34, (0.06, 0.06, 0.08), team_mix=0.96, emissive=0.30)
    mb.add_cylinder(-0.14, 0.79, -0.10, 0.13, 0.11, 0.08, segs=8, col=dark)
    mb.add_box(0.16, 0.80, 0.04, 0.11, 0.08, 0.11, (0.10, 0.12, 0.14), team_mix=0.95, emissive=0.78)
    mb.add_box(0.0, 0.66, -0.71, 0.42, 0.07, 0.03, (0.08, 0.08, 0.10), team_mix=0.96, emissive=0.55)
    mb.add_cylinder(-0.24, 1.04, -0.44, 0.014, 0.008, 0.56, segs=5, col=dark)

    mb.add_box(0.0, 0.61, 0.54, 0.22, 0.15, 0.14, dark)
    mb.add_cylinder(0.0, 0.61, 0.92, 0.062, 0.052, 0.96, segs=10, col=gun, axis="z")
    mb.add_cylinder(0.0, 0.61, 0.96, 0.088, 0.082, 0.22, segs=10, col=steel, team_mix=0.55, axis="z")
    mb.add_cylinder(0.0, 0.61, 1.42, 0.075, 0.068, 0.14, segs=8, col=dark, axis="z")
    mb.add_cylinder(0.0, 0.61, 1.50, 0.042, 0.042, 0.03, segs=8, col=(1.0, 0.74, 0.22), emissive=0.90, axis="z")
    return mb.build_array()


def _mesh_heli_body():
    """Sleek Dark-Stealth Apache Attack Gunship with tandem glass cockpit, swept stub wings & Hellfire pods."""
    mb = MeshBuilder()
    dark = (0.09, 0.10, 0.13)
    steel = (0.15, 0.18, 0.22)
    canopy = (0.14, 0.36, 0.52)

    mb.add_sloped_box(0.0, 0.02, 0.06, 0.44, 0.36, 1.24, sx_t=0.32, sz_t=1.04, col=steel, team_mix=0.22)
    mb.add_sloped_box(0.0, 0.02, 0.82, 0.34, 0.24, 0.56, sx_t=0.22, sz_t=0.24, z_shift_t=-0.12, col=canopy, emissive=0.50)
    mb.add_sphere(0.0, -0.06, 1.06, 0.11, lat=5, lon=8, col=dark)
    mb.add_cylinder(0.0, -0.20, 0.72, 0.032, 0.024, 0.54, segs=6, col=(0.07, 0.08, 0.10), axis="z")
    for sx in (-0.28, 0.28):
        mb.add_cylinder(sx, 0.10, -0.04, 0.12, 0.11, 0.68, segs=8, col=dark, team_mix=0.18, axis="z")
        mb.add_cylinder(sx, 0.10, -0.40, 0.075, 0.065, 0.06, segs=8, col=(1.0, 0.48, 0.10), emissive=1.05, axis="z")
    mb.add_swept_wing(+1, -0.04, 0.22, -0.14, 0.20, 0.94, -0.18, thickness=0.07, col=steel, team_mix=0.72)
    mb.add_swept_wing(-1, -0.04, 0.22, -0.14, 0.20, 0.94, -0.18, thickness=0.07, col=steel, team_mix=0.72)
    for sx in (-0.64, 0.64):
        mb.add_cylinder(sx, -0.14, 0.08, 0.10, 0.10, 0.50, segs=8, col=dark, axis="z")
        mb.add_cylinder(sx, -0.14, 0.34, 0.075, 0.02, 0.08, segs=6, col=(1.0, 0.55, 0.12), emissive=0.95, axis="z")
    mb.add_sloped_box(0.0, 0.08, -1.02, 0.16, 0.16, 1.18, sx_t=0.09, sz_t=1.10, col=dark, team_mix=0.20)
    mb.add_sloped_box(0.0, 0.30, -1.52, 0.08, 0.44, 0.32, sx_t=0.05, sz_t=0.16, z_shift_t=-0.08, col=dark, team_mix=0.92)
    mb.add_box(0.0, 0.48, -1.56, 0.09, 0.05, 0.14, (0.08, 0.08, 0.10), team_mix=0.96, emissive=0.65)
    mb.add_cylinder(0.09, 0.32, -1.52, 0.22, 0.22, 0.025, segs=10, col=(0.76, 0.82, 0.90), emissive=0.35, axis="x")
    for sx in (-0.30, 0.30):
        mb.add_cylinder(sx, -0.32, 0.08, 0.028, 0.028, 1.05, segs=6, col=dark, axis="z")
    mb.add_cylinder(0.0, 0.28, 0.02, 0.08, 0.07, 0.24, segs=8, col=dark)
    return mb.build_array()


def _mesh_heli_rotor():
    """Slender 4-blade military helicopter main rotor with Longbow radar dome & high-vis tips."""
    mb = MeshBuilder()
    blade = (0.09, 0.10, 0.13)
    tip = (0.95, 0.72, 0.14)
    mb.add_cylinder(0.0, 0.42, 0.02, 0.14, 0.12, 0.08, segs=10, col=(0.16, 0.19, 0.24), team_mix=0.35)
    mb.add_sphere(0.0, 0.50, 0.02, 0.12, lat=4, lon=8, col=(0.12, 0.14, 0.18), y_scale=0.55)
    mb.add_box(0.0, 0.42, 0.02, 2.26, 0.024, 0.11, blade)
    mb.add_box(0.0, 0.42, 0.02, 0.11, 0.024, 2.26, blade)
    mb.add_box(-1.16, 0.42, 0.02, 0.16, 0.026, 0.11, tip, emissive=0.45)
    mb.add_box(+1.16, 0.42, 0.02, 0.16, 0.026, 0.11, tip, emissive=0.45)
    mb.add_box(0.0, 0.42, -1.14, 0.11, 0.026, 0.16, tip, emissive=0.45)
    mb.add_box(0.0, 0.42, +1.18, 0.11, 0.026, 0.16, tip, emissive=0.45)
    return mb.build_array()


def _mesh_artillery():
    """HIMARS / MLRS 6x6 Dark Armored Missile Launcher with elevated hydraulic rocket pod & detailed rear."""
    mb = MeshBuilder()
    rubber = (0.06, 0.07, 0.09)
    steel = (0.16, 0.18, 0.22)
    dark = (0.10, 0.11, 0.14)

    for wz in (-0.54, -0.02, 0.52):
        for sx in (-0.48, 0.48):
            mb.add_cylinder(sx, 0.20, wz, 0.20, 0.20, 0.18, segs=7, col=rubber, axis="x")

    mb.add_sloped_box(0.0, 0.34, 0.0, 0.86, 0.22, 1.56, sx_t=0.82, sz_t=1.50, col=dark, team_mix=0.14)
    mb.add_box(-0.44, 0.35, 0.0, 0.03, 0.065, 1.34, (0.08, 0.08, 0.10), team_mix=0.96, emissive=0.45)
    mb.add_box(0.44, 0.35, 0.0, 0.03, 0.065, 1.34, (0.08, 0.08, 0.10), team_mix=0.96, emissive=0.45)
    mb.add_sloped_box(0.0, 0.58, 0.52, 0.76, 0.34, 0.52, sx_t=0.66, sz_t=0.38, z_shift_t=-0.06, col=steel, team_mix=0.28)
    mb.add_box(0.0, 0.61, 0.74, 0.56, 0.11, 0.04, (0.24, 0.66, 0.86), emissive=0.65)
    # Elevated 6-tube dark steel rocket pod with bold faction side trim & detailed front+rear tube ports!
    mb.add_cylinder(0.0, 0.52, -0.26, 0.28, 0.24, 0.16, segs=6, col=dark)
    mb.add_angled_prism(0.0, 0.88, -0.22, 0.68, 0.42, 0.94, pitch=-0.46, col=steel, team_mix=0.22)
    mb.add_angled_prism(-0.35, 0.88, -0.22, 0.03, 0.14, 0.82, pitch=-0.46, col=dark, team_mix=0.96, emissive=0.40)
    mb.add_angled_prism(+0.35, 0.88, -0.22, 0.03, 0.14, 0.82, pitch=-0.46, col=dark, team_mix=0.96, emissive=0.40)
    cp, sp = math.cos(-0.46), math.sin(-0.46)
    for rx in (-0.20, 0.0, 0.20):
        for ry in (-0.09, 0.09):
            wy = 0.88 + ry * cp - 0.48 * sp
            wz = -0.22 + ry * sp + 0.48 * cp
            mb.add_box(rx, wy, wz, 0.11, 0.10, 0.08, (1.0, 0.52, 0.10), emissive=1.0)
            wy_b = 0.88 + ry * cp - (-0.48) * sp
            wz_b = -0.22 + ry * sp + (-0.48) * cp
            mb.add_box(rx, wy_b, wz_b, 0.10, 0.09, 0.06, (0.07, 0.08, 0.10))
    return mb.build_array()


def _mesh_titan_mech():
    """COLOSO — Heavy Obsidian-Titanium Military Siege Mech with faction armor plates & twin railguns."""
    mb = MeshBuilder()
    dark = (0.08, 0.09, 0.12)
    armor = (0.16, 0.18, 0.22)
    gold = (0.94, 0.72, 0.16)

    for sx in (-0.40, 0.40):
        mb.add_sloped_box(sx, 0.08, 0.06, 0.36, 0.16, 0.56, sx_t=0.28, sz_t=0.40, col=dark)
        mb.add_sloped_box(sx, 0.42, -0.02, 0.26, 0.54, 0.34, sx_t=0.30, sz_t=0.38, col=armor, team_mix=0.14)
        mb.add_sloped_box(sx, 0.48, 0.19, 0.22, 0.24, 0.12, sx_t=0.16, sz_t=0.06, col=dark, team_mix=0.88)
        mb.add_cylinder(sx, 0.74, 0.0, 0.16, 0.18, 0.28, segs=8, col=dark)

    mb.add_cylinder(0.0, 0.90, 0.0, 0.46, 0.52, 0.26, segs=8, col=dark)
    mb.add_sloped_box(0.0, 1.34, 0.04, 0.96, 0.68, 0.72, sx_t=1.18, sz_t=0.58, col=armor, team_mix=0.22)
    mb.add_sloped_box(0.0, 1.36, 0.42, 0.72, 0.44, 0.18, sx_t=0.54, sz_t=0.08, z_shift_t=-0.04, col=dark, team_mix=0.72)
    mb.add_cylinder(0.0, 1.36, 0.48, 0.17, 0.13, 0.08, segs=10, col=(1.0, 0.82, 0.24), emissive=1.25, axis="z")

    # Detailed dark rear reactor pack + faction armored crest + glowing amber vents
    mb.add_sloped_box(0.0, 1.36, -0.44, 0.74, 0.56, 0.32, sx_t=0.62, sz_t=0.22, col=dark)
    mb.add_box(0.0, 1.66, -0.40, 0.64, 0.06, 0.22, dark, team_mix=0.95, emissive=0.45)
    mb.add_box(-0.20, 1.34, -0.60, 0.14, 0.32, 0.05, (1.0, 0.54, 0.12), emissive=1.10)
    mb.add_box(0.20, 1.34, -0.60, 0.14, 0.32, 0.05, (1.0, 0.54, 0.12), emissive=1.10)

    for sx in (-0.82, 0.82):
        mb.add_sloped_box(sx, 1.56, 0.0, 0.42, 0.38, 0.58, sx_t=0.30, sz_t=0.46, col=armor, team_mix=0.78)
        mb.add_angled_prism(sx * 0.92, 1.88, -0.06, 0.30, 0.22, 0.44, pitch=-0.28, col=dark, team_mix=0.20)
        mb.add_box(sx * 0.92, 1.92, 0.15, 0.22, 0.11, 0.04, gold, emissive=0.85)

    mb.add_sloped_box(0.0, 1.80, 0.08, 0.44, 0.26, 0.42, sx_t=0.32, sz_t=0.30, col=dark, team_mix=0.30)
    mb.add_box(0.0, 1.80, 0.29, 0.30, 0.075, 0.04, gold, emissive=1.25)
    mb.add_cylinder(-0.18, 2.08, -0.04, 0.018, 0.01, 0.42, segs=5, col=gold)

    for sx in (-0.84, 0.84):
        mb.add_sloped_box(sx, 1.14, 0.12, 0.30, 0.32, 0.54, sx_t=0.24, sz_t=0.46, col=dark)
        mb.add_cylinder(sx - 0.06, 1.14, 0.72, 0.062, 0.052, 0.92, segs=8, col=(0.12, 0.14, 0.18), axis="z")
        mb.add_cylinder(sx + 0.06, 1.14, 0.72, 0.062, 0.052, 0.92, segs=8, col=(0.12, 0.14, 0.18), axis="z")
        mb.add_box(sx, 1.14, 1.18, 0.18, 0.08, 0.06, gold, emissive=1.15)
    return mb.build_array()


def _mesh_fighter_jet():
    """Matte Stealth Dark-Titanium Strike Fighter (F-22 / F-35) with faction tail/wing chevrons & afterburners."""
    mb = MeshBuilder()
    body = (0.14, 0.16, 0.20)
    dark = (0.08, 0.09, 0.12)
    canopy = (0.94, 0.72, 0.22)

    mb.add_sloped_box(0.0, 0.0, 0.0, 0.54, 0.24, 1.65, sx_t=0.38, sz_t=1.25, col=body, team_mix=0.14)
    mb.add_cylinder(0.0, -0.02, 1.24, 0.22, 0.01, 0.92, segs=8, col=dark, team_mix=0.10, axis="z")
    mb.add_sloped_box(0.0, 0.17, 0.44, 0.26, 0.14, 0.62, sx_t=0.14, sz_t=0.34, col=canopy, emissive=0.55)
    mb.add_swept_wing(+1, -0.02, 0.36, -0.46, 0.22, 1.62, -0.78, thickness=0.06, col=body, team_mix=0.16)
    mb.add_swept_wing(-1, -0.02, 0.36, -0.46, 0.22, 1.62, -0.78, thickness=0.06, col=body, team_mix=0.16)
    # Pure faction wing stripes + vertical stabilizer tips
    mb.add_box(+0.92, 0.01, -0.22, 0.56, 0.03, 0.16, dark, team_mix=0.96, emissive=0.45)
    mb.add_box(-0.92, 0.01, -0.22, 0.56, 0.03, 0.16, dark, team_mix=0.96, emissive=0.45)
    mb.add_swept_wing(+1, -0.01, -0.58, -1.04, 0.18, 0.88, -0.32, thickness=0.045, col=dark, team_mix=0.22)
    mb.add_swept_wing(-1, -0.01, -0.58, -1.04, 0.18, 0.88, -0.32, thickness=0.045, col=dark, team_mix=0.22)
    for sx in (-0.30, 0.30):
        mb.add_sloped_box(sx, 0.24, -0.78, 0.06, 0.42, 0.46, sx_t=0.03, sz_t=0.20, x_shift_t=sx * 0.38, z_shift_t=-0.12, col=dark, team_mix=0.92, emissive=0.25)
    for sx in (-0.14, 0.14):
        mb.add_cylinder(sx, -0.02, -0.96, 0.095, 0.085, 0.22, segs=8, col=dark, axis="z")
        mb.add_cylinder(sx, -0.02, -1.24, 0.085, 0.01, 0.50, segs=8, col=(1.0, 0.58, 0.14), emissive=1.45, axis="z")
    return mb.build_array()


def _mesh_outpost_bunker():
    """Destructible Forward Tactical Outpost Bunker (dark concrete bastion + sandbags + faction ring)."""
    mb = MeshBuilder()
    conc = (0.18, 0.20, 0.23)
    dark = (0.10, 0.12, 0.15)
    sand = (0.26, 0.24, 0.19)
    mb.add_cylinder(0.0, 0.12, 0.0, 1.02, 0.94, 0.24, segs=8, col=dark)
    mb.add_cylinder(0.0, 0.48, 0.0, 0.82, 0.68, 0.52, segs=8, col=conc, team_mix=0.14)
    mb.add_ring(0.0, 0.26, 0.0, 0.78, 0.96, height=0.16, segs=8, col=sand, emissive=0.0)
    mb.add_ring(0.0, 0.75, 0.0, 0.52, 0.68, height=0.07, segs=8, col=dark, team_mix=0.96, emissive=0.68)
    mb.add_cylinder(0.46, 0.95, -0.32, 0.035, 0.02, 0.88, segs=6, col=dark)
    mb.add_sphere(0.46, 1.40, -0.32, 0.06, lat=4, lon=6, col=dark, team_mix=0.96, emissive=1.05)
    return mb.build_array()


def _mesh_outpost_turret():
    """Twin-Barrel Automated CIWS / Anti-Tank & Anti-Air Outpost Turret."""
    mb = MeshBuilder()
    dark = (0.09, 0.11, 0.14)
    steel = (0.18, 0.20, 0.24)
    mb.add_sloped_box(0.0, 0.92, 0.0, 0.54, 0.28, 0.58, sx_t=0.40, sz_t=0.44, col=steel, team_mix=0.35)
    mb.add_cylinder(-0.12, 0.94, 0.44, 0.048, 0.038, 0.62, segs=8, col=dark, axis="z")
    mb.add_cylinder(+0.12, 0.94, 0.44, 0.048, 0.038, 0.62, segs=8, col=dark, axis="z")
    mb.add_box(0.0, 1.09, -0.08, 0.22, 0.08, 0.20, dark, team_mix=0.96, emissive=0.65)
    return mb.build_array()


def _mesh_outpost_ruins():
    """Shattered charred concrete Outpost bunker wreckage with subtle smoldering cracks."""
    mb = MeshBuilder()
    char = (0.07, 0.08, 0.09)
    rubble = (0.15, 0.16, 0.18)
    ember = (0.85, 0.24, 0.04)
    mb.add_cylinder(0.0, 0.09, 0.0, 0.98, 0.88, 0.18, segs=8, col=char)
    mb.add_sloped_box(-0.36, 0.28, -0.22, 0.46, 0.34, 0.40, sx_t=0.18, sz_t=0.16, col=rubble)
    mb.add_sloped_box(0.34, 0.24, 0.24, 0.42, 0.26, 0.36, sx_t=0.16, sz_t=0.14, col=rubble)
    mb.add_sloped_box(0.18, 0.20, -0.34, 0.34, 0.20, 0.28, sx_t=0.14, sz_t=0.12, col=char)
    mb.add_box(-0.08, 0.19, 0.04, 0.34, 0.04, 0.10, ember, emissive=0.55)
    mb.add_box(0.10, 0.19, -0.06, 0.10, 0.04, 0.28, ember, emissive=0.55)
    return mb.build_array()


def _mesh_base_citadel():
    """Reinforced Military Command Headquarters (dark concrete fortress + bold crimson/cobalt stripes)."""
    mb = MeshBuilder()
    conc = (0.16, 0.18, 0.21)
    dark = (0.09, 0.11, 0.14)
    steel = (0.20, 0.22, 0.26)

    mb.add_sloped_box(0.0, 0.26, 0.0, 4.10, 0.52, 2.55, sx_t=3.68, sz_t=2.16, col=dark, team_mix=0.10)
    mb.add_sloped_box(0.0, 0.88, -0.05, 3.05, 0.82, 1.76, sx_t=2.52, sz_t=1.38, col=conc, team_mix=0.22)
    mb.add_sloped_box(0.0, 0.72, 0.84, 1.32, 0.58, 0.26, sx_t=1.10, sz_t=0.14, col=dark)
    # Pure saturated faction identification bands (zero pastel wash!)
    mb.add_box(0.0, 0.88, 0.94, 1.24, 0.12, 0.05, dark, team_mix=0.98, emissive=0.72)
    mb.add_box(0.0, 0.88, -0.92, 1.80, 0.12, 0.05, dark, team_mix=0.98, emissive=0.72)
    mb.add_box(0.0, 1.30, 0.0, 2.54, 0.04, 1.40, dark, team_mix=0.35)
    for tx in (-1.52, 1.52):
        for tz in (-0.78, 0.78):
            mb.add_sloped_box(tx, 0.86, tz, 0.72, 1.32, 0.72, sx_t=0.54, sz_t=0.54, col=steel, team_mix=0.18)
            mb.add_cylinder(tx, 1.56, tz, 0.26, 0.22, 0.12, segs=8, col=dark)
            mb.add_ring(tx, 1.63, tz, 0.14, 0.24, height=0.05, segs=12, col=dark, team_mix=0.98, emissive=0.85)
    mb.add_cylinder(0.0, 1.48, 0.0, 0.88, 0.74, 0.44, segs=12, col=dark, team_mix=0.16)
    mb.add_ring(0.0, 1.72, 0.0, 0.62, 0.78, height=0.07, segs=18, col=dark, team_mix=0.98, emissive=0.76)
    return mb.build_array()


def _mesh_base_turret():
    """Twin-Barrel Heavy Command Fortress Artillery + Dark Armored Radar Dome."""
    mb = MeshBuilder()
    dark = (0.09, 0.10, 0.13)
    steel = (0.18, 0.21, 0.25)
    mb.add_sloped_box(0.0, 1.98, -0.04, 0.94, 0.40, 1.02, sx_t=0.72, sz_t=0.76, col=steel, team_mix=0.32)
    mb.add_cylinder(-0.20, 2.00, 0.76, 0.088, 0.068, 1.02, segs=10, col=dark, axis="z")
    mb.add_cylinder(+0.20, 2.00, 0.76, 0.088, 0.068, 1.02, segs=10, col=dark, axis="z")
    mb.add_cylinder(-0.20, 2.00, 1.28, 0.095, 0.082, 0.10, segs=8, col=(0.95, 0.74, 0.20), emissive=0.75, axis="z")
    mb.add_cylinder(+0.20, 2.00, 1.28, 0.095, 0.082, 0.10, segs=8, col=(0.95, 0.74, 0.20), emissive=0.75, axis="z")
    mb.add_sphere(0.0, 2.30, -0.14, 0.24, lat=5, lon=10, col=(0.38, 0.42, 0.48), team_mix=0.15, y_scale=0.85)
    mb.add_box(0.0, 2.22, 0.36, 0.42, 0.06, 0.05, dark, team_mix=0.98, emissive=0.85)
    return mb.build_array()


def _mesh_base_ruins():
    """Smoking shattered military HQ ruins left when a Command Base hits 0 HP."""
    mb = MeshBuilder()
    char = (0.09, 0.10, 0.12)
    rubble = (0.18, 0.19, 0.22)
    ember = (0.98, 0.34, 0.06)
    mb.add_sloped_box(0.0, 0.18, 0.0, 3.90, 0.36, 2.35, sx_t=3.50, sz_t=2.05, col=char)
    mb.add_sloped_box(-0.98, 0.42, -0.35, 1.08, 0.44, 0.85, sx_t=0.68, sz_t=0.52, col=rubble)
    mb.add_sloped_box(0.95, 0.38, 0.32, 0.96, 0.38, 0.78, sx_t=0.60, sz_t=0.46, col=rubble)
    mb.add_sloped_box(0.10, 0.32, -0.52, 0.84, 0.28, 0.56, sx_t=0.50, sz_t=0.32, col=char)
    for tx, tz, th in ((-1.48, -0.76, 0.65), (1.48, -0.76, 0.48), (-1.48, 0.76, 0.42), (1.48, 0.76, 0.72)):
        mb.add_sloped_box(tx, th * 0.5, tz, 0.62, th, 0.62, sx_t=0.38, sz_t=0.38, col=char)
    mb.add_cylinder(0.0, 0.36, 0.0, 0.74, 0.56, 0.12, segs=10, col=ember, emissive=0.85)
    return mb.build_array()


def _mesh_radar_dish():
    """Rotating Central Sector Command Radar Dish."""
    mb = MeshBuilder()
    steel = (0.30, 0.34, 0.39)
    dark = (0.14, 0.17, 0.21)
    mb.add_cylinder(0.0, 0.24, 0.0, 0.22, 0.16, 0.48, segs=8, col=dark)
    mb.add_angled_prism(0.0, 0.56, 0.06, 0.72, 0.34, 0.08, pitch=-0.42, col=steel, team_mix=0.45)
    mb.add_box(0.0, 0.62, 0.18, 0.08, 0.08, 0.26, (1.0, 1.0, 1.0), team_mix=0.92, emissive=0.95)
    return mb.build_array()


def _add_bey_blades_fan(mb, n_blades, r_in, r_tip, r_trail, sweep_ang, y_bot, y_top, blade_col, edge_col, team_mix=0.78, emissive=0.22):
    """Sculpts swept 3D anime-style Beyblade strike wings around a central chassis."""
    for i in range(n_blades):
        a = (i / float(n_blades)) * math.tau
        a_mid = a + sweep_ang * 0.42
        a2 = a + sweep_ang
        ca, sa = math.cos(a), math.sin(a)
        cb, sb = math.cos(a_mid), math.sin(a_mid)
        cc, sc = math.cos(a2), math.sin(a2)
        p0 = (ca * r_in, y_top, sa * r_in)
        p1 = (cb * r_tip, (y_top + y_bot) * 0.54, sb * r_tip)
        p2 = (cc * r_trail, y_top, sc * r_trail)
        p0b = (p0[0], y_bot, p0[2])
        p1b = (p1[0], y_bot, p1[2])
        p2b = (p2[0], y_bot, p2[2])
        mb.add_tri(p0, p2, p1, col=blade_col, team_mix=team_mix, emissive=emissive)
        mb.add_tri(p0b, p1b, p2b, col=blade_col, team_mix=team_mix * 0.8, emissive=0.05)
        mb.add_quad(p0b, p1b, p1, p0, col=edge_col, team_mix=team_mix * 0.55, emissive=emissive + 0.16)
        mb.add_quad(p1b, p2b, p2, p1, col=blade_col, team_mix=team_mix * 0.70, emissive=0.08)


def _mesh_bey_attack():
    """Attack Beyblade (Dran Sword / Shark 3-Wing): 3 aggressive serrated strike blades + flat rush bit."""
    mb = MeshBuilder()
    # Flat high-grip rush Bit + dark gunmetal Ratchet collar
    mb.add_cylinder(0.0, 0.12, 0.0, 0.14, 0.34, 0.24, segs=12, col=(0.55, 0.60, 0.68), team_mix=0.30, emissive=0.08)
    mb.add_cylinder(0.0, 0.32, 0.0, 0.84, 0.90, 0.20, segs=18, col=(0.10, 0.12, 0.17), team_mix=0.45, emissive=0.05)
    # Deep saturated anodized Energy Layer + 3 contrasting silver-steel & anodized shark attack wings
    mb.add_ring(0.0, 0.46, 0.0, 0.48, 0.94, height=0.10, segs=24, col=(0.14, 0.16, 0.22), team_mix=0.92, emissive=0.34)
    _add_bey_blades_fan(
        mb, n_blades=3, r_in=0.46, r_tip=1.36, r_trail=0.84, sweep_ang=1.18,
        y_bot=0.32, y_top=0.58, blade_col=(0.48, 0.52, 0.60), edge_col=(0.82, 0.86, 0.92),
        team_mix=0.55, emissive=0.14,
    )
    _add_bey_blades_fan(
        mb, n_blades=3, r_in=0.50, r_tip=1.10, r_trail=0.76, sweep_ang=0.62,
        y_bot=0.38, y_top=0.55, blade_col=(0.12, 0.14, 0.18), edge_col=(0.90, 0.78, 0.24),
        team_mix=0.92, emissive=0.32,
    )
    # Contrasting dark gunmetal collar + vivid Bit-Chip Core
    mb.add_ring(0.0, 0.59, 0.0, 0.34, 0.54, height=0.08, segs=16, col=(0.10, 0.12, 0.16), team_mix=0.20, emissive=0.05)
    mb.add_cylinder(0.0, 0.64, 0.0, 0.36, 0.28, 0.16, segs=12, col=(0.20, 0.22, 0.28), team_mix=0.94, emissive=0.52)
    mb.add_cylinder(0.0, 0.75, 0.0, 0.16, 0.12, 0.08, segs=6, col=(0.95, 0.80, 0.22), team_mix=0.20, emissive=0.68)
    return mb.build_array()


def _mesh_bey_stamina():
    """Stamina Beyblade (Wizard / Pegasus 6-Wing Aero): sleek circular aero-ring + 6 turbine blades + needle bit."""
    mb = MeshBuilder()
    mb.add_cylinder(0.0, 0.13, 0.0, 0.03, 0.30, 0.26, segs=12, col=(0.64, 0.70, 0.78))
    mb.add_cylinder(0.0, 0.34, 0.0, 0.90, 0.98, 0.20, segs=24, col=(0.10, 0.13, 0.18), team_mix=0.45)
    # Brushed steel flywheel ring + deep saturated aero track
    mb.add_ring(0.0, 0.45, 0.0, 0.94, 1.22, height=0.14, segs=28, col=(0.52, 0.56, 0.64), team_mix=0.32, emissive=0.10)
    mb.add_ring(0.0, 0.54, 0.0, 0.58, 1.12, height=0.07, segs=28, col=(0.16, 0.18, 0.24), team_mix=0.94, emissive=0.38)
    _add_bey_blades_fan(
        mb, n_blades=6, r_in=0.42, r_tip=1.28, r_trail=0.88, sweep_ang=0.56,
        y_bot=0.36, y_top=0.58, blade_col=(0.20, 0.24, 0.30), edge_col=(0.82, 0.86, 0.92),
        team_mix=0.86, emissive=0.22,
    )
    mb.add_ring(0.0, 0.59, 0.0, 0.32, 0.50, height=0.07, segs=16, col=(0.12, 0.14, 0.18), team_mix=0.15, emissive=0.04)
    mb.add_sphere(0.0, 0.63, 0.0, 0.32, lat=6, lon=12, col=(0.24, 0.26, 0.32), team_mix=0.92, emissive=0.55, y_scale=0.52)
    return mb.build_array()


def _mesh_bey_defense():
    """Defense Beyblade (Knight Shield / Fortress Hex): heavy 8-facet armored wall + shock bumpers + ball bit."""
    mb = MeshBuilder()
    mb.add_sphere(0.0, 0.14, 0.0, 0.22, lat=6, lon=10, col=(0.56, 0.62, 0.70))
    mb.add_cylinder(0.0, 0.34, 0.0, 0.94, 1.12, 0.26, segs=8, col=(0.12, 0.15, 0.20), team_mix=0.45, emissive=0.06)
    mb.add_ring(0.0, 0.48, 0.0, 0.72, 1.24, height=0.18, segs=8, col=(0.38, 0.42, 0.50), team_mix=0.68, emissive=0.16)
    mb.add_ring(0.0, 0.59, 0.0, 0.54, 1.10, height=0.07, segs=16, col=(0.16, 0.18, 0.24), team_mix=0.94, emissive=0.38)
    for i in range(8):
        a = (i / 8.0) * math.tau
        bx, bz = math.cos(a) * 1.15, math.sin(a) * 1.15
        mb.add_box(bx, 0.48, bz, 0.22, 0.20, 0.22, (0.72, 0.76, 0.84), team_mix=0.25, emissive=0.20)
    mb.add_ring(0.0, 0.62, 0.0, 0.34, 0.52, height=0.08, segs=8, col=(0.10, 0.12, 0.16), team_mix=0.15, emissive=0.04)
    mb.add_cylinder(0.0, 0.67, 0.0, 0.36, 0.30, 0.15, segs=8, col=(0.22, 0.24, 0.30), team_mix=0.92, emissive=0.50)
    return mb.build_array()


def _mesh_bey_balance():
    """Balance Beyblade (Scythe / Dranzer Dual-Tier): 4 swept upper/lower scythes + hybrid semi-flat bit."""
    mb = MeshBuilder()
    mb.add_cylinder(0.0, 0.13, 0.0, 0.09, 0.32, 0.26, segs=12, col=(0.60, 0.66, 0.74))
    mb.add_cylinder(0.0, 0.35, 0.0, 0.86, 0.94, 0.22, segs=16, col=(0.11, 0.14, 0.19), team_mix=0.48)
    mb.add_ring(0.0, 0.49, 0.0, 0.56, 1.02, height=0.10, segs=20, col=(0.16, 0.18, 0.24), team_mix=0.94, emissive=0.36)
    _add_bey_blades_fan(
        mb, n_blades=4, r_in=0.44, r_tip=1.32, r_trail=0.82, sweep_ang=0.88,
        y_bot=0.34, y_top=0.60, blade_col=(0.36, 0.40, 0.48), edge_col=(0.92, 0.78, 0.26),
        team_mix=0.82, emissive=0.22,
    )
    mb.add_ring(0.0, 0.60, 0.0, 0.32, 0.50, height=0.08, segs=12, col=(0.10, 0.12, 0.16), team_mix=0.18, emissive=0.05)
    mb.add_cylinder(0.0, 0.66, 0.0, 0.34, 0.26, 0.16, segs=12, col=(0.22, 0.24, 0.30), team_mix=0.94, emissive=0.52)
    mb.add_ring(0.0, 0.74, 0.0, 0.16, 0.32, height=0.06, segs=8, col=(0.96, 0.78, 0.18), team_mix=0.15, emissive=0.62)
    return mb.build_array()


def _mesh_bey_legend():
    """Tier-3 Evolved Legendary Beyblade (Imperial Dragon/Phoenix): 6 golden-trimmed fangs + Bit-Beast crest!"""
    mb = MeshBuilder()
    gold = (0.94, 0.70, 0.12)
    mb.add_cylinder(0.0, 0.13, 0.0, 0.12, 0.38, 0.26, segs=14, col=gold, emissive=0.28)
    mb.add_cylinder(0.0, 0.36, 0.0, 0.94, 1.04, 0.24, segs=20, col=(0.12, 0.11, 0.18), team_mix=0.52, emissive=0.10)
    mb.add_ring(0.0, 0.48, 0.0, 0.66, 1.18, height=0.11, segs=24, col=gold, team_mix=0.18, emissive=0.45)
    mb.add_ring(0.0, 0.58, 0.0, 0.50, 1.04, height=0.08, segs=24, col=(0.16, 0.16, 0.22), team_mix=0.95, emissive=0.46)
    _add_bey_blades_fan(
        mb, n_blades=6, r_in=0.48, r_tip=1.42, r_trail=0.90, sweep_ang=0.68,
        y_bot=0.35, y_top=0.66, blade_col=(0.28, 0.26, 0.32), edge_col=gold,
        team_mix=0.76, emissive=0.28,
    )
    mb.add_ring(0.0, 0.64, 0.0, 0.34, 0.54, height=0.08, segs=12, col=(0.10, 0.10, 0.14), team_mix=0.15, emissive=0.05)
    mb.add_cylinder(0.0, 0.70, 0.0, 0.38, 0.30, 0.18, segs=12, col=(0.22, 0.20, 0.26), team_mix=0.92, emissive=0.56)
    mb.add_ring(0.0, 0.80, 0.0, 0.20, 0.42, height=0.07, segs=6, col=gold, emissive=0.68)
    return mb.build_array()


def _mesh_bey_part_blade():
    """Detached outer Metal/Energy Blade ring thrown during a Beyblade BURST FINISH!"""
    mb = MeshBuilder()
    mb.add_ring(0.0, 0.0, 0.0, 0.50, 1.12, height=0.16, segs=18, col=(0.92, 0.95, 1.0), team_mix=0.88, emissive=0.65)
    _add_bey_blades_fan(
        mb, n_blades=4, r_in=0.50, r_tip=1.32, r_trail=0.84, sweep_ang=0.82,
        y_bot=-0.07, y_top=0.10, blade_col=(0.95, 0.97, 1.0), edge_col=(1.0, 0.86, 0.32),
        team_mix=0.82, emissive=0.55,
    )
    return mb.build_array()


def _mesh_bey_part_ratchet():
    """Detached middle Ratchet locking gear thrown during a BURST FINISH!"""
    mb = MeshBuilder()
    mb.add_ring(0.0, 0.0, 0.0, 0.28, 0.76, height=0.18, segs=12, col=(0.24, 0.28, 0.36), team_mix=0.65, emissive=0.40)
    for i in range(6):
        a = (i / 6.0) * math.tau
        mb.add_box(math.cos(a) * 0.72, 0.0, math.sin(a) * 0.72, 0.20, 0.16, 0.20, (0.96, 0.82, 0.28), emissive=0.72)
    return mb.build_array()


def _mesh_bey_part_bit():
    """Detached bottom Bit performance tip thrown during a BURST FINISH!"""
    mb = MeshBuilder()
    mb.add_cylinder(0.0, -0.10, 0.0, 0.06, 0.30, 0.28, segs=10, col=(0.95, 0.97, 1.0), team_mix=0.85, emissive=0.70)
    mb.add_cylinder(0.0, 0.12, 0.0, 0.22, 0.22, 0.20, segs=10, col=(1.0, 0.88, 0.35), emissive=0.80)
    return mb.build_array()


def _mesh_spinner_body():
    """Default Beyblade body alias (Attack 3-Wing)."""
    return _mesh_bey_attack()


def _mesh_missile():
    """Realistic Cruise Missile / Tactical Ballistic Warhead aligned along +Z."""
    mb = MeshBuilder()
    mb.add_cylinder(0.0, 0.0, 0.0, 0.12, 0.12, 0.88, segs=10, col=(0.76, 0.79, 0.82), axis="z")
    mb.add_cylinder(0.0, 0.0, 0.60, 0.12, 0.01, 0.34, segs=10, col=(0.82, 0.20, 0.16), team_mix=0.65, emissive=0.45, axis="z")
    mb.add_cylinder(0.0, 0.0, -0.56, 0.14, 0.02, 0.42, segs=8, col=(1.0, 0.68, 0.18), emissive=1.35, axis="z")
    mb.add_box(0.0, 0.0, -0.28, 0.48, 0.036, 0.24, (0.20, 0.23, 0.28), team_mix=0.55)
    mb.add_box(0.0, 0.0, -0.28, 0.036, 0.48, 0.24, (0.20, 0.23, 0.28), team_mix=0.55)
    return mb.build_array()


def _mesh_bomb():
    """Precision Guided Air-Dropped Bomb aligned vertically."""
    mb = MeshBuilder()
    mb.add_cylinder(0.0, 0.0, 0.0, 0.08, 0.13, 0.56, segs=8, col=(0.24, 0.27, 0.25))
    mb.add_cylinder(0.0, -0.34, 0.0, 0.01, 0.08, 0.18, segs=8, col=(0.95, 0.72, 0.16), emissive=0.45)
    mb.add_box(0.0, 0.26, 0.0, 0.30, 0.14, 0.03, (0.18, 0.20, 0.23))
    mb.add_box(0.0, 0.26, 0.0, 0.03, 0.14, 0.30, (0.18, 0.20, 0.23))
    return mb.build_array()


def _mesh_unit_box():
    mb = MeshBuilder()
    mb.add_box(0.0, 0.0, 0.0, 1.0, 1.0, 1.0, (1.0, 1.0, 1.0), team_mix=1.0, emissive=0.85)
    return mb.build_array()


def _mesh_unit_sphere():
    mb = MeshBuilder()
    mb.add_sphere(0.0, 0.0, 0.0, 1.0, lat=8, lon=14, col=(1.0, 1.0, 1.0), team_mix=1.0, emissive=0.95)
    return mb.build_array()


def _mesh_smoke_puff():
    """Organic faceted cloud puff for billowing smoke & fireballs (replaces smooth plastic balloons!)."""
    mb = MeshBuilder()
    mb.add_sphere(0.0, 0.0, 0.0, 0.92, lat=6, lon=10, col=(1.0, 1.0, 1.0), team_mix=1.0, emissive=0.65, y_scale=0.86, jitter=0.22)
    return mb.build_array()


def _mesh_spark_shard():
    """Stretched diamond shard for high-velocity shrapnel, sparks & tracer streaks."""
    mb = MeshBuilder()
    mb.add_cylinder(0.0, 0.0, 0.25, 0.16, 0.01, 0.50, segs=5, col=(1.0, 1.0, 1.0), team_mix=1.0, emissive=1.0, axis="z", cap_bot=False)
    mb.add_cylinder(0.0, 0.0, -0.25, 0.01, 0.16, 0.50, segs=5, col=(1.0, 1.0, 1.0), team_mix=1.0, emissive=1.0, axis="z", cap_top=False)
    return mb.build_array()


def _mesh_unit_cylinder():
    mb = MeshBuilder()
    mb.add_cylinder(0.0, 0.5, 0.0, 0.5, 0.5, 1.0, segs=14, col=(1.0, 1.0, 1.0), team_mix=1.0, emissive=0.95, cap_top=False, cap_bot=False)
    return mb.build_array()


def _mesh_crater():
    """Realistic charred artillery blast crater with raised dirt lip & glowing embers."""
    mb = MeshBuilder()
    mb.add_cylinder(0.0, 0.015, 0.0, 0.62, 0.54, 0.03, segs=12, col=(0.06, 0.06, 0.07))
    mb.add_ring(0.0, 0.034, 0.0, 0.40, 0.64, height=0.035, segs=12, col=(0.17, 0.15, 0.13), emissive=0.0)
    mb.add_cylinder(0.0, 0.030, 0.0, 0.15, 0.10, 0.015, segs=8, col=(0.90, 0.34, 0.06), emissive=0.45)
    return mb.build_array()


def _mesh_supply_crate():
    """Military Tactical Airdrop Supply Container with steel frame & amber beacon."""
    mb = MeshBuilder()
    mb.add_sloped_box(0.0, 0.36, 0.0, 0.80, 0.72, 0.80, sx_t=0.74, sz_t=0.74, col=(0.24, 0.28, 0.22))
    mb.add_box(0.0, 0.36, 0.0, 0.84, 0.12, 0.84, (0.94, 0.72, 0.14), emissive=0.65)
    mb.add_box(0.0, 0.36, 0.0, 0.14, 0.76, 0.84, (0.16, 0.18, 0.21))
    mb.add_box(0.0, 0.36, 0.0, 0.84, 0.76, 0.14, (0.16, 0.18, 0.21))
    mb.add_cylinder(0.0, 0.76, 0.0, 0.12, 0.08, 0.10, segs=8, col=(1.0, 0.80, 0.20), emissive=0.95)
    return mb.build_array()


def _mesh_flag():
    """Steel flagpole + tactical faction battle standard."""
    mb = MeshBuilder()
    mb.add_cylinder(0.0, 0.68, 0.0, 0.042, 0.032, 1.36, segs=6, col=(0.66, 0.70, 0.76))
    mb.add_box(0.42, 1.12, 0.0, 0.82, 0.40, 0.05, (0.94, 0.96, 0.98), team_mix=0.92, emissive=0.42)
    return mb.build_array()


def _mesh_unit_ring():
    mb = MeshBuilder()
    mb.add_ring(0.0, 0.0, 0.0, 0.80, 1.0, height=0.10, segs=28, col=(1.0, 1.0, 1.0), team_mix=1.0, emissive=0.95)
    return mb.build_array()


def _mesh_thin_ring():
    """Precision tactical perimeter ring."""
    mb = MeshBuilder()
    mb.add_ring(0.0, 0.0, 0.0, 0.952, 1.0, height=0.14, segs=36, col=(1.0, 1.0, 1.0), team_mix=1.0, emissive=1.05)
    return mb.build_array()


# ---------------------------------------------------------------------------
# Realistic Sculpted 3D Battlefield Environments
# ---------------------------------------------------------------------------

def _add_steel_truss_bridge(mb, lx):
    """Builds a realistic steel-and-concrete tactical bridge across the river canyon at X=lx."""
    asphalt = (0.19, 0.21, 0.24)
    steel = (0.28, 0.31, 0.35)
    conc = (0.30, 0.31, 0.30)
    hazard = (0.86, 0.64, 0.14)

    # Reinforced concrete bridge piers down into the water
    for pz in (-1.05, 1.05):
        mb.add_sloped_box(lx, -0.52, pz, 2.75, 0.95, 0.56, sx_t=2.60, sz_t=0.44, col=conc)

    # Asphalt tactical highway deck across the full valley
    mb.add_box(lx, 0.028, 0.0, 2.52, 0.08, 14.8, asphalt, top_col=(0.20, 0.22, 0.25), top_emissive=MAT_CONCRETE)

    # Dashed center lane road markings (realistic military road, not glowing neon bars!)
    for dz in (-5.8, -4.4, -3.0, -1.6, 0.0, 1.6, 3.0, 4.4, 5.8):
        mb.add_box(lx, 0.072, dz, 0.11, 0.015, 0.68, (0.58, 0.56, 0.48), emissive=0.05)

    # Steel truss side girders & bridge guardrails over the river span (Z=-1.45..+1.45)
    for side in (-1.30, 1.30):
        mb.add_box(lx + side, 0.18, 0.0, 0.16, 0.30, 3.05, steel)
        mb.add_box(lx + side, 0.46, 0.0, 0.11, 0.09, 2.90, steel)
        for pz in (-1.30, -0.45, 0.45, 1.30):
            mb.add_box(lx + side, 0.30, pz, 0.13, 0.40, 0.13, steel)
        # Subtle amber bridge clearance reflectors on posts
        mb.add_box(lx + side, 0.52, -1.30, 0.12, 0.05, 0.12, hazard, emissive=0.55)
        mb.add_box(lx + side, 0.52, +1.30, 0.12, 0.05, 0.12, hazard, emissive=0.55)

    # Concrete roadside jersey barriers flanking North/South road approaches
    for side in (-1.30, 1.30):
        for seg_z in (-5.2, -3.2, 3.2, 5.2):
            mb.add_sloped_box(lx + side, 0.11, seg_z, 0.18, 0.18, 1.35, sx_t=0.08, sz_t=1.28, col=conc)


def _mesh_env_faction_war():
    """
    Sculpted Tactical Valley Battlefield:
      - Natural rocky canyon terrain & stepped cliff ridges flanking both sides
      - Animated dark river flowing through the central ravine (MAT_WATER)
      - Two steel-truss highway bridges + weathered concrete staging zones (MAT_CONCRETE)
      - Central hexagonal Command Sector island & 4 tactical crate/sandbag cover positions
    """
    mb = MeshBuilder()

    # 1. Animated River Water Surface spanning the canyon floor
    mb.add_box(0.0, -0.58, 0.0, 38.0, 0.10, 44.0, (0.05, 0.14, 0.21), top_col=(0.06, 0.17, 0.25), top_emissive=MAT_WATER)

    # 2. North & South Elevated Tactical Military Valley Plateaus (Dark moody earth & concrete!)
    earth_n = (0.12, 0.14, 0.16)
    earth_s = (0.16, 0.14, 0.12)
    cliff = (0.10, 0.11, 0.13)

    mb.add_sloped_box(0.0, -0.28, -5.85, 13.4, 0.64, 9.4, sx_t=12.2, sz_t=8.6, col=cliff, top_col=earth_n, top_emissive=MAT_TERRAIN)
    mb.add_sloped_box(0.0, -0.28, +5.85, 13.4, 0.64, 9.4, sx_t=12.2, sz_t=8.6, col=cliff, top_col=earth_s, top_emissive=MAT_TERRAIN)

    mb.add_box(0.0, 0.015, -7.6, 8.8, 0.06, 4.4, (0.13, 0.15, 0.18), top_col=(0.15, 0.17, 0.20), top_emissive=MAT_CONCRETE)
    mb.add_box(0.0, 0.015, +7.6, 8.8, 0.06, 4.4, (0.16, 0.14, 0.14), top_col=(0.18, 0.16, 0.15), top_emissive=MAT_CONCRETE)

    # 3. Sculpted Rocky Canyon Ridges & Watch Bunkers on Left/Right Valley Flanks (adds real depth!)
    for side in (-1.0, 1.0):
        rx = side * 7.8
        # Continuous jagged ridge hills flanking the battlefield
        for rz, rh, rw, rl in [
            (-8.5, 2.2, 3.8, 4.8),
            (-4.2, 1.65, 3.4, 4.4),
            (0.0, 1.25, 3.0, 3.8),
            (4.2, 1.75, 3.5, 4.4),
            (8.5, 2.35, 3.9, 4.8),
        ]:
            mb.add_sloped_box(rx, rh * 0.42 - 0.55, rz, rw, rh, rl, sx_t=rw * 0.42, sz_t=rl * 0.55, col=(0.17, 0.18, 0.19), top_col=(0.22, 0.23, 0.22), top_emissive=MAT_TERRAIN)
        # Perimeter concrete retaining wall + subdued tactical floodlight towers
        mb.add_sloped_box(side * 5.85, 0.26, -5.6, 0.54, 0.56, 8.4, sx_t=0.32, sz_t=8.2, col=(0.22, 0.24, 0.27))
        mb.add_sloped_box(side * 5.85, 0.26, +5.6, 0.54, 0.56, 8.4, sx_t=0.32, sz_t=8.2, col=(0.24, 0.23, 0.22))
        for lz, lcol in [(-8.6, (0.35, 0.65, 1.0)), (0.0, (0.95, 0.78, 0.35)), (8.6, (0.95, 0.32, 0.28))]:
            px = side * 5.85
            mb.add_sloped_box(px, 0.85, lz, 0.52, 1.65, 0.52, sx_t=0.28, sz_t=0.28, col=(0.19, 0.21, 0.25))
            mb.add_box(px, 1.72, lz, 0.36, 0.14, 0.36, lcol, emissive=0.90)

    # Distant mountain silhouettes behind North HQ for cinematic valley horizon
    for mx, mh, mw in [(-9.5, 4.2, 7.5), (-2.8, 3.4, 6.8), (4.2, 4.6, 7.8), (10.5, 3.8, 6.5)]:
        mb.add_sloped_box(mx, mh * 0.4 - 0.8, -15.5, mw, mh, 5.2, sx_t=mw * 0.22, sz_t=1.6, col=(0.11, 0.14, 0.19), top_emissive=MAT_TERRAIN)

    # 4. Two Steel-Truss Highway Bridges over the River
    _add_steel_truss_bridge(mb, -2.65)
    _add_steel_truss_bridge(mb, +2.65)

    # 5. Central Strategic Relay Island (Capture Point in center of river!)
    mb.add_cylinder(0.0, -0.26, 0.0, 1.68, 1.48, 0.64, segs=8, col=(0.20, 0.22, 0.25))
    mb.add_cylinder(0.0, 0.08, 0.0, 1.38, 1.32, 0.08, segs=8, col=(0.26, 0.28, 0.32), top_emissive=MAT_CONCRETE)
    # Footbridge walkways linking central relay to both bridges visually
    mb.add_box(0.0, -0.02, 0.0, 3.20, 0.08, 0.52, (0.24, 0.26, 0.29))

    # 6. Tactical Sandbag & Ammunition Crate Barricades (exact FACTION_CRATES positions!)
    for cx, cz in [(-4.7, -4.2), (4.7, -4.2), (-4.7, 4.2), (4.7, 4.2), (0.0, -4.0), (0.0, 4.0)]:
        mb.add_sloped_box(cx, 0.22, cz, 0.78, 0.44, 0.78, sx_t=0.66, sz_t=0.66, col=(0.27, 0.26, 0.22))
        mb.add_box(cx, 0.46, cz, 0.52, 0.06, 0.52, (0.34, 0.32, 0.26))
        mb.add_box(cx, 0.26, cz, 0.80, 0.07, 0.14, (0.82, 0.62, 0.18), emissive=0.25)

    return mb.build_array()


def _mesh_env_arena_royale():
    """Tactical Fortified Island Combat Arena (weathered concrete, armored bunkers & dark ocean)."""
    mb = MeshBuilder()
    mb.add_box(0.0, -1.35, 0.0, 44.0, 0.2, 48.0, (0.04, 0.10, 0.16), top_emissive=MAT_WATER)
    mb.add_cylinder(0.0, -0.52, 0.0, 8.4, 7.8, 1.05, segs=8, col=(0.12, 0.14, 0.16), top_emissive=MAT_TERRAIN)
    mb.add_cylinder(0.0, 0.02, 0.0, 7.5, 7.4, 0.09, segs=8, col=(0.15, 0.17, 0.20), top_emissive=MAT_CONCRETE)
    mb.add_ring(0.0, 0.08, 0.0, 6.95, 7.22, height=0.05, segs=8, col=(0.76, 0.16, 0.16), emissive=0.45)
    mb.add_ring(0.0, 0.08, 0.0, 4.10, 4.20, height=0.03, segs=24, col=(0.56, 0.50, 0.34), emissive=0.14)
    mb.add_cylinder(0.0, 0.08, 0.0, 1.60, 1.44, 0.12, segs=8, col=(0.18, 0.20, 0.23))
    mb.add_ring(0.0, 0.15, 0.0, 1.32, 1.44, height=0.04, segs=16, col=(0.82, 0.62, 0.16), emissive=0.38)
    for bx, bz in [(-2.9, -2.9), (2.9, -2.9), (-2.9, 2.9), (2.9, 2.9)]:
        mb.add_sloped_box(bx, 0.34, bz, 1.38, 0.68, 0.94, sx_t=1.08, sz_t=0.68, col=(0.18, 0.20, 0.23))
        mb.add_box(bx, 0.70, bz, 0.76, 0.08, 0.44, (0.24, 0.26, 0.30))
    for i in range(8):
        a = (i / 8.0) * math.tau + math.pi / 8.0
        px, pz = math.cos(a) * 7.55, math.sin(a) * 7.55
        mb.add_sloped_box(px, 0.82, pz, 0.70, 1.64, 0.70, sx_t=0.44, sz_t=0.44, col=(0.14, 0.16, 0.19))
        pcol = (0.90, 0.24, 0.18) if i % 2 == 0 else (0.90, 0.70, 0.22)
        mb.add_box(px, 1.70, pz, 0.38, 0.14, 0.38, pcol, emissive=0.80)
    return mb.build_array()


def _mesh_env_king_duel():
    """Fortified Citadel Siege Platform with concrete bridges and golden armored central dais."""
    mb = MeshBuilder()
    mb.add_box(0.0, -1.35, 0.0, 44.0, 0.2, 48.0, (0.05, 0.11, 0.17), top_emissive=MAT_WATER)
    mb.add_cylinder(0.0, -0.52, 0.0, 8.3, 7.9, 1.05, segs=12, col=(0.17, 0.19, 0.22))
    mb.add_cylinder(0.0, 0.01, 0.0, 7.6, 7.5, 0.07, segs=12, col=(0.22, 0.24, 0.28), top_emissive=MAT_CONCRETE)
    mb.add_ring(0.0, 0.07, 0.0, 7.05, 7.42, height=0.06, segs=24, col=(0.76, 0.58, 0.18), emissive=0.45)
    mb.add_cylinder(0.0, 0.24, 0.0, 2.75, 2.35, 0.48, segs=8, col=(0.26, 0.23, 0.18))
    mb.add_ring(0.0, 0.50, 0.0, 2.02, 2.34, height=0.07, segs=8, col=(0.94, 0.72, 0.16), emissive=0.78)
    mb.add_ring(0.0, 0.08, 0.0, 2.84, 3.10, height=0.05, segs=24, col=(0.86, 0.64, 0.16), emissive=0.45)
    for bx, bz, sx, sz in [
        (0.0, -4.8, 1.9, 4.4), (0.0, +4.8, 1.9, 4.4),
        (-4.8, 0.0, 4.4, 1.9), (+4.8, 0.0, 4.4, 1.9),
    ]:
        mb.add_box(bx, 0.06, bz, sx, 0.08, sz, (0.24, 0.26, 0.30), top_emissive=MAT_CONCRETE)
    for i in range(6):
        a = (i / 6.0) * math.tau
        px, pz = math.cos(a) * 7.55, math.sin(a) * 7.55
        mb.add_sloped_box(px, 1.00, pz, 0.68, 2.00, 0.68, sx_t=0.40, sz_t=0.40, col=(0.20, 0.22, 0.26))
        mb.add_box(px, 2.06, pz, 0.42, 0.18, 0.42, (0.95, 0.74, 0.20), emissive=0.90)
    return mb.build_array()


# 5 Rotating 3D Beyblade Xtreme Battlefields (auto-cycled every round!)
SPINNER_STADIUMS = (
    {
        "idx": 0,
        "mesh": "env_spinner_0",
        "code": "cyber",
        "name_es": "CYBER X-RAIL",
        "name_en": "CYBER X-RAIL",
        "sub_es": "Riel X-Dash Doble Velocidad + Bolsillos Neón!",
        "sub_en": "Double X-Dash Speed Rail + Neon K.O. Pockets!",
        "badge_rgb": (14, 165, 233),
        "rail_gl": (0.12, 0.88, 1.0),
        "sky": ((0.03, 0.07, 0.16), (0.08, 0.16, 0.28), (0.04, 0.08, 0.14)),
    },
    {
        "idx": 1,
        "mesh": "env_spinner_1",
        "code": "magma",
        "name_es": "CRATER MAGMA",
        "name_en": "MAGMA CRATER",
        "sub_es": "Erupciones Volcánicas + Bordes Incandescentes!",
        "sub_en": "Volcanic Eruptions + Molten Rim Knockouts!",
        "badge_rgb": (234, 88, 12),
        "rail_gl": (1.0, 0.42, 0.08),
        "sky": ((0.14, 0.04, 0.04), (0.26, 0.10, 0.06), (0.09, 0.04, 0.04)),
    },
    {
        "idx": 2,
        "mesh": "env_spinner_2",
        "code": "cryo",
        "name_es": "COLISEO GLACIAR",
        "name_en": "CRYO GLACIER",
        "sub_es": "Piso de Hielo Hiper-Veloz + Rebotes Extremos!",
        "sub_en": "Zero-Friction Hyper Ice + Extreme Ricochets!",
        "badge_rgb": (56, 189, 248),
        "rail_gl": (0.48, 0.94, 1.0),
        "sky": ((0.04, 0.11, 0.18), (0.10, 0.22, 0.30), (0.05, 0.11, 0.16)),
    },
    {
        "idx": 3,
        "mesh": "env_spinner_3",
        "code": "storm",
        "name_es": "REACTOR TORMENTA",
        "name_en": "STORM REACTOR",
        "sub_es": "Vórtice Magnético Central + Rayos de Alto Voltaje!",
        "sub_en": "Magnetic Center Vortex + High-Voltage Arcs!",
        "badge_rgb": (147, 51, 234),
        "rail_gl": (0.72, 0.36, 1.0),
        "sky": ((0.08, 0.05, 0.16), (0.16, 0.10, 0.26), (0.06, 0.05, 0.12)),
    },
    {
        "idx": 4,
        "mesh": "env_spinner_4",
        "code": "gold",
        "name_es": "COLISEO CAMPEONES",
        "name_en": "CHAMPION COLISEUM",
        "sub_es": "Arena Imperial 24K + Bono +300 RPM a Todos!",
        "sub_en": "24K Imperial Arena +300 Bonus RPM Overdrive!",
        "badge_rgb": (217, 154, 12),
        "rail_gl": (1.0, 0.80, 0.18),
        "sky": ((0.11, 0.08, 0.05), (0.21, 0.16, 0.09), (0.08, 0.06, 0.05)),
    },
)


def _build_beystadium_base(
    floor_col, bowl_cols, shroud_col, rail_col, ring_mid_col, ring_center_col,
    pocket_col, tower_col, light_col, floor_mat=0.0, bowl_mat=MAT_CONCRETE, variant=0
):
    """Sculpts a rich 3D Beyblade Xtreme Stadium with toothed X-Rail, 4 KO pockets & 4 Ripcord Launch Chutes."""
    mb = MeshBuilder()
    # Surrounding arena floor / liquid moat
    mb.add_box(0.0, -2.0, 0.0, 44.0, 0.2, 48.0, floor_col, top_col=floor_col, top_emissive=floor_mat)

    segs = 36
    radii = [0.0, 1.2, 2.4, 3.8, 5.2, 6.4, 7.1]
    heights = [-0.55, -0.48, -0.32, -0.05, 0.34, 0.82, 1.25]
    for ri in range(len(radii) - 1):
        r0, r1 = radii[ri], radii[ri + 1]
        y0, y1 = heights[ri], heights[ri + 1]
        col = bowl_cols[ri]
        em_val = bowl_mat if bowl_mat < -0.5 else (0.10 if (ri % 2 == 1) else 0.03)
        for i in range(segs):
            a0 = (i / segs) * math.tau
            a1 = ((i + 1) / segs) * math.tau
            c0, s0 = math.cos(a0), math.sin(a0)
            c1, s1 = math.cos(a1), math.sin(a1)
            p00 = (c0 * r0, y0, s0 * r0)
            p01 = (c1 * r0, y0, s1 * r0)
            p10 = (c0 * r1, y1, s0 * r1)
            p11 = (c1 * r1, y1, s1 * r1)
            if r0 < 1e-4:
                mb.add_tri(p00, p11, p10, col, emissive=em_val)
            else:
                mb.add_quad(p00, p01, p11, p10, col, emissive=em_val)

    # Outer Armored Beystadium Shroud + Glowing Trim
    mb.add_cylinder(0.0, 0.20, 0.0, 8.15, 7.55, 2.20, segs=36, col=shroud_col, cap_top=False, cap_bot=False)
    mb.add_ring(0.0, 1.30, 0.0, 6.90, 7.75, height=0.18, segs=36, col=shroud_col, emissive=0.12)
    mb.add_ring(0.0, 1.40, 0.0, 7.05, 7.45, height=0.08, segs=36, col=pocket_col, emissive=0.82)

    # Iconic Toothed Xtreme Gear Rail ("X-Line") along r=5.68..5.95!
    mb.add_ring(0.0, 0.58, 0.0, 5.65, 5.96, height=0.14, segs=36, col=rail_col, emissive=0.88)
    for ti in range(28):
        ta = (ti / 28.0) * math.tau
        # Leave 4 clean gaps at the 4 KO pockets (0, 90, 180, 270 deg)
        if min(abs((ta % (math.pi * 0.5))), abs((math.pi * 0.5) - (ta % (math.pi * 0.5)))) < 0.16:
            continue
        gx, gz = math.cos(ta) * 5.62, math.sin(ta) * 5.62
        mb.add_box(gx, 0.62, gz, 0.16, 0.18, 0.16, rail_col, emissive=0.95)

    # Mid Attack Line & Center Vortex Emblem Ring + Crosshair Lines
    mb.add_ring(0.0, -0.02, 0.0, 3.68, 3.88, height=0.05, segs=36, col=ring_mid_col, emissive=0.72)
    mb.add_ring(0.0, -0.34, 0.0, 2.15, 2.40, height=0.05, segs=28, col=ring_center_col, emissive=0.82)
    mb.add_ring(0.0, -0.52, 0.0, 0.62, 0.88, height=0.05, segs=20, col=rail_col, emissive=0.92)

    # 4 Knockout Pocket Gates at N / S / E / W
    for a in (0.0, math.pi * 0.5, math.pi, math.pi * 1.5):
        kx, kz = math.cos(a) * 6.62, math.sin(a) * 6.62
        is_ns = abs(math.sin(a)) > 0.5
        mb.add_box(kx, 1.18, kz, 1.65 if is_ns else 0.56, 0.34, 0.56 if is_ns else 1.65, pocket_col, emissive=0.86)
        mb.add_box(kx, 1.38, kz, 1.25 if is_ns else 0.34, 0.10, 0.34 if is_ns else 1.25, (1.0, 0.96, 0.88), emissive=0.98)

    # 4 Angled Beyblade Ripcord Launcher Chutes + Broadcast Stadium Floodlight Towers at 45° corners!
    for i in range(4):
        a = (i / 4.0) * math.tau + math.pi / 4.0
        ca, sa = math.cos(a), math.sin(a)
        # Angled Launcher Ramp extending over the stadium rim (visualizes where "LET IT RIP!" drops in!)
        rx, rz = ca * 6.85, sa * 6.85
        mb.add_sloped_box(rx, 1.58, rz, 0.92, 0.28, 0.92, sx_t=0.68, sz_t=0.68, col=tower_col)
        mb.add_box(ca * 6.15, 1.48, sa * 6.15, 0.44, 0.12, 0.44, rail_col, emissive=0.95)
        # Tall Stadium Pylon + Floodlight Bank
        px, pz = ca * 8.05, sa * 8.05
        mb.add_sloped_box(px, 1.70, pz, 0.82, 2.65, 0.82, sx_t=0.46, sz_t=0.46, col=tower_col)
        mb.add_box(px, 3.10, pz, 0.92, 0.28, 0.56, light_col, emissive=1.05)

    # Unique architectural landmarks per stadium!
    if variant == 1:
        # Magma Crater: glowing molten lava moat ring + 8 jagged volcanic basalt fangs!
        mb.add_ring(0.0, -1.78, 0.0, 8.2, 13.8, height=0.12, segs=32, col=(0.96, 0.28, 0.05), emissive=0.92)
        for i in range(8):
            a = (i / 8.0) * math.tau + 0.20
            vx, vz = math.cos(a) * 9.4, math.sin(a) * 9.4
            mb.add_sloped_box(vx, 0.55, vz, 1.45, 2.45, 1.45, sx_t=0.25, sz_t=0.25, col=(0.14, 0.09, 0.08))
            mb.add_box(vx, 1.82, vz, 0.30, 0.18, 0.30, (1.0, 0.44, 0.08), emissive=0.98)
    elif variant == 2:
        # Cryo Glacier: shimmering crystal spires around the icy coliseum!
        for i in range(8):
            a = (i / 8.0) * math.tau + 0.18
            ix, iz = math.cos(a) * 8.95, math.sin(a) * 8.95
            mb.add_cylinder(ix, 0.95, iz, 0.62, 0.08, 2.85, segs=6, col=(0.56, 0.88, 1.0), emissive=0.62)
    elif variant == 3:
        # Storm Reactor: 4 high-voltage Tesla coil rings & central plasma core!
        mb.add_cylinder(0.0, -0.53, 0.0, 1.05, 0.95, 0.06, segs=20, col=(0.56, 0.24, 0.98), emissive=0.88)
        for i in range(4):
            a = (i / 4.0) * math.tau + math.pi / 4.0
            tx, tz = math.cos(a) * 8.05, math.sin(a) * 8.05
            for h_ring in (1.4, 2.0, 2.6):
                mb.add_ring(tx, h_ring, tz, 0.44, 0.68, height=0.07, segs=16, col=(0.68, 0.38, 1.0), emissive=0.92)
    elif variant == 4:
        # Champion Coliseum: grand golden triumphal arches & imperial marble columns!
        mb.add_ring(0.0, 1.52, 0.0, 7.42, 7.86, height=0.14, segs=36, col=(0.98, 0.78, 0.18), emissive=0.86)
        for i in range(8):
            a = (i / 8.0) * math.tau
            gx, gz = math.cos(a) * 8.85, math.sin(a) * 8.85
            mb.add_cylinder(gx, 1.15, gz, 0.38, 0.34, 2.60, segs=12, col=(0.86, 0.82, 0.74))
            mb.add_ring(gx, 2.48, gz, 0.22, 0.50, height=0.14, segs=12, col=(1.0, 0.80, 0.20), emissive=0.92)

    return mb.build_array()


def _mesh_env_spinner_0():
    """0: CYBER X-RAIL NEON — Deep Cobalt Metallic Bowl + Electric Cyan X-Rail + Magenta KO Gates."""
    return _build_beystadium_base(
        floor_col=(0.04, 0.09, 0.18),
        bowl_cols=[(0.10, 0.16, 0.28), (0.14, 0.22, 0.36), (0.11, 0.18, 0.30), (0.15, 0.24, 0.38), (0.12, 0.19, 0.32), (0.18, 0.27, 0.42)],
        shroud_col=(0.09, 0.13, 0.22),
        rail_col=(0.08, 0.88, 1.0),
        ring_mid_col=(0.20, 0.68, 1.0),
        ring_center_col=(0.96, 0.24, 0.68),
        pocket_col=(0.96, 0.20, 0.52),
        tower_col=(0.12, 0.17, 0.26),
        light_col=(0.68, 0.94, 1.0),
        floor_mat=MAT_WATER,
        bowl_mat=0.06,
        variant=0,
    )


def _mesh_env_spinner_1():
    """1: CRATER MAGMA — Obsidian Volcanic Crater + Molten Orange-Red Lava Veins."""
    return _build_beystadium_base(
        floor_col=(0.16, 0.05, 0.03),
        bowl_cols=[(0.16, 0.08, 0.07), (0.24, 0.10, 0.07), (0.14, 0.08, 0.08), (0.26, 0.11, 0.07), (0.16, 0.09, 0.08), (0.28, 0.13, 0.08)],
        shroud_col=(0.12, 0.08, 0.08),
        rail_col=(1.0, 0.45, 0.06),
        ring_mid_col=(0.98, 0.28, 0.06),
        ring_center_col=(1.0, 0.72, 0.12),
        pocket_col=(1.0, 0.24, 0.08),
        tower_col=(0.16, 0.10, 0.09),
        light_col=(1.0, 0.68, 0.26),
        floor_mat=MAT_TERRAIN,
        bowl_mat=MAT_CONCRETE,
        variant=1,
    )


def _mesh_env_spinner_2():
    """2: COLISEO GLACIAR — High-Gloss Arctic Crystal Ice Bowl + Aurora Spires."""
    return _build_beystadium_base(
        floor_col=(0.06, 0.16, 0.24),
        bowl_cols=[(0.30, 0.48, 0.64), (0.38, 0.58, 0.76), (0.32, 0.52, 0.68), (0.42, 0.62, 0.80), (0.34, 0.54, 0.72), (0.46, 0.66, 0.84)],
        shroud_col=(0.16, 0.28, 0.40),
        rail_col=(0.45, 0.96, 1.0),
        ring_mid_col=(0.78, 0.96, 1.0),
        ring_center_col=(0.24, 0.82, 1.0),
        pocket_col=(0.18, 0.72, 0.98),
        tower_col=(0.20, 0.34, 0.48),
        light_col=(0.82, 0.98, 1.0),
        floor_mat=MAT_WATER,
        bowl_mat=0.14,
        variant=2,
    )


def _mesh_env_spinner_3():
    """3: REACTOR TORMENTA — Gunmetal & Plasma Violet Electromagnetic Vortex Bowl."""
    return _build_beystadium_base(
        floor_col=(0.07, 0.05, 0.14),
        bowl_cols=[(0.16, 0.12, 0.26), (0.22, 0.16, 0.34), (0.15, 0.13, 0.25), (0.24, 0.17, 0.36), (0.17, 0.14, 0.28), (0.26, 0.20, 0.38)],
        shroud_col=(0.12, 0.10, 0.20),
        rail_col=(0.74, 0.36, 1.0),
        ring_mid_col=(0.98, 0.82, 0.20),
        ring_center_col=(0.62, 0.28, 1.0),
        pocket_col=(0.84, 0.28, 1.0),
        tower_col=(0.16, 0.13, 0.26),
        light_col=(0.88, 0.72, 1.0),
        floor_mat=0.0,
        bowl_mat=0.08,
        variant=3,
    )


def _mesh_env_spinner_4():
    """4: COLISEO CAMPEONES — Royal Obsidian, Ivory & 24K Gold World Championship Arena."""
    return _build_beystadium_base(
        floor_col=(0.08, 0.07, 0.06),
        bowl_cols=[(0.22, 0.20, 0.18), (0.32, 0.29, 0.24), (0.20, 0.19, 0.18), (0.34, 0.30, 0.24), (0.22, 0.20, 0.19), (0.38, 0.33, 0.25)],
        shroud_col=(0.16, 0.14, 0.12),
        rail_col=(1.0, 0.80, 0.18),
        ring_mid_col=(0.92, 0.20, 0.24),
        ring_center_col=(1.0, 0.82, 0.20),
        pocket_col=(0.92, 0.18, 0.22),
        tower_col=(0.24, 0.21, 0.18),
        light_col=(1.0, 0.92, 0.72),
        floor_mat=MAT_CONCRETE,
        bowl_mat=0.08,
        variant=4,
    )


def _mesh_env_spinner_clash():
    """Backwards-compatible alias for Stadium 0."""
    return _mesh_env_spinner_0()


_BOWL_RADII = (0.0, 1.2, 2.4, 3.8, 5.2, 6.4, 7.1)
_BOWL_HEIGHTS = (-0.55, -0.48, -0.32, -0.05, 0.34, 0.82, 1.25)


def spinner_bowl_height(x, z):
    r = math.hypot(x, z)
    if r <= 0.0:
        return _BOWL_HEIGHTS[0]
    for i in range(len(_BOWL_RADII) - 1):
        r0, r1 = _BOWL_RADII[i], _BOWL_RADII[i + 1]
        if r <= r1:
            t = (r - r0) / max(1e-6, r1 - r0)
            return _BOWL_HEIGHTS[i] + (_BOWL_HEIGHTS[i + 1] - _BOWL_HEIGHTS[i]) * t
    return _BOWL_HEIGHTS[-1]


# ---------------------------------------------------------------------------
# GLSL 330 Shaders (PBR Metallic Armor + Procedural Concrete/Terrain + Animated Water + Rotated PCF Shadows)
# ---------------------------------------------------------------------------

SHADOW_VERT = """
#version 330
in vec3 in_pos;
in vec4 in_m0;
in vec4 in_m1;
in vec4 in_m2;
in vec4 in_m3;
uniform mat4 u_light_vp;
void main() {
    mat4 model = mat4(in_m0, in_m1, in_m2, in_m3);
    gl_Position = u_light_vp * model * vec4(in_pos, 1.0);
}
"""

SHADOW_FRAG = """
#version 330
void main() {}
"""

MAIN_VERT = """
#version 330
in vec3 in_pos;
in vec3 in_norm;
in vec3 in_col;
in vec2 in_mat;
in vec4 in_m0;
in vec4 in_m1;
in vec4 in_m2;
in vec4 in_m3;
in vec3 in_team_col;
in float in_flash;

uniform mat4 u_vp;
uniform mat4 u_light_vp;

out vec3 v_world_pos;
out vec3 v_norm;
out vec3 v_base_col;
out float v_mat_flag;
out vec4 v_light_pos;

void main() {
    mat4 model = mat4(in_m0, in_m1, in_m2, in_m3);
    vec4 wp = model * vec4(in_pos, 1.0);
    v_world_pos = wp.xyz;
    mat3 nmat = transpose(inverse(mat3(model)));
    v_norm = normalize(nmat * in_norm);
    vec3 col = mix(in_col, in_team_col, in_mat.x);
    col = mix(col, vec3(1.0, 0.90, 0.72), clamp(in_flash, 0.0, 0.45));
    v_base_col = col;
    v_mat_flag = (in_mat.y < -0.5) ? in_mat.y : (in_mat.y + clamp(in_flash, 0.0, 0.45) * 0.45);
    v_light_pos = u_light_vp * wp;
    gl_Position = u_vp * wp;
}
"""

MAIN_FRAG = """
#version 330
in vec3 v_world_pos;
in vec3 v_norm;
in vec3 v_base_col;
in float v_mat_flag;
in vec4 v_light_pos;

uniform sampler2D u_shadow_map;
uniform vec3 u_cam_pos;
uniform vec3 u_light_dir;
uniform vec3 u_fog_col;
uniform float u_fever_pulse;
uniform float u_time;

out vec4 f_color;

// Ultra-fast analytic multi-frequency surface noise (zero nested loops -> 3x faster on Intel UHD 620!)
float fast_tex(vec2 p) {
    float a = sin(p.x * 1.7 + cos(p.y * 1.9));
    float b = sin(p.y * 3.1 - cos(p.x * 2.7));
    return 0.5 + 0.28 * a + 0.22 * b;
}

float calc_shadow(vec4 lp, vec3 n, vec3 l) {
    vec3 proj = lp.xyz / lp.w * 0.5 + 0.5;
    if (proj.x < 0.0 || proj.x > 1.0 || proj.y < 0.0 || proj.y > 1.0 || proj.z > 1.0) {
        return 0.0;
    }
    float bias = max(0.0024 * (1.0 - dot(n, l)), 0.0009);
    vec2 texel = 1.15 / vec2(textureSize(u_shadow_map, 0));
    float sh = 0.0;
    sh += (proj.z - bias > texture(u_shadow_map, proj.xy + vec2(-0.8, -0.3) * texel).r) ? 1.0 : 0.0;
    sh += (proj.z - bias > texture(u_shadow_map, proj.xy + vec2( 0.8,  0.3) * texel).r) ? 1.0 : 0.0;
    sh += (proj.z - bias > texture(u_shadow_map, proj.xy + vec2(-0.3,  0.8) * texel).r) ? 1.0 : 0.0;
    sh += (proj.z - bias > texture(u_shadow_map, proj.xy + vec2( 0.3, -0.8) * texel).r) ? 1.0 : 0.0;
    return sh * 0.25;
}

void main() {
    vec3 N = normalize(v_norm);
    vec3 L = normalize(u_light_dir);
    vec3 V = normalize(u_cam_pos - v_world_pos);

    vec3 base = v_base_col;
    float em = 0.0;
    float spec_pow = 32.0;
    float spec_str = 0.34;
    float rim_str = 0.18;

    if (v_mat_flag < -2.5) {
        // MAT_TERRAIN: Sculpted earthen valley & rock strata
        float n1 = fast_tex(v_world_pos.xz * 0.72);
        float slope = 1.0 - clamp(N.y, 0.0, 1.0);
        vec3 dirt = base * (0.74 + 0.44 * n1);
        vec3 rock = vec3(0.10, 0.11, 0.13) * (0.78 + 0.36 * n1);
        base = mix(dirt, rock, smoothstep(0.14, 0.50, slope));
        base *= (0.93 + 0.07 * sin(v_world_pos.y * 8.0 + n1 * 2.5));
        spec_pow = 12.0;
        spec_str = 0.06;
        rim_str = 0.05;
    } else if (v_mat_flag < -1.5) {
        // MAT_WATER: Animated dark military river with crisp specular ripples
        float w1 = sin(v_world_pos.x * 1.9 + u_time * 1.4 + sin(v_world_pos.z * 1.5)) * 0.5 + 0.5;
        float w2 = cos(v_world_pos.z * 2.6 - u_time * 1.1 + v_world_pos.x * 0.9) * 0.5 + 0.5;
        N = normalize(vec3((w1 - 0.5) * 0.24, 1.0, (w2 - 0.5) * 0.24));
        float crest = smoothstep(0.60, 0.92, (w1 + w2) * 0.5);
        base = mix(vec3(0.03, 0.09, 0.15), vec3(0.11, 0.24, 0.34), crest * 0.65);
        float bank = smoothstep(0.85, 1.38, abs(v_world_pos.z)) * step(abs(v_world_pos.z), 1.65);
        base = mix(base, vec3(0.32, 0.42, 0.48), bank * 0.30 * w2);
        spec_pow = 64.0;
        spec_str = 0.95;
        rim_str = 0.24;
    } else if (v_mat_flag < -0.5) {
        // MAT_CONCRETE: Weathered dark military asphalt & concrete expansion seams
        float grime = fast_tex(v_world_pos.xz * 1.25);
        base *= (0.80 + 0.32 * grime);
        vec2 seam = abs(fract(v_world_pos.xz * 0.48 - 0.5) - 0.5);
        float joint = 1.0 - smoothstep(0.012, 0.026, min(seam.x, seam.y));
        base *= (1.0 - joint * 0.20);
        spec_pow = 18.0;
        spec_str = 0.12;
        rim_str = 0.06;
    } else {
        // Composite / metallic military armor: deep contrast + machined sheen
        em = v_mat_flag;
        float grain = fast_tex(v_world_pos.xz * 3.8 + vec2(v_world_pos.y * 2.5));
        base *= (0.88 + 0.20 * grain);
        spec_pow = 44.0;
        spec_str = 0.52;
        rim_str = 0.26;
    }

    vec3 H = normalize(L + V);
    float ndotl = max(dot(N, L), 0.0);
    float shadow = calc_shadow(v_light_pos, N, L) * 0.74;

    // High-contrast sRGB broadcast lighting (deep team colors, crisp shadows, vivid Fresnel rim)
    float hemi = N.y * 0.5 + 0.5;
    vec3 ambient = mix(vec3(0.08, 0.10, 0.15), vec3(0.24, 0.29, 0.38), hemi);
    vec3 diffuse = vec3(1.18, 1.08, 0.94) * ndotl * (1.0 - shadow);
    float spec = pow(max(dot(N, H), 0.0), spec_pow) * (spec_str * 1.12) * (1.0 - shadow);
    float rim = pow(1.0 - max(dot(N, V), 0.0), 3.0) * (rim_str * 1.35);
    vec3 rim_col = mix(vec3(0.42, 0.66, 0.96), vec3(1.0, 0.74, 0.24), u_fever_pulse);

    vec3 lit = base * (ambient + diffuse) + vec3(1.06, 0.96, 0.84) * spec + rim_col * rim;
    vec3 color = lit + base * (em * 1.18);

    float dist = length(u_cam_pos - v_world_pos);
    float fog_f = clamp((dist - 27.0) / 36.0, 0.0, 0.46);
    color = mix(color, u_fog_col, fog_f);

    // Gentle vibrancy lift (+12%) in sRGB without washing out saturated reds/blues
    float luma = dot(color, vec3(0.299, 0.587, 0.114));
    color = clamp(mix(vec3(luma), color, 1.12), 0.0, 1.0);

    f_color = vec4(color, 1.0);
}
"""

VFX_VERT = """
#version 330
in vec3 in_pos;
in vec3 in_norm;
in vec4 in_m0;
in vec4 in_m1;
in vec4 in_m2;
in vec4 in_m3;
in vec3 in_team_col;
in float in_flash;

uniform mat4 u_vp;
out vec3 v_col;
out float v_alpha;
out vec3 v_norm;
out vec3 v_world_pos;

void main() {
    mat4 model = mat4(in_m0, in_m1, in_m2, in_m3);
    vec4 wp = model * vec4(in_pos, 1.0);
    v_world_pos = wp.xyz;
    v_norm = normalize(mat3(model) * in_norm);
    v_col = in_team_col;
    v_alpha = clamp(in_flash, 0.0, 1.0);
    gl_Position = u_vp * wp;
}
"""

VFX_FRAG = """
#version 330
in vec3 v_col;
in float v_alpha;
in vec3 v_norm;
in vec3 v_world_pos;
uniform vec3 u_cam_pos;
out vec4 f_color;

void main() {
    vec3 V = normalize(u_cam_pos - v_world_pos);
    float ndv = abs(dot(normalize(v_norm), V));
    // Soft volumetric falloff (dense bright core, feathered edges — zero hard balloon outline!)
    float core = pow(clamp(ndv, 0.0, 1.0), 0.75);
    f_color = vec4(v_col * (1.28 * (0.45 + 0.55 * core)), v_alpha * (0.35 + 0.65 * core));
}
"""

SKY_VERT = """
#version 330
const vec2 POS[4] = vec2[](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0), vec2(1.0, 1.0));
out vec2 v_uv;
void main() {
    vec2 p = POS[gl_VertexID];
    v_uv = p * 0.5 + 0.5;
    gl_Position = vec4(p, 0.9999, 1.0);
}
"""

SKY_FRAG = """
#version 330
in vec2 v_uv;
uniform vec3 u_sky_top;
uniform vec3 u_sky_mid;
uniform vec3 u_sky_bot;
uniform float u_time;
out vec4 f_color;

void main() {
    float y = v_uv.y;
    vec3 c = (y > 0.52)
        ? mix(u_sky_mid, u_sky_top, (y - 0.52) / 0.48)
        : mix(u_sky_bot, u_sky_mid, y / 0.52);
    // Subtle warzone horizon dusk haze
    float haze = exp(-pow((y - 0.62) * 5.2, 2.0)) * 0.09;
    float drift = 0.5 + 0.5 * sin(v_uv.x * 5.0 + u_time * 0.25);
    c += vec3(0.45, 0.28, 0.16) * haze * (0.7 + 0.3 * drift);
    f_color = vec4(c, 1.0);
}
"""

POST_VERT = """
#version 330
const vec2 POS[4] = vec2[](vec2(-1.0, -1.0), vec2(1.0, -1.0), vec2(-1.0, 1.0), vec2(1.0, 1.0));
out vec2 v_uv;
void main() {
    vec2 p = POS[gl_VertexID];
    v_uv = vec2(p.x * 0.5 + 0.5, 1.0 - (p.y * 0.5 + 0.5));
    gl_Position = vec4(p, 0.0, 1.0);
}
"""

POST_FRAG = """
#version 330
in vec2 v_uv;
uniform sampler2D u_scene;
uniform float u_nuke_flash;
uniform float u_aberration;
uniform float u_shockwave;
uniform float u_tension;
uniform float u_time;
out vec4 f_color;

vec3 aces_approx(vec3 x) {
    const float a = 2.51;
    const float b = 0.03;
    const float c = 2.43;
    const float d = 0.59;
    const float e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), 0.0, 1.0);
}

void main() {
    vec2 uv = v_uv;
    vec2 dir = uv - vec2(0.5);
    float dist = length(dir);

    // 1. Radial Shockwave Distortion on nuke / heavy strikes
    float sw = clamp(u_shockwave, 0.0, 1.0);
    float ring_wave = sin(dist * 34.0 - u_time * 18.0) * smoothstep(0.58, 0.04, dist);
    uv += normalize(dir + vec2(1e-5)) * (ring_wave * sw * 0.012);

    // 2. Impact Chromatic Aberration (radial RGB split on explosions / camera shake)
    vec2 ca_off = dir * (clamp(u_aberration, 0.0, 0.025) * (0.35 + dist * 1.65));
    vec3 c;
    c.r = texture(u_scene, clamp(uv + ca_off, 0.001, 0.999)).r;
    c.g = texture(u_scene, clamp(uv, 0.001, 0.999)).g;
    c.b = texture(u_scene, clamp(uv - ca_off, 0.001, 0.999)).b;

    // 3. Lightweight Selective Cross-Bloom (glows explosions, lasers, gold auras on Intel UHD 620)
    vec2 tx = vec2(2.6 / 720.0, 2.6 / 1280.0);
    vec3 s0 = texture(u_scene, clamp(uv + vec2( tx.x, 0.0), 0.001, 0.999)).rgb;
    vec3 s1 = texture(u_scene, clamp(uv + vec2(-tx.x, 0.0), 0.001, 0.999)).rgb;
    vec3 s2 = texture(u_scene, clamp(uv + vec2(0.0,  tx.y), 0.001, 0.999)).rgb;
    vec3 s3 = texture(u_scene, clamp(uv + vec2(0.0, -tx.y), 0.001, 0.999)).rgb;
    vec3 avg_glow = (s0 + s1 + s2 + s3) * 0.25;
    float glow_lum = dot(avg_glow, vec3(0.299, 0.587, 0.114));
    vec3 bloom = avg_glow * smoothstep(0.68, 1.15, glow_lum) * (0.28 + sw * 0.22);
    c += bloom;

    // 4. Filmic ACES highlight roll-off + rich saturation retention
    c = aces_approx(c * 1.24);
    float lum = dot(c, vec3(0.299, 0.587, 0.114));
    c = mix(vec3(lum), c, 1.24);
    c = pow(clamp(c, 0.0, 1.0), vec3(0.98));

    // 5. Base Vignette + Pulsing Crimson Tension Vignette (Open-Loop <=6s / Final Push)
    float vig = 1.0 - dot(dir, dir) * 0.36;
    c *= vig;
    float tension = clamp(u_tension, 0.0, 1.0);
    float pulse = 0.55 + 0.45 * sin(u_time * 9.5);
    float edge_mask = smoothstep(0.32, 0.72, dist) * tension * pulse * 0.42;
    c = mix(c, vec3(0.92, 0.10, 0.14), edge_mask);

    c = mix(c, vec3(1.0, 0.92, 0.72), clamp(u_nuke_flash, 0.0, 0.75));
    f_color = vec4(clamp(c, 0.0, 1.0), 1.0);
}
"""


# ---------------------------------------------------------------------------
# Hardware-Accelerated GPU 3D War Renderer
# ---------------------------------------------------------------------------

class WarRenderer3D:
    MAX_INSTANCES = 768

    def __init__(self, width=720, height=1280, shadow_size=512):
        self.width = int(width)
        self.height = int(height)
        self.shadow_size = int(shadow_size)
        self.ctx = None
        self.available = False
        self.renderer_name = "unavailable"
        self._init_gl()

    def _init_gl(self):
        if moderngl is None:
            return
        try:
            self.ctx = moderngl.create_standalone_context(backend="egl")
        except Exception:
            try:
                self.ctx = moderngl.create_standalone_context()
            except Exception:
                self.ctx = None
                return

        ctx = self.ctx
        self.renderer_name = ctx.info.get("GL_RENDERER", "OpenGL")
        ctx.enable(moderngl.DEPTH_TEST | moderngl.CULL_FACE)
        ctx.front_face = "ccw"

        self.shadow_prog = ctx.program(vertex_shader=SHADOW_VERT, fragment_shader=SHADOW_FRAG)
        self.main_prog = ctx.program(vertex_shader=MAIN_VERT, fragment_shader=MAIN_FRAG)
        self.vfx_prog = ctx.program(vertex_shader=VFX_VERT, fragment_shader=VFX_FRAG)
        self.sky_prog = ctx.program(vertex_shader=SKY_VERT, fragment_shader=SKY_FRAG)
        self.post_prog = ctx.program(vertex_shader=POST_VERT, fragment_shader=POST_FRAG)

        self.shadow_tex = ctx.depth_texture((self.shadow_size, self.shadow_size))
        self.shadow_tex.compare_func = ""
        self.shadow_tex.filter = (moderngl.NEAREST, moderngl.NEAREST)
        self.shadow_tex.repeat_x = False
        self.shadow_tex.repeat_y = False
        self.shadow_fbo = ctx.framebuffer(depth_attachment=self.shadow_tex)

        self.msaa_color = ctx.renderbuffer((self.width, self.height), components=4, samples=0)
        self.msaa_depth = ctx.depth_renderbuffer((self.width, self.height), samples=0)
        self.msaa_fbo = ctx.framebuffer(color_attachments=[self.msaa_color], depth_attachment=self.msaa_depth)

        self.resolve_tex = ctx.texture((self.width, self.height), components=4)
        self.resolve_tex.filter = (moderngl.LINEAR, moderngl.LINEAR)
        self.resolve_fbo = ctx.framebuffer(color_attachments=[self.resolve_tex])

        self.out_tex = ctx.texture((self.width, self.height), components=3)
        self.out_fbo = ctx.framebuffer(color_attachments=[self.out_tex])

        self.sky_vao = ctx.vertex_array(self.sky_prog, [])
        self.post_vao = ctx.vertex_array(self.post_prog, [])

        self.inst_vbo = ctx.buffer(reserve=self.MAX_INSTANCES * 20 * 4)

        mesh_builders = {
            "env_faction_war": _mesh_env_faction_war,
            "env_arena_royale": _mesh_env_arena_royale,
            "env_king_duel": _mesh_env_king_duel,
            "env_spinner_clash": _mesh_env_spinner_clash,
            "env_spinner_0": _mesh_env_spinner_0,
            "env_spinner_1": _mesh_env_spinner_1,
            "env_spinner_2": _mesh_env_spinner_2,
            "env_spinner_3": _mesh_env_spinner_3,
            "env_spinner_4": _mesh_env_spinner_4,
            "trooper": _mesh_trooper,
            "tank_hull": _mesh_tank_hull,
            "tank_turret": _mesh_tank_turret,
            "heli_body": _mesh_heli_body,
            "heli_rotor": _mesh_heli_rotor,
            "artillery": _mesh_artillery,
            "titan": _mesh_titan_mech,
            "fighter_jet": _mesh_fighter_jet,
            "outpost_bunker": _mesh_outpost_bunker,
            "outpost_turret": _mesh_outpost_turret,
            "outpost_ruins": _mesh_outpost_ruins,
            "radar_dish": _mesh_radar_dish,
            "base_citadel": _mesh_base_citadel,
            "base_turret": _mesh_base_turret,
            "base_ruins": _mesh_base_ruins,
            "spinner": _mesh_spinner_body,
            "bey_attack": _mesh_bey_attack,
            "bey_stamina": _mesh_bey_stamina,
            "bey_defense": _mesh_bey_defense,
            "bey_balance": _mesh_bey_balance,
            "bey_legend": _mesh_bey_legend,
            "bey_part_blade": _mesh_bey_part_blade,
            "bey_part_ratchet": _mesh_bey_part_ratchet,
            "bey_part_bit": _mesh_bey_part_bit,
            "missile": _mesh_missile,
            "bomb": _mesh_bomb,
            "crater": _mesh_crater,
            "supply_crate": _mesh_supply_crate,
            "flag": _mesh_flag,
            "smoke_puff": _mesh_smoke_puff,
            "spark_shard": _mesh_spark_shard,
            "box": _mesh_unit_box,
            "sphere": _mesh_unit_sphere,
            "cylinder": _mesh_unit_cylinder,
            "ring": _mesh_unit_ring,
            "thin_ring": _mesh_thin_ring,
        }

        self.meshes = {}
        for name, fn in mesh_builders.items():
            arr = fn()
            vbo = ctx.buffer(arr.tobytes())
            main_vao = ctx.vertex_array(
                self.main_prog,
                [
                    (vbo, "3f 3f 3f 2f", "in_pos", "in_norm", "in_col", "in_mat"),
                    (self.inst_vbo, "4f 4f 4f 4f 3f 1f/i", "in_m0", "in_m1", "in_m2", "in_m3", "in_team_col", "in_flash"),
                ],
            )
            shadow_vao = ctx.vertex_array(
                self.shadow_prog,
                [
                    (vbo, "3f 32x", "in_pos"),
                    (self.inst_vbo, "4f 4f 4f 4f 16x/i", "in_m0", "in_m1", "in_m2", "in_m3"),
                ],
            )
            vfx_vao = ctx.vertex_array(
                self.vfx_prog,
                [
                    (vbo, "3f 3f 20x", "in_pos", "in_norm"),
                    (self.inst_vbo, "4f 4f 4f 4f 3f 1f/i", "in_m0", "in_m1", "in_m2", "in_m3", "in_team_col", "in_flash"),
                ],
            )
            self.meshes[name] = {
                "vbo": vbo,
                "main": main_vao,
                "shadow": shadow_vao,
                "vfx": vfx_vao,
                "count": len(arr),
            }

        self.available = True

    def compute_camera(self, style, now, shake=0.0, victory_prog=0.0, focus_z=0.0):
        """Tactical broadcast 9:16 camera with subtle frontline tracking and cinematic framing."""
        aspect = self.width / float(self.height)
        sway_x = math.sin(now * 0.36) * 0.42
        if victory_prog > 0.0:
            sway_x += math.sin(victory_prog * math.pi * 0.9) * 2.8

        if style == "faction_war":
            fz = max(-1.8, min(1.8, float(focus_z) * 0.28))
            eye = [sway_x, 18.0, 17.5 + fz * 0.65]
            target = [0.0, -0.35, 0.25 + fz]
            fov = 42.0
        elif style == "king_duel":
            eye = [sway_x * 0.95, 17.4, 16.0]
            target = [0.0, 0.20, 0.15]
            fov = 42.5
        elif style == "spinner_clash":
            eye = [sway_x * 0.85, 19.0, 16.6]
            target = [0.0, 0.05, 0.15]
            fov = 42.5
        else:  # arena_royale
            eye = [sway_x * 0.95, 17.6, 16.0]
            target = [0.0, 0.10, 0.15]
            fov = 42.5

        if shake > 0.001:
            eye[0] += math.sin(now * 67.0) * shake * 0.52
            eye[1] += math.cos(now * 53.0) * shake * 0.40

        view = mat4_look_at(eye, target)
        proj = mat4_perspective(fov, aspect, 0.5, 95.0)
        vp = proj @ view

        light_pos = np.array([13.0, 23.5, 11.0], dtype=np.float32)
        light_dir = light_pos / float(np.linalg.norm(light_pos))
        light_view = mat4_look_at(light_pos, (0.0, 0.0, 0.0))
        light_proj = mat4_ortho(-13.5, 13.5, -14.5, 14.5, 2.0, 56.0)
        light_vp = light_proj @ light_view

        return tuple(eye), tuple(target), vp, light_vp, tuple(light_dir)

    def _draw_batches(self, batches, mode="main"):
        for mesh_name, rows in batches.items():
            if not rows:
                continue
            m = self.meshes.get(mesh_name)
            if m is None:
                continue
            n = min(len(rows), self.MAX_INSTANCES)
            arr = np.asarray(rows[:n], dtype=np.float32)
            self.inst_vbo.write(arr.tobytes())
            m[mode].render(moderngl.TRIANGLES, instances=n)

    def render_scene(self, style, now, solid_batches, vfx_batches, shake=0.0, nuke_flash=0.0, is_fever=False, victory_prog=0.0, focus_z=0.0, stadium_idx=0, tension=0.0):
        eye, _target, vp, light_vp, light_dir = self.compute_camera(
            style, now, shake=shake, victory_prog=victory_prog, focus_z=focus_z
        )
        ctx = self.ctx

        # 1. Shadow Pass
        self.shadow_fbo.use()
        ctx.viewport = (0, 0, self.shadow_size, self.shadow_size)
        ctx.clear(depth=1.0)
        ctx.enable(moderngl.DEPTH_TEST | moderngl.CULL_FACE)
        ctx.disable(moderngl.BLEND)
        self.shadow_prog["u_light_vp"].write(light_vp.T.astype(np.float32).tobytes())
        self._draw_batches(solid_batches, mode="shadow")

        # 2. Main 2x MSAA Scene Pass
        self.msaa_fbo.use()
        ctx.viewport = (0, 0, self.width, self.height)
        ctx.clear(0.05, 0.07, 0.11, 1.0, depth=1.0)

        # Grounded military dusk-operations atmosphere palettes + dynamic Beystadium skies!
        palettes = {
            "faction_war": ((0.06, 0.09, 0.14), (0.14, 0.16, 0.21), (0.07, 0.08, 0.11)),
            "arena_royale": ((0.06, 0.08, 0.13), (0.13, 0.14, 0.19), (0.06, 0.07, 0.10)),
            "king_duel": ((0.08, 0.08, 0.12), (0.16, 0.14, 0.18), (0.07, 0.07, 0.10)),
            "spinner_clash": SPINNER_STADIUMS[int(stadium_idx) % len(SPINNER_STADIUMS)]["sky"],
        }
        sky_top, sky_mid, sky_bot = palettes.get(style, palettes["faction_war"])
        ctx.disable(moderngl.DEPTH_TEST | moderngl.CULL_FACE)
        self.sky_prog["u_sky_top"].value = sky_top
        self.sky_prog["u_sky_mid"].value = sky_mid
        self.sky_prog["u_sky_bot"].value = sky_bot
        self.sky_prog["u_time"].value = float(now % 1000.0)
        self.sky_vao.render(moderngl.TRIANGLE_STRIP, vertices=4)

        ctx.enable(moderngl.DEPTH_TEST | moderngl.CULL_FACE)
        self.shadow_tex.use(location=0)
        self.main_prog["u_shadow_map"].value = 0
        self.main_prog["u_vp"].write(vp.T.astype(np.float32).tobytes())
        self.main_prog["u_light_vp"].write(light_vp.T.astype(np.float32).tobytes())
        self.main_prog["u_cam_pos"].value = eye
        self.main_prog["u_light_dir"].value = light_dir
        self.main_prog["u_fog_col"].value = sky_mid
        self.main_prog["u_fever_pulse"].value = (0.5 + 0.5 * math.sin(now * 8.0)) if is_fever else 0.0
        self.main_prog["u_time"].value = float(now % 1000.0)
        self._draw_batches(solid_batches, mode="main")

        # 3. Smoke (alpha-blended) + Additive Energy/Fire VFX
        if vfx_batches:
            ctx.enable(moderngl.BLEND)
            ctx.depth_mask = False
            ctx.disable(moderngl.CULL_FACE)
            self.vfx_prog["u_vp"].write(vp.T.astype(np.float32).tobytes())
            self.vfx_prog["u_cam_pos"].value = eye

            # Draw dark billowing smoke with standard alpha blending first so it looks thick & realistic!
            smoke_rows = vfx_batches.get("smoke_alpha")
            if smoke_rows:
                ctx.blend_func = (moderngl.SRC_ALPHA, moderngl.ONE_MINUS_SRC_ALPHA)
                m_sm = self.meshes.get("smoke_puff")
                if m_sm is not None:
                    n = min(len(smoke_rows), self.MAX_INSTANCES)
                    self.inst_vbo.write(np.asarray(smoke_rows[:n], dtype=np.float32).tobytes())
                    m_sm["vfx"].render(moderngl.TRIANGLES, instances=n)

            # Additive fiery explosions, tracers, shockwaves, lasers & embers
            ctx.blend_func = (moderngl.SRC_ALPHA, moderngl.ONE)
            add_batches = {k: v for k, v in vfx_batches.items() if k != "smoke_alpha"}
            self._draw_batches(add_batches, mode="vfx")

            ctx.depth_mask = True
            ctx.disable(moderngl.BLEND)

        # 4. Resolve MSAA + Filmic ACES Post-Process
        ctx.copy_framebuffer(self.resolve_fbo, self.msaa_fbo)
        self.out_fbo.use()
        ctx.viewport = (0, 0, self.width, self.height)
        ctx.disable(moderngl.DEPTH_TEST | moderngl.CULL_FACE)
        self.resolve_tex.use(location=0)
        self.post_prog["u_scene"].value = 0
        self.post_prog["u_nuke_flash"].value = float(nuke_flash)
        self.post_prog["u_aberration"].value = float(min(0.022, shake * 0.028 + nuke_flash * 0.025))
        self.post_prog["u_shockwave"].value = float(min(1.0, nuke_flash * 1.8 + max(0.0, shake - 0.32) * 1.2))
        self.post_prog["u_tension"].value = float(max(0.0, min(1.0, tension)))
        self.post_prog["u_time"].value = float(now % 1000.0)
        self.post_vao.render(moderngl.TRIANGLE_STRIP, vertices=4)

        raw_rgb = self.out_fbo.read(components=3, alignment=1)
        return raw_rgb, vp

    def release(self):
        if self.ctx is not None:
            try:
                self.ctx.release()
            except Exception:
                pass
            self.ctx = None
            self.available = False


_GLOBAL_WAR_RENDERER = None


def get_war_renderer_3d(width=720, height=1280):
    global _GLOBAL_WAR_RENDERER
    if _GLOBAL_WAR_RENDERER is None:
        _GLOBAL_WAR_RENDERER = WarRenderer3D(width=width, height=height)
    return _GLOBAL_WAR_RENDERER
