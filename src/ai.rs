use crate::{course::*, game::*};
use macroquad::prelude::*;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub const OBS_DIM: usize = 52;
pub const H1: usize = 64;
pub const H2: usize = 48;
pub const ACT_DIM: usize = 6;
pub const PARAM_COUNT: usize =
    OBS_DIM * H1 + H1 + H1 * H2 + H2 + H2 * ACT_DIM + ACT_DIM;
pub const DECISION_SKIP: u32 = 3; // 40 Hz (25ms) for sharp 140ms PERFECT LAND-SLIDE timing

#[derive(Clone, Serialize, Deserialize)]
pub struct Brain {
    pub weights: Vec<f32>,
}

impl Brain {
    pub fn new_initial(seed: u64) -> Self {
        let mut rng = Rng(seed ^ 0x9E37_79B9_7F4A_7C15);
        let mut w = Vec::with_capacity(PARAM_COUNT);
        let w1_end = OBS_DIM * H1;
        let b1_end = w1_end + H1;
        let w2_end = b1_end + H1 * H2;
        let b2_end = w2_end + H2;
        let w3_end = b2_end + H2 * ACT_DIM;
        for i in 0..PARAM_COUNT {
            let v = if i < w1_end {
                rng.next_normal() * 0.22
            } else if i < b1_end {
                0.
            } else if i < w2_end {
                rng.next_normal() * 0.20
            } else if i < b2_end {
                0.
            } else if i < w3_end {
                rng.next_normal() * 0.14
            } else {
                0.
            };
            w.push(v);
        }
        w[w3_end + 3] = 0.55;
        w[w3_end + 4] = -0.15;
        w[w3_end + 5] = 0.0;
        Self { weights: w }
    }

    pub fn forward(&self, obs: &[f32; OBS_DIM]) -> [f32; ACT_DIM] {
        let w = &self.weights;
        let mut off = 0usize;

        let mut h1 = [0f32; H1];
        let w1 = &w[off..off + OBS_DIM * H1];
        off += OBS_DIM * H1;
        let b1 = &w[off..off + H1];
        off += H1;
        for j in 0..H1 {
            let row = &w1[j * OBS_DIM..(j + 1) * OBS_DIM];
            let mut sum = b1[j];
            for i in 0..OBS_DIM {
                sum += row[i] * obs[i];
            }
            h1[j] = sum.tanh();
        }

        let mut h2 = [0f32; H2];
        let w2 = &w[off..off + H1 * H2];
        off += H1 * H2;
        let b2 = &w[off..off + H2];
        off += H2;
        for j in 0..H2 {
            let row = &w2[j * H1..(j + 1) * H1];
            let mut sum = b2[j];
            for i in 0..H1 {
                sum += row[i] * h1[i];
            }
            h2[j] = sum.tanh();
        }

        let mut out = [0f32; ACT_DIM];
        let w3 = &w[off..off + H2 * ACT_DIM];
        off += H2 * ACT_DIM;
        let b3 = &w[off..off + ACT_DIM];
        for j in 0..ACT_DIM {
            let row = &w3[j * H2..(j + 1) * H2];
            let mut sum = b3[j];
            for i in 0..H2 {
                sum += row[i] * h2[i];
            }
            out[j] = sum.tanh();
        }
        out
    }

