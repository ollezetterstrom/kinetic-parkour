use crate::course::*;
use macroquad::prelude::*;

#[cfg(test)]
mod tests;

pub const DT: f32 = 1. / 120.;
const RADIUS: f32 = 0.36;
const HEIGHT: f32 = 1.80;
const SLIDE_HEIGHT: f32 = 1.10;
const GRAVITY: f32 = 25.;
const JUMP_SPEED: f32 = 13.;
const RUN_SPEED: f32 = 10.;
const PERFECT_WINDOW: f32 = 0.14;
const WALL_MIN_SPEED: f32 = 6.5;
const WALL_ATTACH_PAD: f32 = 0.16;
const WALL_KEEP_PAD: f32 = 0.18;
const LEDGE_MAX_STEP: f32 = 0.85;
const WALL_ADHERE: f32 = 22.;
/// Vertical look deadzone while wall gliding (matches the default camera pitch).
const WALL_PITCH_DEAD: f32 = 0.10;
/// Look angle beyond the deadzone that gives maximum climb/dive angle.
const WALL_PITCH_RANGE: f32 = 0.75;
const WALL_MAX_CLIMB: f32 = 0.85;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Cue {
    Jump,
    Coyote,
    Vault,
    Kick,
    Perfect,
    Checkpoint,
    Finish,
    Step,
    Land,
    Glide,
    Fail,
}
#[derive(Default, Copy, Clone)]
pub struct Input {
    pub movement: Vec2,
    pub jump: bool,
    pub held: bool,
    pub slide: bool,
    pub pressed: bool,
}
#[derive(Default)]
pub struct Run {
    pub pos: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub ticks: u32,
    pub peak: f32,
    pub air_sync: f32,
    pub cp: usize,
    pub finished: bool,
    pub caught: bool,
    pub track_depth: f32,
    pub ghost: Vec<[f32; 3]>,
    pub ground: Option<usize>,
    pub ground_normal: Vec3,
    pub wall_glide: bool,
    pub wall_normal: Vec3,
    pub eye: f32,
    pub message: &'static str,
    pub toast: f32,
    pub cues: Vec<Cue>,
    pub previous_eye: Vec3,
    pub fov_boost: f32,
    pub previous_fov: f32,
    fov_kick: f32,
    bob: f32,
    phase: f32,
    dip: f32,
    step_time: f32,
    vault_score: f32,
    grace: f32,
    buffer: f32,
    shift: f32,
    air: f32,
    impact: f32,
    landing: f32,
    vault: f32,
    kick: f32,
    touch_wall: Vec3,
}
impl Run {
    pub fn start() -> Self {
        Self {
            pos: vec3(0., 0., -2.),
            pitch: -0.10,
            ground: Some(0),
            ground_normal: Vec3::Y,
            eye: 1.57,
            previous_eye: vec3(0., 1.57, -2.),
            ..Self::default()
        }
    }
    pub fn respawn(&mut self, c: &Course) {
        let mut next = Self::start();
        if self.cp > 0 {
            let g = c.gates[self.cp - 1];
            next.pos = g.pos;
            next.yaw = g.yaw;
            next.ground = c.decks.iter().position(|d| {
                if d.depth > 2. {
                    return false;
                }
                let (x, z) = d.local(g.pos);
                d.contains(x, z) && (d.height(z) - g.pos.y).abs() < 0.05
            });
            if let Some(idx) = next.ground {
                next.ground_normal = c.decks[idx].normal();
            } else {
                next.ground = None;
            }
        }
        next.previous_eye = next.eye_pos();
        next.cp = self.cp;
        next.ticks = self.ticks;
        next.peak = self.peak;
        next.ghost = std::mem::take(&mut self.ghost);
        *self = next;
    }
    pub fn eye_pos(&self) -> Vec3 {
        self.pos + Vec3::Y * (self.eye + self.bob - self.dip)
    }
    pub fn align(&self, d: Deck) -> f32 {
        ((forward(self.yaw).dot(d.dir) - 0.25) / 0.75)
            .clamp(0., 1.)
            .powf(1.25)
    }
    fn height(slide: bool) -> f32 {
        if slide { SLIDE_HEIGHT } else { HEIGHT }
    }
    fn offsets(height: f32) -> [f32; 3] {
        [RADIUS, height * 0.5, (height - RADIUS).max(RADIUS)]
    }
    fn notify(&mut self, msg: &'static str, sound: Cue) {
        self.message = msg;
        self.toast = 0.9;
        self.cues.push(sound);
    }
    fn feedback(&mut self, i: Input) {
        let speed = self.velocity.length();
        let target = if i.slide && self.ground.is_some() && !self.wall_glide {
            1.05
        } else {
            1.57
        };
        self.eye += (target - self.eye) * 16. * DT;
        self.dip *= (-14. * DT).exp();
        self.fov_kick *= (-7. * DT).exp();
        let boost = ((speed - 6.) * 0.85).clamp(0., 28.) + self.fov_kick;
        self.fov_boost += (boost - self.fov_boost) * 8. * DT;
        if self.ground.is_some() && !i.slide && speed > 1.5 {
            self.phase += (speed * 1.1).min(16.) * DT;
            self.bob = self.phase.sin() * 0.036;
            self.step_time -= DT;
            if self.step_time <= 0. && speed > 3. && i.movement != Vec2::ZERO {
                self.cues.push(Cue::Step);
                self.step_time = (2.9 / speed).clamp(0.16, 0.30);
            }
        } else {
            self.bob *= 0.85;
        }
    }
    fn ground_velocity(&mut self, n: Vec3) {
        if n.y.abs() > 0.05 {
            self.velocity.y = -(self.velocity.x * n.x + self.velocity.z * n.z) / n.y;
        }
    }
    fn slide(&mut self, d: Deck, f: Vec3, side: f32, gn: Vec3) {
        let mut h = vec3(self.velocity.x, 0., self.velocity.z);
        let speed = h.length();
        if d.grade == 0. {
            let glide = (speed - (0.35 + 0.025 * speed) * DT).max(0.);
            h = h.normalize_or_zero() * glide;
            if glide > 1. {
                h += f.cross(Vec3::Y) * side * glide * 1.6 * DT;
                h = h.clamp_length_max(glide);
            }
        } else {
            let score = self.align(d);
            if score <= 0. {
                h *= 1. - 0.55 * DT;
            } else {
                self.vault = 0.22;
                self.vault_score = score;
                let steep = d.grade.atan().sin();
                h += (d.dir * 25. * steep * (0.65 + 1.45 * score) + f * 2.6 * score) * DT;
                h *= 1. - 0.22 * DT;
                if self.landing > 0. && self.impact > 2. {
                    let scale = score * steep / 0.55;
                    if self.shift > 0. {
                        h += d.dir.lerp(f, 0.28).normalize()
                            * ((5.5 + 0.65 * self.impact) * scale).min(18.);
                        self.fov_kick = 7.;
                        self.notify("PERFECT LAND-SLIDE", Cue::Perfect);
                    } else {
                        h += d.dir * (0.42 * self.impact * scale).min(10.);
                        self.fov_kick = 3.5;
                        self.message = "SLOPE DROP";
                        self.toast = 0.85;
                    }
                    self.impact = 0.;
                }
            }
        }
        self.velocity.x = h.x;
        self.velocity.z = h.z;
        self.ground_velocity(gn);
    }
    fn ground_run(&mut self, wish: Vec3, input: Vec2, gn: Vec3) {
        let mut h = vec3(self.velocity.x, 0., self.velocity.z);
        let cap = RUN_SPEED * input.length();
        let drag = if h.length() > cap + 0.2 { 3.2 } else { 5.2 };
        h *= (1. - drag * DT).max(0.);
        if wish != Vec3::ZERO {
            h += wish * (cap - h.dot(wish)).clamp(0., 88. * DT);
        }
        self.velocity.x = h.x;
        self.velocity.z = h.z;
        self.ground_velocity(gn);
    }
    fn steer_air(&mut self, wish: Vec3, strafe: bool) {
        self.air_sync = 0.;
        if wish == Vec3::ZERO {
            return;
        }
        let mut h = vec3(self.velocity.x, 0., self.velocity.z);
        let speed = h.length();
        if speed < 6. {
            h = (h + wish * (38. * DT)).clamp_length_max(6.);
            self.velocity.x = h.x;
            self.velocity.z = h.z;
            return;
        }
        let travel = h / speed;
        let along = travel.dot(wish).clamp(-1., 1.);
        let lateral = wish - travel * along;
        let heading = (h + lateral * (24. * DT)).normalize();
        let brake = (-along - 0.12).max(0.) * 35.;
        if strafe {
            let width = (2.8 / speed).clamp(0.07, 0.16);
            self.air_sync = (1. - ((along - 0.18) / width).abs()).max(0.);
        }
        let gain = 5.5 * self.air_sync * (16. / speed).min(1.);
        h = heading * (speed + (gain - brake) * DT);
        self.velocity.x = h.x;
        self.velocity.z = h.z;
    }
    /// Desired fraction of wall-glide speed aimed up the wall from camera pitch.
    fn wall_climb(pitch: f32) -> f32 {
        let dead = WALL_PITCH_DEAD;
        let amount = (pitch.abs() - dead).max(0.) / WALL_PITCH_RANGE;
        (amount.min(1.) * pitch.signum() * WALL_MAX_CLIMB).clamp(-WALL_MAX_CLIMB, WALL_MAX_CLIMB)
    }
    fn steer_wall(&mut self, wish: Vec3, normal: Vec3, pitch: f32) {
        let vt = self.velocity - normal * self.velocity.dot(normal);
        let mut speed = vt.length();
        if speed > 0.01 {
            let dir = vt / speed;
            // Steer the horizontal heading along the wall with WASD, keeping
            // the total speed constant. Camera pitch then tilts that velocity
            // up or down the wall plane so every orange wall can be climbed or
            // dived without injecting momentum.
            let mut hdir = vec3(dir.x, 0., dir.z).normalize_or_zero();
            let w = wish - normal * wish.dot(normal);
            let wh = vec3(w.x, 0., w.z);
            if hdir == Vec3::ZERO && wh.length_squared() > 0.0001 {
                hdir = wh.normalize();
            }
            if hdir != Vec3::ZERO && wh.length_squared() > 0.0001 {
                let wh = wh.normalize();
                let along = hdir.dot(wh);
                let rate = if along < -0.1 { 6. } else { 3.2 };
                hdir = (hdir + wh * (rate * DT)).normalize();
                let brake = (-along - 0.2).max(0.) * 16.;
                speed = (speed - brake * DT).max(0.);
            }
            let climb = Self::wall_climb(pitch);
            let target = if hdir == Vec3::ZERO {
                Vec3::Y * climb
            } else {
                hdir * (1. - climb * climb).sqrt() + Vec3::Y * climb
            };
            let blend = 1. - (-8. * DT).exp();
            let dir = dir.lerp(target, blend).normalize_or_zero();
            self.velocity = dir * speed - normal * (WALL_ADHERE * DT);
            return;
        }
        // Adhesion pushes into the surface. Collision redirects that push
        // along the wall, so the wall never injects tangential speed or locks
        // the camera/position to a route.
        self.velocity = vt - normal * (WALL_ADHERE * DT);
    }
    fn collide(&mut self, c: &Course, height: f32, cutoff: Option<f32>) {
        let offsets = Self::offsets(height);
        for _ in 0..5 {
            let mut any = false;
            for off in offsets {
                let center = self.pos + Vec3::Y * off;
                for d in &c.decks {
                    if cutoff.is_some_and(|y| deck_anchor_y(*d) > y) {
                        continue;
                    }
                    if let Some((n, pen, _)) = d.sphere_contact(center, RADIUS) {
                        self.pos += n * pen;
                        let vn = self.velocity.dot(n);
                        if vn < 0. {
                            self.velocity -= n * vn;
                        }
                        any = true;
                    }
                }
                for b in c.bend.iter().chain(c.bends.iter()) {
                    let b = *b;
                    if cutoff.is_some_and(|y| b.center.y > y) {
                        continue;
                    }
                    if let Some((n, pen)) = b.sphere_contact(center, RADIUS) {
                        self.pos += n * pen;
                        let vn = self.velocity.dot(n);
                        if vn < 0. {
                            self.velocity -= n * vn;
                        }
                        any = true;
                    }
                }
            }
            if !any {
                break;
            }
        }
    }
    /// Probe contacts within `pad` of the capsule. Returns ground deck,
    /// ground normal, and the strongest vertical wall normal.
    fn probe(
        &self,
        c: &Course,
        height: f32,
        pad: f32,
        cutoff: Option<f32>,
    ) -> (Option<usize>, Vec3, Vec3) {
        let offsets = Self::offsets(height);
        let r = RADIUS + pad;
        let mut ground = None;
        let mut gn = Vec3::Y;
        let mut ground_score = -1.;
        let mut wall = Vec3::ZERO;
        let mut wall_score = -1.;
        for off in offsets {
            let center = self.pos + Vec3::Y * off;
            for (idx, d) in c.decks.iter().enumerate() {
                if cutoff.is_some_and(|y| deck_anchor_y(*d) > y) {
                    continue;
                }
                if let Some((n, pen, face)) = d.sphere_contact(center, r) {
                    if n.y > 0.68 {
                        let score = n.y + pen * 0.1;
                        if score > ground_score {
                            ground_score = score;
                            ground = Some(idx);
                            gn = n;
                        }
                    } else if face && n.y.abs() < 0.38 && pen > wall_score {
                        wall_score = pen;
                        wall = n;
                    }
                }
            }
            for b in c.bend.iter().chain(c.bends.iter()) {
                let b = *b;
                if cutoff.is_some_and(|y| b.center.y > y) {
                    continue;
                }
                if let Some((n, pen)) = b.sphere_contact(center, r)
                    && n.y.abs() < 0.38
                    && pen > wall_score
                {
                    wall_score = pen;
                    wall = n;
                }
            }
        }
        (ground, gn, wall)
    }
    fn near_wall(&self, c: &Course, height: f32, cutoff: Option<f32>) -> Vec3 {
        self.probe(c, height, WALL_KEEP_PAD, cutoff).2
    }
    fn glide_wall_probe(&self, c: &Course, height: f32, pad: f32, cutoff: Option<f32>) -> Vec3 {
        let offsets = Self::offsets(height);
        let r = RADIUS + pad;
        let mut wall = Vec3::ZERO;
        let mut wall_score = -1.;
        for off in offsets {
            let center = self.pos + Vec3::Y * off;
            for d in &c.decks {
                if d.depth <= 2. || cutoff.is_some_and(|y| deck_anchor_y(*d) > y) {
                    continue;
                }
                if let Some((n, pen, face)) = d.sphere_contact(center, r)
                    && face
                    && n.y.abs() < 0.38
                    && pen > wall_score
                {
                    wall_score = pen;
                    wall = n;
                }
            }
            for b in c.bend.iter().chain(c.bends.iter()) {
                let b = *b;
                if cutoff.is_some_and(|y| b.center.y > y) {
                    continue;
                }
                if let Some((n, pen)) = b.sphere_contact(center, r)
                    && n.y.abs() < 0.38
                    && pen > wall_score
                {
                    wall_score = pen;
                    wall = n;
                }
            }
        }
        wall
    }
    fn try_ledge_vault(&mut self, c: &Course, pre_vel: Vec3, cutoff: Option<f32>) -> bool {
        if self.velocity.y >= 8. {
            return false;
        }
        for d in &c.decks {
            if d.depth > 2. || cutoff.is_some_and(|y| deck_anchor_y(*d) > y) {
                continue;
            }
            let (lx, lz) = d.local(self.pos);
            let hw = d.width * 0.5;
            let dx = (lx.abs() - hw).max(0.);
            let dz = if lz < 0. {
                -lz
            } else if lz > d.length {
                lz - d.length
            } else {
                0.
            };
            if dx > RADIUS + 0.18 || dz > RADIUS + 0.18 || (dx == 0. && dz == 0.) {
                continue;
            }
            let clamped_x = lx.clamp(-hw, hw);
            let clamped_z = lz.clamp(0., d.length);
            let top_y = d.height(clamped_z);
            let deficit = top_y - self.pos.y;
            if !(0.02..=LEDGE_MAX_STEP).contains(&deficit) {
                continue;
            }
            let rim = d.point(clamped_x, clamped_z);
            let to_rim = vec3(rim.x - self.pos.x, 0., rim.z - self.pos.z).normalize_or_zero();
            if to_rim == Vec3::ZERO || vec3(pre_vel.x, 0., pre_vel.z).dot(to_rim) < 1.5 {
                continue;
            }
            self.pos.y = top_y + 0.04;
            self.pos += to_rim * 0.14;
            self.velocity.x = pre_vel.x;
            self.velocity.z = pre_vel.z;
            self.velocity.y = self.velocity.y.max(2.2);
            self.notify("LEDGE VAULT", Cue::Vault);
            return true;
        }
        false
    }
    pub fn step(&mut self, c: &Course, i: Input) {
        if self.finished || (self.ticks == 0 && i.movement == Vec2::ZERO && !i.jump && !i.slide) {
            return;
        }
        self.previous_eye = self.eye_pos();
        self.previous_fov = self.fov_boost;
        if !c.survival && self.ticks.is_multiple_of(6) {
            self.ghost.push(self.pos.to_array());
        }
        self.ticks += 1;
        let cutoff = c.survival.then(|| c.erase_y(self.ticks as f32 * DT));
        let height = Self::height(i.slide);
        let old_ground = self.ground;
        let was_ground = self.ground.is_some();
        let was_gliding = self.wall_glide;
        self.toast -= DT;
        self.landing -= DT;
        self.vault -= DT;
        self.kick -= DT;
        self.shift = if i.pressed {
            PERFECT_WINDOW
        } else {
            self.shift - DT
        };
        self.buffer = if i.jump { 0.18 } else { self.buffer - DT };
        self.grace = if self.ground.is_some() {
            0.18
        } else {
            self.grace - DT
        };
        if self.ground.is_some() {
            self.air = 0.;
        } else {
            self.air += DT;
        }
        let f = forward(self.yaw);
        let wish = (f * i.movement.y + f.cross(Vec3::Y) * i.movement.x).normalize_or_zero();
        let near = self.near_wall(c, height, cutoff);
        self.touch_wall = near;

        // Keep the glide surface normal current. It is only a contact force;
        // moving off the end or releasing Shift ends the glide immediately.
        if self.wall_glide {
            let gwall = self.glide_wall_probe(c, height, WALL_KEEP_PAD, cutoff);
            if gwall != Vec3::ZERO {
                self.wall_normal = gwall;
            } else {
                self.wall_glide = false;
            }
        }

        if let Some(idx) = self.ground
            && i.slide
            && !self.wall_glide
        {
            self.slide(c.decks[idx], f, i.movement.x, self.ground_normal);
        }

        if self.buffer > 0. {
            let can_ground_jump = !self.wall_glide && (self.ground.is_some() || self.grace > 0.);
            if can_ground_jump {
                self.velocity.y = self.velocity.y.max(0.) + JUMP_SPEED;
                let hspeed = vec2(self.velocity.x, self.velocity.z).length();
                if self.vault > 0. && hspeed > 11. {
                    self.velocity.y += 1.5;
                    self.velocity += f * (3.2 * self.vault_score.max(0.4));
                    self.notify("SLIDE VAULT", Cue::Vault);
                } else if self.ground.is_none() {
                    self.notify("COYOTE JUMP", Cue::Coyote);
                } else {
                    self.cues.push(Cue::Jump);
                }
                self.ground = None;
                self.grace = 0.;
                self.buffer = 0.;
                self.vault = 0.;
                self.wall_glide = false;
            } else if near != Vec3::ZERO && self.kick <= 0. {
                self.velocity += near * (11.5 - self.velocity.dot(near));
                self.velocity.y = self.velocity.y.max(12.);
                self.kick = 0.3;
                self.buffer = 0.;
                self.ground = None;
                self.wall_glide = false;
                self.notify("WALL KICK", Cue::Kick);
            }
        }

        self.air_sync = 0.;
        if self.wall_glide && i.slide {
            self.steer_wall(wish, self.wall_normal, self.pitch);
        } else if self.ground.is_some() {
            self.wall_glide = false;
            if !i.slide {
                self.ground_run(wish, i.movement, self.ground_normal);
            }
        } else {
            self.wall_glide = false;
            if i.movement.y < 0. && self.air >= 0.08 {
                // Redirect velocity downward instead of braking mid-air.
                let strafe_wish = f.cross(Vec3::Y) * i.movement.x;
                if strafe_wish != Vec3::ZERO {
                    self.steer_air(strafe_wish.normalize(), true);
                }
                let speed = self.velocity.length();
                if speed > 1. {
                    let dir = self.velocity / speed;
                    let horiz = vec3(dir.x, 0., dir.z).normalize_or_zero();
                    let target = if horiz == Vec3::ZERO {
                        -Vec3::Y
                    } else {
                        horiz * 0.65 - Vec3::Y * 0.76
                    };
                    if dir.y > target.y {
                        let blend = 1. - (-6.5 * DT).exp();
                        self.velocity = dir.lerp(target, blend).normalize_or_zero() * speed;
                    }
                }
            } else {
                self.steer_air(wish, i.movement.x != 0. && i.movement.y == 0.);
            }
            let gravity = if i.movement.y < 0. {
                1.25
            } else if !i.held && self.velocity.y > 3.5 {
                2.1
            } else if i.held && self.velocity.y.abs() < 2.4 {
                0.78
            } else if self.velocity.y < -0.5 {
                1.18
            } else {
                1.
            };
            self.velocity.y -= GRAVITY * gravity * DT;
        }

        let pre_vel = self.velocity;
        let steps = ((pre_vel.length() * DT) / 0.20).ceil().clamp(1., 5.) as usize;
        for _ in 0..steps {
            self.pos += self.velocity * (DT / steps as f32);
            self.collide(c, height, cutoff);
        }
        let (ground, gn, wall) = self.probe(c, height, 0.035, cutoff);
        let landed = ground.is_some() && !was_ground && self.air >= 0.12;
        if landed {
            let normal_vel = pre_vel.dot(gn).min(0.);
            self.impact = (-normal_vel).max(0.);
            self.landing = PERFECT_WINDOW;
            self.dip = (self.impact * 0.011).clamp(0.03, 0.24);
            self.step_time = 0.16;
            if self.impact > 5. {
                self.cues.push(Cue::Land);
            }
        }
        self.ground = ground;
        self.ground_normal = gn;
        if ground.is_some() && !self.wall_glide {
            self.ground_velocity(gn);
        }
        self.touch_wall = wall;
        let vaulted = ground.is_none()
            && !self.wall_glide
            && (i.movement.y > 0. || i.held)
            && self.try_ledge_vault(c, pre_vel, cutoff);
        let attach_wall = if i.slide {
            self.glide_wall_probe(c, height, WALL_ATTACH_PAD, cutoff)
        } else {
            Vec3::ZERO
        };
        let hspeed = vec2(self.velocity.x, self.velocity.z).length();
        let pre_tan = if attach_wall != Vec3::ZERO {
            let t = pre_vel - attach_wall * pre_vel.dot(attach_wall);
            vec2(t.x, t.z).length()
        } else {
            0.
        };
        let glide_speed = self.velocity.length();
        if !vaulted
            && i.slide
            && self.kick <= 0.
            && attach_wall != Vec3::ZERO
            && (hspeed >= WALL_MIN_SPEED || pre_tan >= WALL_MIN_SPEED)
        {
            self.wall_glide = true;
            self.wall_normal = attach_wall;
        } else if self.wall_glide
            && (!i.slide || glide_speed < WALL_MIN_SPEED)
        {
            self.wall_glide = false;
        } else if self.wall_glide && attach_wall == Vec3::ZERO {
            // Give a little grace on the curve so a single far substep cannot
            // flicker contact off while the rider is still against the wall.
            if self.glide_wall_probe(c, height, WALL_KEEP_PAD, cutoff) == Vec3::ZERO {
                self.wall_glide = false;
            }
        }
        if self.wall_glide {
            let n = self.wall_normal;
            let vn = self.velocity.dot(n);
            if vn < 0. {
                self.velocity -= n * vn;
            }
            if !was_gliding {
                self.cues.push(Cue::Glide);
            }
        }

        self.feedback(i);
        self.peak = self.peak.max(self.velocity.length());
        if self.cp < c.gates.len() {
            let g = c.gates[self.cp];
            let v = self.pos - g.pos;
            let f = forward(g.yaw);
            let lateral = v.x * -f.z + v.z * f.x;
            let along = v.x * f.x + v.z * f.z;
            if lateral.abs() < g.width * 0.55 && (-1.0..9.).contains(&v.y) && along.abs() < 3. {
                if g.finish {
                    self.finished = true;
                    self.cues.push(Cue::Finish);
                } else {
                    self.cp += 1;
                    self.notify("CHECKPOINT", Cue::Checkpoint);
                }
            }
        }
        if c.survival {
            if ground.is_some() || self.wall_glide {
                self.track_depth = self.track_depth.min(self.pos.y);
            }
            let cutoff = c.erase_y(self.ticks as f32 * DT);
            // The erase only kills once the piece supporting the player has
            // vanished. Being above the boundary while still standing on an
            // active ramp or wall is safe.
            let support_erased = old_ground
                .is_some_and(|idx| c.decks.get(idx).is_some_and(|d| deck_anchor_y(*d) > cutoff));
            let fall_limit = c.void.max(self.track_depth - SURVIVE_FALL_DEPTH);
            if support_erased && ground.is_none() {
                self.finished = true;
                self.caught = true;
                self.notify("SWALLOWED BY THE ERASE", Cue::Fail);
            } else if self.pos.y < fall_limit {
                self.finished = true;
                self.caught = false;
                self.notify("FELL INTO THE VOID", Cue::Fail);
            }
            return;
        }
        if self.pos.y < c.void {
            self.respawn(c);
        }
    }
}
