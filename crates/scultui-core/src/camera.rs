pub const ORBIT_RAD_PER_PX: f32 = 0.0085;
pub const PITCH_LIMIT_RAD: f32 = 1.50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RenderMode {
    Shaded,
    ShadedEdges,
    Wireframe,
    XRay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Framing {
    Tile,
    Focus,
}

impl Framing {
    pub fn fill(self) -> f32 {
        match self {
            Self::Tile => 0.72,
            Self::Focus => 0.78,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CameraPreset {
    Iso,
    Front,
    Right,
    Top,
}

#[derive(Clone, Copy, Debug)]
pub struct CameraState {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
    pub target: [f32; 3],
    pub fov_deg: f32,
    pub scene_radius: f32,
}

impl Default for CameraState {
    fn default() -> Self {
        Self {
            yaw: -0.74,
            pitch: 0.44,
            distance: 0.46,
            target: [0.0, 0.0, 0.04],
            fov_deg: 36.0,
            scene_radius: 0.12,
        }
    }
}

impl CameraState {
    pub fn eye(&self) -> [f32; 3] {
        let cp = self.pitch.cos();
        let sp = self.pitch.sin();
        let cy = self.yaw.cos();
        let sy = self.yaw.sin();
        [
            self.target[0] + self.distance * cp * cy,
            self.target[1] + self.distance * cp * sy,
            self.target[2] + self.distance * sp,
        ]
    }

    pub fn orbit_from(&mut self, origin: CameraState, dx: f32, dy: f32) {
        self.yaw = origin.yaw - dx * ORBIT_RAD_PER_PX;
        self.pitch =
            (origin.pitch + dy * ORBIT_RAD_PER_PX).clamp(-PITCH_LIMIT_RAD, PITCH_LIMIT_RAD);
    }

    pub fn pan_from(&mut self, origin: CameraState, dx: f32, dy: f32) {
        let right = [-origin.yaw.sin(), origin.yaw.cos(), 0.0_f32];
        let forward = [
            -origin.pitch.cos() * origin.yaw.cos(),
            -origin.pitch.cos() * origin.yaw.sin(),
            -origin.pitch.sin(),
        ];
        let up = cross3(right, forward);
        let scale = origin.distance * 0.0018;
        self.target = [
            origin.target[0] - right[0] * dx * scale + up[0] * dy * scale,
            origin.target[1] - right[1] * dx * scale + up[1] * dy * scale,
            origin.target[2] - right[2] * dx * scale + up[2] * dy * scale,
        ];
    }

    pub fn zoom_bounds(&self) -> (f32, f32) {
        let r = self.scene_radius.max(1e-4);
        (r * 0.25, r * 45.0)
    }

    /// Zooms distance by `factor` with progressive rubber-band resistance past `[min_d, max_d]`.
    pub fn zoom_by(&mut self, factor: f32) {
        let (min_d, max_d) = self.zoom_bounds();
        let next = self.distance * factor;
        if next < min_d {
            // Soft resistance below `min_d`, capped at 0.65 * min_d.
            let hard_min = min_d * 0.65;
            let damped = self.distance + (next - self.distance) * 0.32;
            self.distance = damped.max(hard_min);
        } else if next > max_d {
            // Soft resistance above `max_d`, capped at 1.45 * max_d.
            let hard_max = max_d * 1.45;
            let damped = self.distance + (next - self.distance) * 0.32;
            self.distance = damped.min(hard_max);
        } else {
            self.distance = next;
        }
    }

    /// Gently springs `self.distance` back inside `[min_d, max_d]` after rubber-band overshoot.
    /// Returns `true` while still rebounding.
    pub fn settle_zoom_bounds(&mut self, dt: f32) -> bool {
        let (min_d, max_d) = self.zoom_bounds();
        let clamped = self.distance.clamp(min_d, max_d);
        let diff = clamped - self.distance;
        let eps = (self.scene_radius * 1e-4).max(1e-5);
        if diff.abs() <= eps {
            if self.distance != clamped {
                self.distance = clamped;
            }
            return false;
        }
        let alpha = 1.0 - (-12.0 * dt.clamp(0.0, 0.1)).exp();
        self.distance += diff * alpha;
        true
    }

    pub fn apply_preset(&mut self, preset: CameraPreset) {
        match preset {
            CameraPreset::Iso => {
                self.yaw = -0.74;
                self.pitch = 0.44;
            }
            CameraPreset::Front => {
                self.yaw = -std::f32::consts::FRAC_PI_2;
                self.pitch = 0.02;
            }
            CameraPreset::Right => {
                self.yaw = 0.0;
                self.pitch = 0.02;
            }
            CameraPreset::Top => {
                self.yaw = -std::f32::consts::FRAC_PI_2;
                self.pitch = 1.48;
            }
        }
    }

    /// Scale- and yaw-invariant AABB framing for any unit (`um`..`km`) or world offset.
    pub fn fit_bounds(&mut self, min: [f32; 3], max: [f32; 3], aspect: f32, fill_ratio: f32) {
        let cx = 0.5 * (min[0] + max[0]);
        let cy = 0.5 * (min[1] + max[1]);
        let cz = 0.5 * (min[2] + max[2]);
        let hx = (0.5 * (max[0] - min[0])).max(1e-4);
        let hy = (0.5 * (max[1] - min[1])).max(1e-4);
        let hz = (0.5 * (max[2] - min[2])).max(1e-4);
        let radius = (hx * hx + hy * hy + hz * hz).sqrt().max(1e-4);

        let cp = self.pitch.cos().abs();
        let sp = self.pitch.sin().abs();
        let r_xy = hx.hypot(hy);
        let proj_x = r_xy;
        let proj_y = sp * r_xy + cp * hz;
        let proj_z = cp * r_xy + sp * hz;

        let tan_y = (self.fov_deg.to_radians() * 0.5).tan().max(0.1);
        let tan_x = tan_y * aspect.clamp(0.35, 3.5);
        let fill = fill_ratio.clamp(0.45, 0.90);

        let dist_y = proj_y / (tan_y * fill) + proj_z * 0.75;
        let dist_x = proj_x / (tan_x * fill) + proj_z * 0.75;

        self.target = [cx, cy, cz];
        self.scene_radius = radius;
        self.distance = dist_x.max(dist_y).max(radius * 1.25);
    }

    /// Exponentially damp `self` toward `goal`, returning `true` while still moving.
    pub fn damp_toward(&mut self, goal: CameraState, dt: f32) -> bool {
        let alpha = 1.0 - (-10.0 * dt.clamp(0.0, 0.1)).exp();
        let eps = (goal.scene_radius.max(self.scene_radius) * 1e-4).max(1e-5);
        let mut moving = false;

        let mut dyaw = goal.yaw - self.yaw;
        while dyaw > std::f32::consts::PI {
            dyaw -= std::f32::consts::TAU;
        }
        while dyaw < -std::f32::consts::PI {
            dyaw += std::f32::consts::TAU;
        }
        if dyaw.abs() > 1e-4 {
            self.yaw += dyaw * alpha;
            moving = true;
        } else {
            self.yaw = goal.yaw;
        }

        let dpitch = goal.pitch - self.pitch;
        if dpitch.abs() > 1e-4 {
            self.pitch += dpitch * alpha;
            moving = true;
        } else {
            self.pitch = goal.pitch;
        }

        let ddist = goal.distance - self.distance;
        if ddist.abs() > eps {
            self.distance += ddist * alpha;
            moving = true;
        } else {
            self.distance = goal.distance;
        }

        for i in 0..3 {
            let dtgt = goal.target[i] - self.target[i];
            if dtgt.abs() > eps {
                self.target[i] += dtgt * alpha;
                moving = true;
            } else {
                self.target[i] = goal.target[i];
            }
        }
        self.scene_radius = goal.scene_radius;
        moving
    }
}

pub fn build_view_proj(
    eye: [f32; 3],
    target: [f32; 3],
    fov_y: f32,
    aspect: f32,
    distance: f32,
) -> [[f32; 4]; 4] {
    let f = norm3(sub3(target, eye));
    let s = norm3(cross3(f, [0.0, 0.0, 1.0]));
    let u = cross3(s, f);

    let view = [
        [s[0], u[0], -f[0], 0.0],
        [s[1], u[1], -f[1], 0.0],
        [s[2], u[2], -f[2], 0.0],
        [-dot3(s, eye), -dot3(u, eye), dot3(f, eye), 1.0],
    ];

    let d = distance.max(1e-3);
    let near = (d * 0.015).max(1e-5);
    let far = (d * 30.0).max(near * 2000.0);
    let fy = 1.0 / (fov_y * 0.5).tan();
    let fx = fy / aspect.max(0.1);
    let nf = 1.0 / (near - far);

    let proj = [
        [fx, 0.0, 0.0, 0.0],
        [0.0, fy, 0.0, 0.0],
        [0.0, 0.0, far * nf, -1.0],
        [0.0, 0.0, near * far * nf, 0.0],
    ];

    mul_mat4(proj, view)
}

fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn norm3(v: [f32; 3]) -> [f32; 3] {
    let l = dot3(v, v).sqrt().max(1e-8);
    [v[0] / l, v[1] / l, v[2] / l]
}

pub fn mul_mat4(a: [[f32; 4]; 4], b: [[f32; 4]; 4]) -> [[f32; 4]; 4] {
    let mut out = [[0.0_f32; 4]; 4];
    for c in 0..4 {
        for r in 0..4 {
            out[c][r] =
                a[0][r] * b[c][0] + a[1][r] * b[c][1] + a[2][r] * b[c][2] + a[3][r] * b[c][3];
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn camera_fits_any_unit_scale_and_offset() {
        let mut cm_cam = CameraState::default();
        cm_cam.fit_bounds([-25.0, -20.0, 0.0], [25.0, 20.0, 165.0], 0.72, 0.72);
        assert!((cm_cam.target[2] - 82.5).abs() < 1e-3);
        assert!(cm_cam.distance > 250.0, "must not clamp cm models to 40.0");

        let mut big_cam = CameraState::default();
        big_cam.fit_bounds([100.0, -200.0, 10.0], [160.0, -140.0, 510.0], 1.5, 0.75);
        assert!((big_cam.target[0] - 130.0).abs() < 1e-3);
        assert!(big_cam.distance > 600.0);

        let mut micro_cam = CameraState::default();
        micro_cam.fit_bounds([-0.001, -0.001, 0.0], [0.001, 0.001, 0.004], 1.0, 0.75);
        assert!(micro_cam.distance > 0.003 && micro_cam.distance < 0.05);

        let mut top_a = CameraState::default();
        top_a.apply_preset(CameraPreset::Top);
        top_a.fit_bounds([-50.0, -50.0, 0.0], [50.0, 50.0, 10.0], 1.5, 0.75);
        let mut top_b = top_a;
        top_b.yaw = 0.0;
        top_b.fit_bounds([-50.0, -50.0, 0.0], [50.0, 50.0, 10.0], 1.5, 0.75);
        assert!((top_a.distance - top_b.distance).abs() < 1e-4);
    }

    #[test]
    fn damp_takes_shortest_angular_path() {
        let mut cam = CameraState {
            yaw: 3.0,
            ..CameraState::default()
        };
        let goal = CameraState { yaw: -3.0, ..cam };
        assert!(cam.damp_toward(goal, 0.05));
        assert!(
            cam.yaw > 3.0,
            "should cross +pi rather than reversing through 0"
        );
    }
}