    pub fn load<P: AsRef<Path>>(path: P) -> io::Result<Self> {
        let bytes = fs::read(path)?;
        let brain: Self = serde_json::from_slice(&bytes)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        if brain.weights.len() != PARAM_COUNT {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "brain weight count mismatch: got {}, expected {PARAM_COUNT} (retrain with --fresh)",
                    brain.weights.len()
                ),
            ));
        }
        Ok(brain)
    }

    pub fn save<P: AsRef<Path>>(&self, path: P) -> io::Result<()> {
        let path = path.as_ref();
        let tmp = path.with_extension("json.tmp");
        let bytes = serde_json::to_vec(self)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        fs::write(&tmp, bytes)?;
        fs::rename(tmp, path)
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct DemoSample {
    pub obs: Vec<f32>,
    pub act: [f32; ACT_DIM],
}

#[derive(Serialize, Deserialize)]
pub struct DemoRun {
    pub seed: u32,
    pub ticks: u32,
    pub depth: f32,
    pub avg_drop_mps: f32,
    pub samples: Vec<DemoSample>,
}

fn wrap_angle(mut a: f32) -> f32 {
    while a > std::f32::consts::PI {
        a -= std::f32::consts::TAU;
    }
    while a < -std::f32::consts::PI {
        a += std::f32::consts::TAU;
    }
    a
}

/// Lightweight 40 Hz human demonstration recorder for Survival mode.
/// Press F9 while playing Survival to record your fast lines into `demos.jsonl`.
#[derive(Default)]
pub struct DemoRecorder {
    pub active: bool,
    pub samples: Vec<DemoSample>,
    deck_idx: usize,
    sub_tick: u32,
    last_yaw: f32,
    yaw_accum: f32,
    has_yaw: bool,
    jump_seen: bool,
    slide_seen: bool,
    pending_obs: Option<Vec<f32>>,
}

impl DemoRecorder {
    pub fn reset_run(&mut self) {
        self.samples.clear();
        self.deck_idx = 0;
        self.sub_tick = 0;
        self.yaw_accum = 0.;
        self.has_yaw = false;
        self.jump_seen = false;
        self.slide_seen = false;
        self.pending_obs = None;
    }

    pub fn on_trim(&mut self, removed: usize) {
        self.deck_idx = self.deck_idx.saturating_sub(removed);
    }

    pub fn record_step(&mut self, c: &Course, r: &Run, input: Input) {
        if !self.active || !c.survival || r.finished || r.ticks == 0 {
            return;
        }
        // Keep deck_idx tracking the player using the same rule as BotState.
        if let Some(g) = r.ground
            && g < c.decks.len()
            && c.decks[g].depth <= 2.
            && g >= self.deck_idx
        {
            self.deck_idx = g;
        } else {
            let cutoff = c.erase_y(r.ticks as f32 * DT);
            while self.deck_idx < c.decks.len() {
                let d = c.decks[self.deck_idx];
                if d.depth > 2. || deck_anchor_y(d) > cutoff {
                    self.deck_idx += 1;
                    continue;
                }
                let (_, lz) = d.local(r.pos);
                let prog = if deck_travel_sign(c, self.deck_idx) > 0. {
                    lz
                } else {
                    d.length - lz
                };
                if prog > d.length + 1.8 && r.pos.y <= d.height(lz.clamp(0., d.length)) + 4.5 {
                    self.deck_idx += 1;
                    continue;
                }
                break;
            }
        }

        if !self.has_yaw {
            self.last_yaw = r.yaw;
            self.has_yaw = true;
        }
        self.yaw_accum += wrap_angle(r.yaw - self.last_yaw);
        self.last_yaw = r.yaw;
        self.jump_seen |= input.jump || input.held;
        self.slide_seen |= input.pressed || input.slide;

        if self.pending_obs.is_none() {
            self.pending_obs = Some(observe(c, r, self.deck_idx).to_vec());
        }
        self.sub_tick += 1;
        if self.sub_tick >= DECISION_SKIP {
            if let Some(obs) = self.pending_obs.take() {
                let yaw_rate = self.yaw_accum / (DT * DECISION_SKIP as f32);
                let act = [
                    (yaw_rate / 4.5).clamp(-1., 1.),
                    (r.pitch / 1.1).clamp(-1., 1.),
                    input.movement.x.clamp(-1., 1.),
                    input.movement.y.clamp(-1., 1.),
                    if self.jump_seen { 0.85 } else { -0.85 },
                    if self.slide_seen { 0.88 } else { -0.88 },
                ];
                self.samples.push(DemoSample { obs, act });
            }
            self.sub_tick = 0;
            self.yaw_accum = 0.;
            self.jump_seen = false;
            self.slide_seen = false;
        }
    }

    pub fn flush_jsonl<P: AsRef<Path>>(
        &mut self,
        path: P,
        seed: u32,
        ticks: u32,
        depth: f32,
    ) -> io::Result<Option<usize>> {
        if self.samples.len() < 60 {
            self.reset_run();
            return Ok(None);
        }
        let secs = (ticks as f32 * DT).max(0.5);
        let run = DemoRun {
            seed,
            ticks,
            depth,
            avg_drop_mps: depth / secs,
            samples: std::mem::take(&mut self.samples),
        };
        let count = run.samples.len();
        let line = serde_json::to_string(&run)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        use io::Write;
        let mut file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        writeln!(file, "{line}")?;
        self.reset_run();
        Ok(Some(count))
    }
}

#[derive(Clone, Copy)]
pub struct Rng(pub u64);

impl Rng {
    #[inline]
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        self.0
    }

    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        (self.next_u64() >> 32) as u32
    }

    #[inline]
    pub fn next_u01(&mut self) -> f32 {
        (((self.next_u64() >> 40) as u32) + 1) as f32 / ((1u32 << 24) as f32 + 1.)
    }

    #[inline]
    pub fn next_normal(&mut self) -> f32 {
        let u1 = self.next_u01();
        let u2 = self.next_u01();
        (-2. * u1.ln()).sqrt() * (std::f32::consts::TAU * u2).cos()
    }
}

