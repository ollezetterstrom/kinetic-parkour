use macroquad::prelude::*;
use std::f32::consts::PI;

pub const LAB: usize = 7;
pub const WALL_RUN: usize = 8;
pub const HAIRPIN: usize = 9;
pub const SURVIVE: usize = 10;
pub const COURSE_COUNT: usize = 11;
pub const NAMES: [&str; COURSE_COUNT] = [
    "SLIPWAY",
    "SLALOM DROP",
    "RICOCHET",
    "SKYWAY",
    "CROSSWIND",
    "PINNACLE",
    "AFTERBURN",
    "TRACK LAB",
    "HIGH WIRE",
    "HAIRPIN",
    "SURVIVE",
];
// Gold is intentionally demanding: it usually needs clean lines and mechanics,
// not just surviving the route. Silver and bronze leave room to learn.
pub const TARGETS: [[f32; 3]; COURSE_COUNT] = [
    [8.2, 11.8, 17.2],
    [8.1, 10.5, 13.8],
    [12.1, 15.0, 19.2],
    [7.8, 13.5, 22.1],
    [11.9, 13.2, 15.5],
    [14.7, 17.1, 20.5],
    [14.5, 21.6, 32.2],
    [22., 32., 55.],
    [8.9, 13.4, 22.0],
    [7.1, 11.3, 19.2],
    [0., 0., 0.],
];

// Survival: the erase boundary descends from above. Its effective speed along
// the track ramps quickly toward a terminal speed, then flattens out. Track
// pieces vanish once their height is above the boundary.
const SURVIVE_START_Y: f32 = 6.;
const SURVIVE_SLOPE: f32 = 0.20;
const SURVIVE_BASE_SPEED: f32 = 6.5;
const SURVIVE_MAX_SPEED: f32 = 100.;
const SURVIVE_RAMP_TIME: f32 = 105.;
/// How far below the last ridden surface a survival runner may fall before
/// the void ends the run. Kept generous so riders can drop onto lower pieces
/// and take shortcuts.
pub const SURVIVE_FALL_DEPTH: f32 = 120.;
/// Always keep this much descending track streamed ahead below the runner.
const SURVIVE_LOOKAHEAD: f32 = 200.;

pub fn forward(yaw: f32) -> Vec3 {
    vec3(yaw.sin(), 0., yaw.cos())
}

// Origin is the midpoint of the leading (highest) top edge. `dir` points down
// the deck horizontally; `length` is its horizontal projection. The physical
// solid is an oriented box whose top is the deck surface and whose thickness
// extends along -normal. Every face is solid.
#[derive(Clone, Copy)]
pub struct Deck {
    pub origin: Vec3,
    pub dir: Vec3,
    pub width: f32,
    pub length: f32,
    pub grade: f32,
    pub depth: f32,
}
impl Deck {
    pub fn across(self) -> Vec3 {
        Vec3::Y.cross(self.dir)
    }
    pub fn normal(self) -> Vec3 {
        (Vec3::Y + self.dir * self.grade).normalize()
    }
    pub fn along(self) -> Vec3 {
        (self.dir - Vec3::Y * self.grade).normalize()
    }
    pub fn along_len(self) -> f32 {
        self.length * (1. + self.grade * self.grade).sqrt()
    }
    pub fn point(self, x: f32, z: f32) -> Vec3 {
        self.origin + self.across() * x + (self.dir - Vec3::Y * self.grade) * z
    }
    /// Horizontal deck coordinates, used for sliding alignment and course logic.
    pub fn local(self, p: Vec3) -> (f32, f32) {
        let d = p - self.origin;
        (d.dot(self.across()), d.dot(self.dir))
    }
    pub fn height(self, z: f32) -> f32 {
        self.origin.y - z * self.grade
    }
    pub fn contains(self, x: f32, z: f32) -> bool {
        x.abs() <= self.width / 2. && (0.0..=self.length).contains(&z)
    }
    /// Sphere contact against the solid box, including sides, ends, and
    /// underside. The flag is true only for a clean single-face contact; edge
    /// and corner contacts still collide, but do not count as a glide wall.
    pub fn sphere_contact(self, p: Vec3, radius: f32) -> Option<(Vec3, f32, bool)> {
        let span_xz = self.length + self.width * 0.5 + radius + 0.1;
        if (p.x - self.origin.x).abs() > span_xz || (p.z - self.origin.z).abs() > span_xz {
            return None;
        }
        let y_drop = self.length * self.grade.abs();
        if p.y - radius > self.origin.y + y_drop + self.depth
            || p.y + radius < self.origin.y - y_drop - self.depth
        {
            return None;
        }
        let a = self.across();
        let v = self.along();
        let n = self.normal();
        let rel = p - self.origin;
        let (lx, ly, lz) = (rel.dot(a), rel.dot(v), rel.dot(n));
        let (hw, hl, depth) = (self.width / 2., self.along_len(), self.depth);
        let (cx, cy, cz) = (lx.clamp(-hw, hw), ly.clamp(0., hl), lz.clamp(-depth, 0.));
        if cx == lx && cy == ly && cz == lz {
            let faces = [
                (lx + hw, -a),
                (hw - lx, a),
                (ly, -v),
                (hl - ly, v),
                (lz + depth, -n),
                (-lz, n),
            ];
            let (clearance, normal) = faces
                .into_iter()
                .min_by(|x, y| x.0.total_cmp(&y.0))
                .unwrap();
            return Some((normal, radius + clearance, true));
        }
        // Contacts on the rim of the top/bottom faces are rounded off. This
        // lets the capsule roll cleanly off a lip (and onto a higher one)
        // instead of snagging on the corner with a diagonal normal. Side,
        // end, and full face contacts remain solid.
        let fx = (lx - cx).abs() > 0.00001;
        let fy = (ly - cy).abs() > 0.00001;
        let fz = (lz - cz).abs() > 0.00001;
        if fz && (fx || fy) {
            return None;
        }
        let local = vec3(lx - cx, ly - cy, lz - cz);
        let dist = local.length();
        if dist <= 0.00001 || dist >= radius {
            return None;
        }
        let normal = (a * local.x + v * local.y + n * local.z) / dist;
        let face = u8::from(fx) + u8::from(fy) + u8::from(fz) == 1;
        Some((normal, radius - dist, face))
    }
}