#[derive(Default)]
pub struct BotState {
    pub deck_idx: usize,
    sub_tick: u32,
    yaw_rate: f32,
    pitch_target: f32,
    movement: Vec2,
    jump_held: bool,
    slide_held: bool,
    prev_jump: bool,
    prev_slide: bool,
}

impl BotState {
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    pub fn on_trim(&mut self, removed: usize) {
        self.deck_idx = self.deck_idx.saturating_sub(removed);
    }

    pub fn next_input(&mut self, brain: &Brain, c: &Course, r: &mut Run) -> Input {
        self.advance_deck_idx(c, r);

        let mut jump_edge = false;
        let mut slide_edge = false;
        if self.sub_tick == 0 {
            let obs = observe(c, r, self.deck_idx);
            let act = brain.forward(&obs);
            self.yaw_rate = act[0] * 4.5;
            self.pitch_target = act[1] * 1.1;
            self.movement = vec2(act[2], act[3]);
            let want_jump = act[4] > 0.;
            let want_slide = act[5] > 0.;
            jump_edge = want_jump && !self.prev_jump;
            slide_edge = want_slide && !self.prev_slide;
            self.prev_jump = want_jump;
            self.prev_slide = want_slide;
            self.jump_held = want_jump;
            self.slide_held = want_slide;
        }
        self.sub_tick = (self.sub_tick + 1) % DECISION_SKIP;

        r.yaw += self.yaw_rate * DT;
        let pitch_goal = if r.wall_glide {
            self.pitch_target
        } else {
            -0.12
        };
        r.pitch = (r.pitch + (pitch_goal - r.pitch) * (8. * DT)).clamp(-1.48, 1.48);

        Input {
            movement: self.movement,
            jump: jump_edge,
            held: self.jump_held,
            slide: self.slide_held,
            pressed: slide_edge,
        }
    }

    fn advance_deck_idx(&mut self, c: &Course, r: &Run) {
        if let Some(g) = r.ground
            && g < c.decks.len()
            && c.decks[g].depth <= 2.
            && g >= self.deck_idx
        {
            self.deck_idx = g;
            return;
        }
        let cutoff = c.survival.then(|| c.erase_y(r.ticks as f32 * DT));
        while self.deck_idx < c.decks.len() {
            let d = c.decks[self.deck_idx];
            if d.depth > 2. || cutoff.is_some_and(|y| deck_anchor_y(d) > y) {
                self.deck_idx += 1;
                continue;
            }
            let (_, lz) = d.local(r.pos);
            let sign = deck_travel_sign(c, self.deck_idx);
            let progress = if sign > 0. { lz } else { d.length - lz };
            if progress > d.length + 1.8 && r.pos.y <= d.height(lz.clamp(0., d.length)) + 4.5 {
                self.deck_idx += 1;
                continue;
            }
            break;
        }
    }
}

fn next_rideable_after(c: &Course, idx: usize) -> Option<usize> {
    c.decks
        .iter()
        .enumerate()
        .skip(idx + 1)
        .find(|(_, d)| d.depth <= 2.)
        .map(|(i, _)| i)
}

fn deck_travel_sign(c: &Course, idx: usize) -> f32 {
    let d = c.decks[idx];
    let center = d.point(0., d.length * 0.5);
    let delta = if let Some(next) = next_rideable_after(c, idx) {
        let nd = c.decks[next];
        nd.point(0., nd.length * 0.5) - center
    } else {
        return 1.;
    };
    if delta.dot(d.dir) >= 0. { 1. } else { -1. }
}