#[derive(Clone, Copy)]
pub struct Gate {
    pub pos: Vec3,
    pub width: f32,
    pub yaw: f32,
    pub finish: bool,
}
#[derive(Clone, Copy)]
pub struct Bend {
    pub center: Vec3,
    pub radius: f32,
    pub thickness: f32,
    pub bottom: f32,
    pub top: f32,
    pub start: f32,
    pub end: f32,
    pub yaw: f32,
    pub flip: bool,
}
impl Bend {
    pub fn across(self) -> Vec3 {
        Vec3::Y.cross(forward(self.yaw))
    }
    pub fn forward(self) -> Vec3 {
        forward(self.yaw)
    }
    /// Sphere contact with the curved slab: inside face, outside face, and rim.
    pub fn sphere_contact(self, p: Vec3, radius: f32) -> Option<(Vec3, f32)> {
        if p.y + radius <= self.bottom || p.y - radius >= self.top {
            return None;
        }
        let (dx, dz) = (p.x - self.center.x, p.z - self.center.z);
        let d = dx.hypot(dz);
        if d < 0.00001 {
            return None;
        }
        let a = self.across();
        let f = self.forward();
        let u = (dx * a.x + dz * a.z) * if self.flip { -1. } else { 1. };
        let v = dx * f.x + dz * f.z;
        let angle = v.atan2(u).rem_euclid(std::f32::consts::TAU);
        if angle < self.start || angle > self.end {
            return None;
        }
        let radial = vec3(dx / d, 0., dz / d);
        let outer = self.radius + self.thickness;
        if d <= self.radius {
            let pen = radius - (self.radius - d);
            (pen > 0.).then_some((-radial, pen))
        } else if d < outer {
            let to_inner = d - self.radius;
            let to_outer = outer - d;
            if to_inner < to_outer {
                Some((-radial, radius + to_inner))
            } else {
                Some((radial, radius + to_outer))
            }
        } else if d < outer + radius {
            Some((radial, radius - (d - outer)))
        } else {
            None
        }
    }
    pub fn point(self, angle: f32, radius: f32, y: f32) -> Vec3 {
        let u = if self.flip { -angle.cos() } else { angle.cos() };
        self.center
            + self.across() * (u * radius)
            + self.forward() * (angle.sin() * radius)
            + Vec3::Y * (y - self.center.y)
    }
}
pub const WALL_WIDTH: f32 = 1.5;
/// Sink flat glide walls slightly into the approach pad's edge so the pad's
/// black side face is never coplanar with the orange wall face.
const WALL_OVERLAP: f32 = 0.08;
#[derive(Default)]
pub struct Course {
    pub decks: Vec<Deck>,
    pub gates: Vec<Gate>,
    pub void: f32,
    pub bend: Option<Bend>,
    pub bends: Vec<Bend>,
    pub survival: bool,
    pub(crate) survival_edge: Vec3,
    pub(crate) survival_state: u64,
    pub(crate) survival_chunks: u32,
    pub(crate) survival_min_y: f32,
    pub(crate) survival_heading: f32,
    pub(crate) survival_leg: Vec3,
    pub(crate) survival_turn: f32,
}
/// Height used to decide when a survival piece has been erased.
pub fn deck_anchor_y(d: Deck) -> f32 {
    if d.depth > 2. {
        d.origin.y - 12.
    } else {
        d.point(0., 0.).y.min(d.point(0., d.length).y)
    }
}
impl Course {
    fn pad(&mut self, center: Vec3, width: f32, length: f32) {
        self.pad_dir(center, width, length, Vec3::Z);
    }
    fn pad_dir(&mut self, center: Vec3, width: f32, length: f32, dir: Vec3) {
        self.decks.push(Deck {
            origin: center - dir * length / 2.,
            dir,
            width,
            length,
            grade: 0.,
            depth: 1.,
        });
    }
    fn ramp(&mut self, origin: Vec3, width: f32, len: f32, angle: f32, yaw: f32) -> Vec3 {
        let pitch = angle.to_radians();
        let d = Deck {
            origin,
            dir: forward(yaw.to_radians()),
            width,
            length: len * pitch.cos(),
            grade: pitch.tan(),
            depth: 1.,
        };
        self.decks.push(d);
        d.point(0., d.length)
    }
    fn checkpoint(&mut self, pos: Vec3, width: f32, yaw: f32) {
        self.gates.push(Gate {
            pos,
            width,
            yaw: yaw.to_radians(),
            finish: false,
        });
    }
    fn island(&mut self, edge: Vec3, offset: Vec3, width: f32, length: f32, gate: bool) -> Vec3 {
        let center = edge + offset + Vec3::Z * (length / 2.);
        self.pad(center, width, length);
        if gate {
            self.checkpoint(center, width, 0.);
        }
        center + Vec3::Z * (length / 2.)
    }
    fn chute(&mut self, edge: Vec3, yaw: f32, angle: f32, length: f32, width: f32) -> Vec3 {
        self.ramp(edge + vec3(0., -2.4, 2.8), width, length, angle, yaw)
    }
    /// Same drop-in chute, but offset along the travel direction so reversed
    /// legs and angles keep the same 2.8 m gap and 2.4 m drop.
    fn chute_dir(&mut self, edge: Vec3, yaw: f32, angle: f32, length: f32, width: f32) -> Vec3 {
        let dir = forward(yaw.to_radians());
        self.ramp(
            edge + dir * 2.8 + vec3(0., -2.4, 0.),
            width,
            length,
            angle,
            yaw,
        )
    }
    fn wall(&mut self, inner_center: Vec3, width: f32, length: f32, top: f32, bottom: f32) {
        self.pad(vec3(inner_center.x, top, inner_center.z), width, length);
        self.decks.last_mut().unwrap().depth = top - bottom;
    }
    fn wall_dir(
        &mut self,
        center: Vec3,
        width: f32,
        length: f32,
        dir: Vec3,
        top: f32,
        bottom: f32,
    ) {
        self.pad_dir(vec3(center.x, top, center.z), width, length, dir);
        self.decks.last_mut().unwrap().depth = top - bottom;
    }
    fn island_dir(
        &mut self,
        edge: Vec3,
        heading: f32,
        offset: Vec3,
        width: f32,
        length: f32,
        gate: bool,
    ) -> Vec3 {
        let dir = forward(heading);
        let across = Vec3::Y.cross(dir);
        let shift = across * offset.x + Vec3::Y * offset.y + dir * offset.z;
        let center = edge + shift + dir * (length * 0.5);
        self.pad_dir(center, width, length, dir);
        if gate {
            self.checkpoint(center, width, heading.to_degrees());
        }
        center + dir * (length * 0.5)
    }
    fn chute_heading(
        &mut self,
        edge: Vec3,
        heading: f32,
        yaw: f32,
        angle: f32,
        length: f32,
        width: f32,
    ) -> Vec3 {
        let pitch = angle.to_radians();
        let dir = forward(heading + yaw.to_radians());
        let d = Deck {
            origin: edge + dir * 2.8 + vec3(0., -2.4, 0.),
            dir,
            width,
            length: length * pitch.cos(),
            grade: pitch.tan(),
            depth: 1.,
        };
        self.decks.push(d);
        d.point(0., d.length)
    }
    /// Effective speed of the erase boundary along the track.
    pub fn purge_speed(&self, seconds: f32) -> f32 {
        let t = seconds.max(0.);
        SURVIVE_MAX_SPEED
            - (SURVIVE_MAX_SPEED - SURVIVE_BASE_SPEED) * (-t / SURVIVE_RAMP_TIME).exp()
    }
    /// Distance the erase boundary has travelled along the track.
    pub fn purge_distance(&self, seconds: f32) -> f32 {
        let t = seconds.max(0.);
        let span = SURVIVE_MAX_SPEED - SURVIVE_BASE_SPEED;
        SURVIVE_MAX_SPEED * t - span * SURVIVE_RAMP_TIME * (1. - (-t / SURVIVE_RAMP_TIME).exp())
    }
    /// Height of the descending erase boundary. Track pieces whose height is
    /// above this vanish, and the player is caught if they rise above it.
    pub fn erase_y(&self, seconds: f32) -> f32 {
        SURVIVE_START_Y - SURVIVE_SLOPE * self.purge_distance(seconds)
    }
    /// Exact seconds from `seconds` until the accelerating erase reaches height `y`.
    pub fn erase_eta(&self, seconds: f32, y: f32) -> f32 {
        let t = seconds.max(0.);
        let gap = self.erase_y(t) - y;
        if gap <= 0. {
            return 0.;
        }
        let min_drop_rate = (SURVIVE_SLOPE * self.purge_speed(t)).max(0.001);
        let mut lo = 0.;
        let mut hi = gap / min_drop_rate;
        for _ in 0..20 {
            let mid = (lo + hi) * 0.5;
            if self.erase_y(t + mid) > y {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        (lo + hi) * 0.5
    }
    fn survival_chunk(&mut self) {
        let n = self.survival_chunks;
        let heading = self.survival_heading;
        let dir = forward(heading);
        let across = Vec3::Y.cross(dir);
        let mut edge = self.survival_edge;
        let mut state = self.survival_state;
        let mut pick = |count: u32| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 32) as u32 % count) as f32
        };
        let lateral = (edge - self.survival_leg).dot(across);
        let recenter = (-lateral * 0.9).clamp(-10., 10.);
        let sign = if pick(2) < 0.5 { -1. } else { 1. };
        let width = (9.4 - (n as f32 * 0.025).min(1.6)).max(7.6);
        let kind = if n == 0 {
            1
        } else if n == 1 {
            pick(5) as u32
        } else {
            pick(6) as u32
        };
        if kind == 5 {
            // 180-degree hairpin, alternating handedness so lanes never overlap.
            let side = self.survival_turn;
            let (end, new_heading) = self.survival_hairpin(edge, heading, side);
            self.survival_turn = -side;
            self.survival_heading = new_heading;
            self.survival_leg = end;
            edge = end;
        } else {
            match kind {
                0 => {
                    // Island hops and a chute.
                    let jumps = if pick(2) < 0.4 { 2 } else { 1 };
                    for j in 0..jumps {
                        let dx =
                            sign * (1.5 + pick(3)) * if j == 0 { 1. } else { -1. } + recenter * 0.25;
                        let offset = vec3(dx, pick(4) * 0.4 - 0.3, 3.0 + pick(3));
                        edge = self.island_dir(edge, heading, offset, width + 0.5, 13.5 + pick(4), false);
                    }
                    let yaw = (recenter + sign * (8. + pick(14))).clamp(-22., 22.);
                    let (angle, len, w) = (18. + pick(10), 24. + pick(12), width + 1.8);
                    edge = self.chute_heading(edge, heading, yaw, angle, len, w);
                    edge = self.island_dir(edge, heading, Vec3::ZERO, 12.5, 14., false);
                }
                1 => {
                    // Straight drop-in chute with a generous landing slab.
                    let yaw = (recenter + sign * (6. + pick(14))).clamp(-22., 22.);
                    let (angle, len, w) = (20. + pick(8), 26. + pick(10), width + 1.8);
                    edge = self.chute_heading(edge, heading, yaw, angle, len, w);
                    edge = self.island_dir(edge, heading, Vec3::ZERO, 12.5, 15., false);
                }
                2 | 3 => {
                    // Long wall-ride section on either the left (+1) or right (-1) side.
                    let yaw = (recenter * 0.6 + sign * 3.).clamp(-8., 8.);
                    let (angle, ramp_len, wall_len) =
                        (22. + pick(4), 24. + pick(8), 40. + pick(4) * 5.);
                    edge = self.wall_piece_dir(
                        edge,
                        heading,
                        width + 2.,
                        yaw,
                        angle,
                        ramp_len,
                        wall_len,
                        sign,
                    );
                }
                _ => {
                    // Stepping islands into a ramp.
                    for j in 0..2 {
                        let dx = sign * (1.5 + pick(3)) * if j == 0 { 1. } else { -0.6 };
                        let (dy, gap, len) = (pick(4) * 0.35 - 0.25, 3.0 + pick(3), 13. + pick(4));
                        edge = self.island_dir(
                            edge,
                            heading,
                            vec3(dx, dy, gap),
                            width,
                            len,
                            false,
                        );
                    }
                    let yaw = (recenter + sign * (5. + pick(10))).clamp(-20., 20.);
                    let (angle, len, w) = (21. + pick(8), 24. + pick(10), width + 1.5);
                    edge = self.chute_heading(edge, heading, yaw, angle, len, w);
                }
            }
        }
        self.survival_state = state;
        self.survival_edge = edge;
        self.survival_chunks = n + 1;
        self.survival_min_y = self.survival_min_y.min(edge.y - 12.);
        self.void = self.survival_min_y - 12.;
    }
    /// Drop destroyed pieces from the front of the survival track so high-speed
    /// runs stay cheap. Returns how many decks were removed.
    pub fn trim_survival(&mut self, cutoff: f32) -> usize {
        if !self.survival {
            return 0;
        }
        let mut removed = 0;
        while removed < self.decks.len() && deck_anchor_y(self.decks[removed]) > cutoff {
            removed += 1;
        }
        if removed > 0 {
            self.decks.drain(..removed);
        }
        let mut dropped_bends = 0;
        while dropped_bends < self.bends.len() && self.bends[dropped_bends].center.y > cutoff {
            dropped_bends += 1;
        }
        if dropped_bends > 0 {
            self.bends.drain(..dropped_bends);
        }
        removed
    }
    /// Extend the endless survival track to stay well below the player.
    pub fn extend_survival(&mut self, player_y: f32) {
        if !self.survival {
            return;
        }
        let mut guard = 0;
        while self.survival_edge.y > player_y - SURVIVE_LOOKAHEAD && guard < 512 {
            self.survival_chunk();
            guard += 1;
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn wall_piece_dir(
        &mut self,
        edge: Vec3,
        heading: f32,
        width: f32,
        yaw: f32,
        angle: f32,
        ramp_len: f32,
        wall_len: f32,
        side: f32,
    ) -> Vec3 {
        let dir = forward(heading);
        let across = Vec3::Y.cross(dir);
        let a = self.chute_heading(edge, heading, yaw, angle, ramp_len, width);
        let ry = a.y;
        let pad_len = 18.;
        self.pad_dir(a + dir * (pad_len * 0.5), width, pad_len, dir);
        let wall_start = 6.;
        let wall_end = wall_start + wall_len;
        let top = ry + 12.;
        let bottom = ry - 20.;
        let wall_center = a
            + across * (side * (width * 0.5 + WALL_WIDTH * 0.5 - WALL_OVERLAP))
            + dir * ((wall_start + wall_end) * 0.5);
        self.wall_dir(wall_center, WALL_WIDTH, wall_len, dir, top, bottom);
        let land_y = ry - 2.;
        let land_lat = side * (width * 0.5 - 2.);
        let land_w = width + 2.;
        let land_len = 24.;
        let land_start = wall_end + 1.;
        let drop = Vec3::Y * (land_y - ry);
        let land_center = a + across * land_lat + dir * (land_start + land_len * 0.5) + drop;
        self.pad_dir(land_center, land_w, land_len, dir);
        if !self.survival {
            self.checkpoint(land_center, land_w - 2., heading.to_degrees());
        }
        a + across * land_lat + dir * (land_start + land_len) + drop
    }
    fn survival_hairpin(&mut self, edge: Vec3, heading: f32, side: f32) -> (Vec3, f32) {
        let dir = forward(heading);
        let turn = Vec3::Y.cross(dir) * side;
        let a = self.chute_heading(edge, heading, 0., 24., 30., 10.);
        let ry = a.y;
        self.pad_dir(a + dir * 4., 10., 8., dir);
        let radius = 24.;
        let inner = 0.75;
        let straight_start = 1.;
        let entry = 6.;
        let top = ry + 12.;
        let bottom = ry - 24.;
        let straight_len = entry + 0.1 - straight_start;
        let wall_center =
            a + turn * (inner + WALL_WIDTH * 0.5) + dir * ((straight_start + entry + 0.1) * 0.5);
        self.wall_dir(wall_center, WALL_WIDTH, straight_len, dir, top, bottom);
        self.bends.push(Bend {
            center: a + turn * (inner - radius) + dir * entry,
            radius,
            thickness: WALL_WIDTH,
            bottom,
            top,
            start: 0.,
            end: PI,
            yaw: heading,
            flip: side < 0.,
        });
        let land_y = ry - 2.;
        let land_lat = inner - 2. * radius - 0.4;
        let drop = Vec3::Y * (land_y - ry);
        let land_center = a + turn * land_lat + dir * (entry - 15.5) + drop;
        self.pad_dir(land_center, 14., 29., dir);
        let exit_edge = a + turn * land_lat + dir * (entry - 30.) + drop;
        let reverse = heading + PI;
        let end = self.chute_heading(exit_edge, reverse, 0., 25., 32., 12.);
        (end, reverse)
    }
    #[allow(clippy::too_many_arguments)]
    fn wall_piece(
        &mut self,
        edge: Vec3,
        width: f32,
        yaw: f32,
        angle: f32,
        ramp_len: f32,
        wall_len: f32,
        side: f32,
    ) -> Vec3 {
        let a = self.chute_dir(edge, yaw, angle, ramp_len, width);
        let ry = a.y;
        let pad_len = 18.;
        self.pad(a + Vec3::Z * (pad_len * 0.5), width, pad_len);
        let inner_x = a.x + side * (width * 0.5 - WALL_OVERLAP);
        let wall_start = a.z + 6.;
        let wall_end = wall_start + wall_len;
        let top = ry + 12.;
        let bottom = ry - 20.;
        self.wall(
            vec3(
                inner_x + side * (WALL_WIDTH / 2.),
                0.,
                (wall_start + wall_end) * 0.5,
            ),
            WALL_WIDTH,
            wall_len,
            top,
            bottom,
        );
        let land_y = ry - 2.;
        let land_x = inner_x - side * 2.;
        let land_w = width + 2.;
        let land_len = 24.;
        let land_start = wall_end + 1.;
        let land_center = vec3(land_x, land_y, land_start + land_len * 0.5);
        self.pad(land_center, land_w, land_len);
        if !self.survival {
            self.checkpoint(land_center, land_w - 2., 0.);
        }
        vec3(land_x, land_y, land_start + land_len)
    }
    fn hairpin_piece(&mut self, edge: Vec3) -> Vec3 {
        let lane = edge.x;
        let a = self.chute(edge, 0., 24., 30., 10.);
        self.pad(a + Vec3::Z * 4., 10., 8.);
        let ry = a.y;
        let inner_x = lane + 0.75;
        let straight_start = a.z + 1.;
        let entry_z = a.z + 6.;
        let radius = 24.;
        let center = vec3(inner_x - radius, ry, entry_z);
        let top = ry + 14.;
        let bottom = ry - 24.;
        let straight_len = entry_z + 0.1 - straight_start;
        self.wall(
            vec3(
                inner_x + WALL_WIDTH / 2.,
                0.,
                (straight_start + entry_z + 0.1) * 0.5,
            ),
            WALL_WIDTH,
            straight_len,
            top,
            bottom,
        );
        self.bend = Some(Bend {
            center,
            radius,
            thickness: WALL_WIDTH,
            bottom,
            top,
            start: 0.,
            end: PI,
            yaw: 0.,
            flip: false,
        });
        let exit_x = center.x - radius;
        let land_y = ry - 2.;
        let land_center = vec3(exit_x - 0.4, land_y, entry_z - 15.5);
        self.pad(land_center, 14., 29.);
        self.checkpoint(land_center, 12., 180.);
        let edge = vec3(land_center.x, land_y, entry_z - 30.);
        self.chute_dir(edge, 180., 25., 32., 12.)
    }
    fn generate(&mut self, seed: u32) -> (Vec3, f32) {
        let mut state = u64::from(seed) + 1;
        let mut pick = |count: u32| {
            state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            ((state >> 32) as u32 % count) as f32
        };
        let mut edge = Vec3::Z * 7.;
        let mut finish_deg = 0.;
        let mut has_wall = false;
        for stage in 0..4 {
            let sign = pick(2) * 2. - 1.;
            let width = 9. - stage as f32 * 0.65;
            let roll = pick(4) as u32;
            let pattern = if stage == 3 {
                if roll == 3 { 4 } else { roll }
            } else if stage == 2 && !has_wall {
                3
            } else {
                roll
            };
            if pattern == 3 {
                let pad_width = width + 3.;
                let yaw = sign * (6. + pick(7));
                let angle = 22. + pick(5);
                let ramp_len = 24. + pick(8);
                let wall_len = 44. + pick(4) * 6.;
                edge = self.wall_piece(edge, pad_width, yaw, angle, ramp_len, wall_len, sign);
                has_wall = true;
                continue;
            }
            if pattern == 4 {
                edge = self.hairpin_piece(edge);
                finish_deg = 180.;
                continue;
            }
            let jumps = if pattern == 0 { 2 } else { 1 };
            for n in 0..jumps {
                let dx = sign * (2. + pick(4)) * if n == 0 { 1. } else { -1. };
                let offset = vec3(dx, pick(5) * 0.55 - 0.45, 3.5 + pick(4));
                edge = self.island(edge, offset, width, 12. + pick(4), false);
            }
            let yaw = sign * (8. + pick(15));
            edge = self.chute(edge, yaw, 18. + pick(10), 24. + pick(12), width + 2.);
            if pattern == 2 {
                edge = self.island(edge, Vec3::ZERO, 13., 14., false);
                edge = self.chute(edge, -yaw, 22. + pick(6), 23. + pick(8), width + 2.);
            }
            if stage < 3 {
                edge = self.island(edge, Vec3::ZERO, 14., 16., true);
            }
        }
        (edge, finish_deg)
    }
    fn high_wire(&mut self) -> (Vec3, f32, f32) {
        let a = self.chute(Vec3::Z * 7., 0., 24., 32., 11.);
        self.pad(a + Vec3::Z * 10., 12., 20.);
        let ry = a.y;
        self.checkpoint(a + Vec3::Z * 6., 10., 0.);
        let wall_start = a.z + 8.;
        let wall_len = 105.;
        let wall_end = wall_start + wall_len;
        let inner_x = 6. - WALL_OVERLAP;
        let top = ry + 12.;
        let bottom = ry - 20.;
        self.wall(
            vec3(inner_x + WALL_WIDTH / 2., 0., (wall_start + wall_end) / 2.),
            WALL_WIDTH,
            wall_len,
            top,
            bottom,
        );
        let land_y = ry - 2.;
        let land_center = vec3(inner_x - 2., land_y, wall_end + 13.5);
        self.pad(land_center, 14., 25.);
        self.checkpoint(land_center, 12., 0.);
        let edge = vec3(inner_x - 2., land_y, wall_end + 26.);
        (self.chute_dir(edge, 0., 25., 30., 12.), 14., 9.)
    }
    fn hairpin(&mut self) -> (Vec3, f32, f32) {
        let lane = -2.;
        let a = self.chute(vec3(lane, 0., 7.), 0., 24., 30., 10.);
        self.pad(a + Vec3::Z * 4., 10., 8.);
        let ry = a.y;
        self.checkpoint(a + Vec3::Z * 2., 9., 0.);
        let inner_x = -1.25;
        let straight_start = a.z + 1.;
        let entry_z = a.z + 6.;
        let radius = 24.;
        let center = vec3(inner_x - radius, ry, entry_z);
        let top = ry + 14.;
        let bottom = ry - 24.;
        let straight_len = entry_z + 0.1 - straight_start;
        self.wall(
            vec3(
                inner_x + WALL_WIDTH / 2.,
                0.,
                (straight_start + entry_z + 0.1) / 2.,
            ),
            WALL_WIDTH,
            straight_len,
            top,
            bottom,
        );
        self.bend = Some(Bend {
            center,
            radius,
            thickness: WALL_WIDTH,
            bottom,
            top,
            start: 0.,
            end: PI,
            yaw: 0.,
            flip: false,
        });
        let exit_x = center.x - radius;
        let land_y = ry - 2.;
        let land_center = vec3(exit_x - 0.4, land_y, entry_z - 15.5);
        self.pad(land_center, 14., 29.);
        self.checkpoint(land_center, 12., 180.);
        let edge = vec3(land_center.x, land_y, entry_z - 30.);
        (self.chute_dir(edge, 180., 25., 32., 12.), 14., 9.)
    }
    pub fn new(id: usize, seed: u32) -> Self {
        let mut c = Self::default();
        c.pad(Vec3::ZERO, 12., 14.);
        if id == SURVIVE {
            c.survival = true;
            c.survival_edge = Vec3::Z * 7.;
            c.survival_state = 0x5AFE_1234 ^ u64::from(seed);
            c.survival_min_y = 0.;
            c.survival_heading = 0.;
            c.survival_leg = Vec3::Z * 7.;
            c.survival_turn = 1.;
            c.void = -24.;
            c.extend_survival(0.);
            return c;
        }
        let (end, width, half, finish_deg): (Vec3, f32, f32, f32) = match id {
            0 => {
                let a = c.ramp(vec3(0., -2.2, 11.), 10., 30., 22., 0.);
                c.pad(a + Vec3::Z * 9., 12., 18.);
                c.checkpoint(a + Vec3::Z * 8., 12., 0.);
                c.pad(a + vec3(0., 1.8, 29.), 12., 14.);
                let b = c.ramp(a + vec3(0., -0.2, 40.), 11., 32., 19., 0.);
                c.pad(b + Vec3::Z * 9., 13., 18.);
                (
                    c.ramp(b + vec3(0., -2.2, 22.), 12., 34., 26., 0.),
                    16.,
                    10.,
                    0.,
                )
            }
            1 => {
                let a = c.ramp(vec3(0., -2., 10.), 10., 30., 22., 22.);
                c.pad(a + Vec3::Z * 7., 14., 14.);
                c.checkpoint(a + Vec3::Z * 7., 13., -18.);
                let b = c.ramp(a + vec3(-2., -2.2, 16.), 11., 32., 24., -26.);
                c.pad(b + Vec3::Z * 8., 14., 16.);
                c.checkpoint(b + Vec3::Z * 8., 13., 16.);
                (
                    c.ramp(b + vec3(1., -2., 18.), 11., 30., 21., 18.),
                    16.,
                    9.,
                    0.,
                )
            }
            2 => {
                c.pad(vec3(0., 2.5, 14.), 9., 10.);
                c.pad(vec3(0., 4.9, 29.), 9., 10.);
                c.pad(vec3(0., 4.9, 48.), 10., 12.);
                c.checkpoint(vec3(0., 4.9, 48.), 10., 0.);
                let a = c.ramp(vec3(0., 2.8, 57.), 10., 28., 25., 0.);
                c.pad(a + Vec3::Z * 8., 12., 16.);
                for (x, z) in [(-6.5, 24.), (6.5, 38.)] {
                    c.pad(a + vec3(x, 8.5, z), 1.4, 20.);
                    c.decks.last_mut().unwrap().depth = 9.;
                }
                c.pad(a + vec3(0., -1.6, 32.), 5., 38.);
                c.pad(a + Vec3::Z * 58., 12., 14.);
                (
                    c.ramp(a + vec3(0., -2.5, 68.), 12., 32., 27., 0.),
                    16.,
                    10.,
                    0.,
                )
            }
            3 => {
                let a = c.ramp(vec3(0., -2.5, 11.), 10., 36., 28., 0.);
                c.pad(a + Vec3::Z * 12., 8., 11.);
                c.pad(a + vec3(0., 2.3, 28.), 8., 11.);
                c.checkpoint(a + vec3(0., 2.3, 28.), 8., -14.);
                let b = c.ramp(a + vec3(0., 0.2, 37.), 10., 34., 24., -18.);
                c.pad(b + Vec3::Z * 10., 12., 14.);
                c.checkpoint(b + Vec3::Z * 10., 12., 16.);
                let d = c.ramp(b + vec3(0., -2.2, 20.), 11., 30., 22., 18.);
                c.pad(d + Vec3::Z * 10., 12., 14.);
                (
                    c.ramp(d + vec3(0., -2.4, 21.), 12., 34., 27., 0.),
                    18.,
                    11.,
                    0.,
                )
            }
            4 => {
                let mut e = Vec3::Z * 7.;
                for (dx, dy, gap, width, cp) in [
                    (5., 0.6, 5., 8., false),
                    (6., 1., 5., 7., true),
                    (-5., -0.5, 6., 6., false),
                    (-7., 0., 5., 6., true),
                    (5., 1.4, 6., 5., false),
                ] {
                    e = c.island(e, vec3(dx, dy, gap), width, 12., cp);
                }
                (c.chute(e, 18., 24., 32., 9.), 14., 10., 0.)
            }
            5 => {
                let mut e = Vec3::Z * 7.;
                for sign in [1., -1.] {
                    for n in 0..3 {
                        e = c.island(
                            e,
                            vec3(sign * (2. + n as f32), 2.45, 4. + n as f32),
                            7. - n as f32,
                            11.,
                            n == 2,
                        );
                    }
                    e = c.chute(e, -sign * 15., 29., 31., 10.);
                    e = c.island(e, Vec3::ZERO, 12., 15., true);
                }
                (e, 14., 10., 0.)
            }
            6 => {
                let mut e = Vec3::Z * 7.;
                for (yaw, grade, len, transfer) in [
                    (12., 26., 42., false),
                    (-20., 22., 36., true),
                    (-12., 28., 44., false),
                    (21., 24., 38., true),
                ] {
                    e = c.chute(e, yaw, grade, len, 9.);
                    e = c.island(e, Vec3::ZERO, 10., 16., transfer);
                    if transfer {
                        e = c.island(e, vec3(0., 1.5, 7.), 7., 14., false);
                    }
                }
                (c.chute(e, 0., 30., 45., 8.), 16., 12., 0.)
            }
            LAB => {
                let (e, deg) = c.generate(seed);
                (e, 16., 11., deg)
            }
            WALL_RUN => {
                let (e, w, h) = c.high_wire();
                (e, w, h, 0.)
            }
            HAIRPIN => {
                let (e, w, h) = c.hairpin();
                (e, w, h, 180.)
            }
            _ => unreachable!(),
        };
        let finish_yaw = finish_deg.to_radians();
        let pos = end + forward(finish_yaw) * half;
        c.pad(pos, width, half * 2.);
        c.gates.push(Gate {
            pos,
            width: width - 1.,
            yaw: finish_yaw,
            finish: true,
        });
        let floor_low = c
            .decks
            .iter()
            .filter(|d| d.depth <= 2.)
            .map(|d| d.height(d.length))
            .fold(end.y, f32::min);
        c.void = floor_low - 12.;
        c
    }
}

#[test]
fn erase_eta_matches_erase_y() {
    let c = Course::new(SURVIVE, 0);
    for t in [0., 15., 60., 180.] {
        let target_y = c.erase_y(t) - 18.;
        let eta = c.erase_eta(t, target_y);
        assert!(eta > 0., "t={t} eta={eta}");
        assert!((c.erase_y(t + eta) - target_y).abs() < 0.01);
    }
    assert_eq!(c.erase_eta(10., c.erase_y(10.) + 5.), 0.);
}