/// Find the closest rideable deck underneath (or containing) `r.pos`.
pub fn deck_under(c: &Course, r: &Run, cur_idx: usize, cutoff: Option<f32>) -> Option<(Deck, f32)> {
    let end = (cur_idx + 8).min(c.decks.len());
    let mut best: Option<(Deck, f32, f32)> = None;
    for d in &c.decks[cur_idx..end] {
        if d.depth > 2. || cutoff.is_some_and(|y| deck_anchor_y(*d) > y) {
            continue;
        }
        let (x, z) = d.local(r.pos);
        if !d.contains(x, z) {
            continue;
        }
        let sy = d.height(z);
        let h = r.pos.y - sy;
        if h >= -0.5 {
            if best.is_none_or(|b| h < b.2) {
                best = Some((*d, sy, h));
            }
        }
    }
    best.map(|(d, sy, _)| (d, sy))
}

pub fn time_to_land(height: f32, vy: f32) -> f32 {
    if height <= 0. {
        return 0.;
    }
    let disc = (vy * vy + 50. * height).max(0.).sqrt();
    ((vy + disc) / 25.).max(0.)
}

pub fn observe(c: &Course, r: &Run, cur_idx: usize) -> [f32; OBS_DIM] {
    let mut obs = [0f32; OBS_DIM];
    let f = forward(r.yaw);
    let right = f.cross(Vec3::Y);
    let t = r.ticks as f32 * DT;
    let cutoff = c.survival.then(|| c.erase_y(t));
    let ref_y = r
        .ground
        .and_then(|idx| c.decks.get(idx))
        .map_or(r.pos.y, |d| deck_anchor_y(*d));
    let eta = if c.survival {
        (c.erase_eta(t, ref_y) / 10.).clamp(0., 2.)
    } else {
        1.
    };

    obs[0] = (r.velocity.dot(f) / 30.).clamp(-2., 2.);
    obs[1] = (r.velocity.dot(right) / 30.).clamp(-2., 2.);
    obs[2] = (r.velocity.y / 30.).clamp(-2., 2.);
    obs[3] = (r.pitch / 1.48).clamp(-1., 1.);
    obs[4] = if r.ground.is_some() { 1. } else { 0. };
    obs[5] = if r.wall_glide { 1. } else { 0. };
    obs[6] = r.wall_normal.dot(f);
    obs[7] = r.wall_normal.dot(right);
    obs[8] = eta;
    obs[9] = (r.velocity.length() / 35.).clamp(0., 2.);

    // Landing-timing and ramp-alignment sensors directly under the rider.
    if let Some((ud, sy)) = deck_under(c, r, cur_idx, cutoff) {
        let h = (r.pos.y - sy).max(0.);
        let tl = time_to_land(h, r.velocity.y);
        obs[10] = (h / 10.).clamp(0., 2.);
        obs[11] = if r.ground.is_some() {
            0.
        } else {
            (1. - tl / 0.5).clamp(0., 1.)
        };
        obs[12] = ud.grade.clamp(0., 1.);
        obs[13] = if ud.grade > 0. { r.align(ud) } else { 0. };
    } else {
        obs[10] = 2.;
    }

    let mut slot = 0usize;
    let mut scan = cur_idx;
    let mut first_deck: Option<(usize, Deck, f32)> = None;
    let mut second_deck: Option<(usize, Deck, f32)> = None;
    while slot < 3 && scan < c.decks.len() {
        let d = c.decks[scan];
        if d.depth <= 2. && !cutoff.is_some_and(|y| deck_anchor_y(d) > y) {
            let sign = deck_travel_sign(c, scan);
            let exit = if sign > 0. {
                d.point(0., d.length)
            } else {
                d.point(0., 0.)
            };
            let rel = exit - r.pos;
            let travel_dir = d.dir * sign;
            let base = 14 + slot * 6;
            obs[base] = (rel.dot(f) / 25.).clamp(-2., 2.);
            obs[base + 1] = (rel.dot(right) / 25.).clamp(-2., 2.);
            obs[base + 2] = (rel.y / 25.).clamp(-2., 2.);
            obs[base + 3] = travel_dir.dot(f);
            obs[base + 4] = travel_dir.dot(right);
            obs[base + 5] = d.grade.clamp(0., 1.);
            if slot == 0 {
                first_deck = Some((scan, d, sign));
            } else if slot == 1 {
                second_deck = Some((scan, d, sign));
            }
            slot += 1;
        }
        scan += 1;
    }

    let end = (cur_idx + 6).min(c.decks.len());
    for i in cur_idx..end {
        let d = c.decks[i];
        if d.depth >= 15. && !cutoff.is_some_and(|y| deck_anchor_y(d) > y) {
            let rel = d.point(0., 0.) - r.pos;
            obs[32] = 1.;
            obs[33] = (rel.dot(f) / 30.).clamp(-2., 2.);
            obs[34] = (rel.dot(right) / 20.).clamp(-2., 2.);
            if let Some((_, pad, _)) = first_deck {
                obs[42] = if (d.origin - pad.origin).dot(d.across()) >= 0. {
                    1. // left wall (+across)
                } else {
                    -1. // right wall (-across)
                };
            }
            if let Some(b) = c.bends.iter().find(|b| {
                !cutoff.is_some_and(|y| b.center.y > y)
                    && (b.center.y - r.pos.y).abs() < 30.
                    && b.center.distance(r.pos) < 80.
            }) {
                obs[35] = if b.flip { -1. } else { 1. };
            }
            break;
        }
    }

    // Extra spatial awareness: deck width, lateral offset, lip distance, and next-deck entry.
    if let Some((_, d, sign)) = first_deck {
        let (lx, lz) = d.local(r.pos);
        let prog = if sign > 0. { lz } else { d.length - lz };
        obs[36] = (d.width / 15.).clamp(0., 2.);
        obs[37] = (lx * sign / (d.width * 0.5).max(0.5)).clamp(-2., 2.);
        obs[38] = ((d.length - prog) / 25.).clamp(-1., 2.);
    }
    if let Some((_, nd, nsign)) = second_deck {
        let entry = if nsign > 0. {
            nd.point(0., 0.)
        } else {
            nd.point(0., nd.length)
        };
        let rel = entry - r.pos;
        obs[39] = (nd.width / 15.).clamp(0., 2.);
        obs[40] = (rel.dot(f) / 25.).clamp(-2., 2.);
        obs[41] = (rel.dot(right) / 25.).clamp(-2., 2.);
        obs[43] = (rel.y / 15.).clamp(-2., 2.);
        // Immediate step-up lip height and horizontal gap from current deck exit.
        if let Some((_, d, sign)) = first_deck {
            let exit = if sign > 0. {
                d.point(0., d.length)
            } else {
                d.point(0., 0.)
            };
            let gap = entry - exit;
            obs[44] = (gap.y / 10.).clamp(-2., 2.);
            obs[45] = (gap.x.hypot(gap.z) / 15.).clamp(0., 2.);
        }
    }

    // Long-range sky-skipping sensors:
    // 1. Next steep blue ramp within 24 decks ahead (so high-flying runs see landing chutes).
    let lr_end = (cur_idx + 24).min(c.decks.len());
    for i in cur_idx..lr_end {
        let d = c.decks[i];
        if d.grade > 0.25 && !cutoff.is_some_and(|y| deck_anchor_y(d) > y) {
            let rel = d.point(0., 0.) - r.pos;
            if rel.dot(f) > -2. {
                obs[46] = (rel.dot(f) / 60.).clamp(-2., 2.);
                obs[47] = (rel.dot(right) / 40.).clamp(-2., 2.);
                obs[48] = (rel.y / 40.).clamp(-2., 2.);
                break;
            }
        }
    }
    // 2. Nearest active 180-degree hairpin bend ahead within 220m (so soaring runs never get surprised).
    let mut best_bend: Option<(f32, &Bend)> = None;
    for b in &c.bends {
        if cutoff.is_some_and(|y| b.center.y > y) {
            continue;
        }
        let d = b.center.distance(r.pos);
        if d < 220. && best_bend.is_none_or(|x| d < x.0) {
            best_bend = Some((d, b));
        }
    }
    if let Some((_, b)) = best_bend {
        let rel = b.center - r.pos;
        obs[49] = (rel.dot(f) / 80.).clamp(-2., 2.);
        obs[50] = (rel.dot(right) / 80.).clamp(-2., 2.);
        obs[51] = if b.flip { -1. } else { 1. };
    }

    obs
}

#[test]
fn brain_forward_is_finite_and_bounded() {
    let b = Brain::new_initial(123);
    let c = Course::new(SURVIVE, 0);
    let r = Run::start();
    let obs = observe(&c, &r, 0);
    let out = b.forward(&obs);
    for v in out {
        assert!(v.is_finite() && (-1.0..=1.0).contains(&v));
    }
    assert_eq!(b.weights.len(), PARAM_COUNT);
    assert!(time_to_land(1.0, 0.0) > 0.27 && time_to_land(1.0, 0.0) < 0.30);
    assert!(time_to_land(1.0, -10.0) < 0.14);
}
