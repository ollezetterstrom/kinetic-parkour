use kinetic::{
    ai::{
        ACT_DIM, BotState, Brain, DemoRun, H1, H2, OBS_DIM, PARAM_COUNT, Rng, deck_under, observe,
        time_to_land,
    },
    course::{Course, SURVIVE, deck_anchor_y, forward},
    game::{Cue, DT, Input, Run},
};
use macroquad::prelude::{Vec3, vec2, vec3};
use std::{
    env, fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

struct Config {
    minutes: f64,
    dagger_iters: usize,
    pop: usize,
    seeds: usize,
    threads: usize,
    out: PathBuf,
    demos: Option<PathBuf>,
    fresh: bool,
    speed_mode: bool,
    hyper_speed: bool,
    ludicrous: bool,
    sky_mode: bool,
    upgrade_from: Option<PathBuf>,
    teacher_only: bool,
    audit: bool,
}

impl Config {
    fn from_args() -> Self {
        let mut cfg = Self {
            minutes: 10.,
            dagger_iters: 18,
            pop: 256,
            seeds: 6,
            threads: thread::available_parallelism().map_or(4, |n| n.get()),
            out: PathBuf::from("brain.json"),
            demos: None,
            fresh: false,
            speed_mode: false,
            hyper_speed: false,
            ludicrous: false,
            sky_mode: false,
            upgrade_from: None,
            teacher_only: false,
            audit: false,
        };
        let mut args = env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--minutes" => cfg.minutes = args.next().unwrap().parse().unwrap(),
                "--dagger-iters" => cfg.dagger_iters = args.next().unwrap().parse().unwrap(),
                "--pop" => {
                    let p = args.next().unwrap().parse::<usize>().unwrap().max(16);
                    cfg.pop = if p % 2 == 0 { p } else { p + 1 };
                }
                "--seeds" => cfg.seeds = args.next().unwrap().parse::<usize>().unwrap().max(1),
                "--threads" => cfg.threads = args.next().unwrap().parse::<usize>().unwrap().max(1),
                "--out" => cfg.out = PathBuf::from(args.next().unwrap()),
                "--demos" => cfg.demos = Some(PathBuf::from(args.next().unwrap())),
                "--upgrade-from" => cfg.upgrade_from = Some(PathBuf::from(args.next().unwrap())),
                "--fresh" => cfg.fresh = true,
                "--speed-mode" => cfg.speed_mode = true,
                "--hyper-speed" => {
                    cfg.speed_mode = true;
                    cfg.hyper_speed = true;
                }
                "--ludicrous" => {
                    cfg.speed_mode = true;
                    cfg.hyper_speed = true;
                    cfg.ludicrous = true;
                }
                "--sky-mode" => {
                    cfg.speed_mode = true;
                    cfg.hyper_speed = true;
                    cfg.ludicrous = true;
                    cfg.sky_mode = true;
                }
                "--teacher-only" => cfg.teacher_only = true,
                "--audit" => cfg.audit = true,
                _ => eprintln!("Ignoring unknown flag: {arg}"),
            }
        }
        cfg
    }
}

/// Net2Net zero-column input expansion: upgrades a trained 44->64->48->6 brain
/// into the new 52->64->48->6 architecture with BIT-FOR-BIT identical tick-0 behavior.
fn upgrade_brain_44_to_52(path: &PathBuf) -> Brain {
    let text = fs::read_to_string(path).expect("failed to read --upgrade-from brain");
    let old: Brain = serde_json::from_str(&text).expect("invalid --upgrade-from json");
    let old_obs = 44usize;
    let expected = old_obs * H1 + H1 + H1 * H2 + H2 + H2 * ACT_DIM + ACT_DIM;
    assert_eq!(
        old.weights.len(),
        expected,
        "expected {expected} weights in 44-dim brain, got {}",
        old.weights.len()
    );
    let mut w = Vec::with_capacity(PARAM_COUNT);
    for j in 0..H1 {
        let row = &old.weights[j * old_obs..(j + 1) * old_obs];
        w.extend_from_slice(row);
        w.extend(std::iter::repeat_n(0.0f32, OBS_DIM - old_obs));
    }
    w.extend_from_slice(&old.weights[old_obs * H1..]);
    assert_eq!(w.len(), PARAM_COUNT);
    println!(
        "[UPGRADE] Net2Net expanded {} ({} -> {} params, zero-loss transfer)",
        path.display(),
        old.weights.len(),
        w.len()
    );
    Brain { weights: w }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DeathCause {
    Alive,
    Erased,
    Void,
    Stall,
}

#[derive(Clone, Copy)]
struct EvalResult {
    score: f32,
    depth: f32,
    seconds: f32,
    hspeed: f32,
    perfects: f32,
    vaults: f32,
    glides: f32,
    ticks: u64,
    erased: usize,
    voids: usize,
    stalls: usize,
}

fn eval_seed(
    brain: &Brain,
    seed: u32,
    max_ticks: u32,
    speed_mode: bool,
    hyper_speed: bool,
    ludicrous: bool,
    sky_mode: bool,
) -> EvalResult {
    let mut c = Course::new(SURVIVE, seed);
    let mut r = Run::start();
    let mut bot = BotState::default();
    let mut best_depth = 0f32;
    let mut best_idx = 0usize;
    let mut stall_ticks = 0u32;
    let mut glide_ticks = 0u32;
    let mut perfects = 0u32;
    let mut vaults = 0u32;
    let mut hspeed_sum = 0f32;
    let mut prev_hs = 0f32;
    let mut bonks = 0u32;
    let mut sky_ticks = 0u32;
    let mut sky_fast_ticks = 0u32;
    let mut white_gnd_ticks = 0u32;
    let mut over45 = 0u32;
    let mut over55 = 0u32;
    let mut over65 = 0u32;
    let mut air_sync_sum = 0f32;
    let mut s_ground = 0u32;
    let mut s_slow_air = 0u32;
    let mut s_flat_air = 0u32;
    let mut white_noslide = 0u32;
    let mut white_slow = 0u32;
    let mut cause = DeathCause::Alive;
    let stall_limit = if ludicrous {
        190
    } else if speed_mode {
        210
    } else {
        320
    };

    for _ in 0..max_ticks {
        let input = bot.next_input(brain, &c, &mut r);
        r.step(&c, input);
        let hs = r.velocity.x.hypot(r.velocity.z);
        if r.ticks > 10 && hs < prev_hs - 10.0 {
            bonks += 1;
        }
        prev_hs = hs;
        hspeed_sum += hs;
        if hs > 45. {
            over45 += 1;
        }
        if hs > 55. {
            over55 += 1;
        }
        if hs > 65. {
            over65 += 1;
        }
        air_sync_sum += r.air_sync;
        if hyper_speed {
            let holding_s = input.movement.y < -0.2;
            if let Some(g) = r.ground {
                if holding_s {
                    s_ground += 1;
                }
                if c.decks.get(g).is_some_and(|d| d.grade == 0.) {
                    white_gnd_ticks += 1;
                    if !input.slide && hs > 11. {
                        white_noslide += 1;
                    }
                    if hs < if ludicrous { 50. } else { 35. } {
                        white_slow += 1;
                    }
                }
            } else {
                if hs > 42. {
                    sky_ticks += 1;
                }
                if hs > 52. {
                    sky_fast_ticks += 1;
                }
                if holding_s {
                    if hs < 38. {
                        s_slow_air += 1;
                    }
                    if ludicrous {
                        let cutoff = c.erase_y(r.ticks as f32 * DT);
                        let over_ramp = deck_under(&c, &r, bot.deck_idx, Some(cutoff))
                            .is_some_and(|(d, _)| d.grade > 0.);
                        let near_bend = sky_mode
                            && c.bends.iter().any(|b| {
                                b.center.y <= cutoff && b.center.distance(r.pos) < 85.
                            });
                        if !over_ramp && !near_bend {
                            s_flat_air += 1;
                        }
                    }
                }
            }
        }
        for cue in r.cues.drain(..) {
            match cue {
                Cue::Perfect => perfects += 1,
                Cue::Vault => vaults += 1,
                _ => {}
            }
        }
        if r.wall_glide {
            glide_ticks += 1;
        }
        if r.finished {
            cause = if r.caught {
                DeathCause::Erased
            } else {
                DeathCause::Void
            };
            break;
        }
        let cutoff = c.erase_y(r.ticks as f32 * DT);
        let removed = c.trim_survival(cutoff);
        if removed > 0 {
            if let Some(g) = r.ground {
                r.ground = (g >= removed).then_some(g - removed);
            }
            bot.on_trim(removed);
            best_idx = best_idx.saturating_sub(removed);
        }
        c.extend_survival(r.track_depth);

        let depth = (-r.track_depth).max(0.);
        if depth > best_depth + 1.2 || bot.deck_idx > best_idx {
            best_depth = best_depth.max(depth);
            best_idx = best_idx.max(bot.deck_idx);
            stall_ticks = 0;
        } else {
            stall_ticks += 1;
            if stall_ticks > stall_limit {
                cause = DeathCause::Stall;
                break;
            }
        }
    }

    let depth = (-r.track_depth).max(0.);
    let ticks_f = r.ticks.max(1) as f32;
    let seconds = (r.ticks as f32 * DT).max(0.5);
    let avg_drop_mps = depth / seconds;
    let avg_hspeed = hspeed_sum / ticks_f;
    let score = if sky_mode {
        // Sky-skipping mode: soar fast OVER white blocks instead of hugging them,
        // stop lip bonks, drop ground-farming perfects, and dive cleanly into ramps/180 bends.
        let gate = (depth / 180.).clamp(0., 1.);
        let over45_frac = over45 as f32 / ticks_f;
        let over55_frac = over55 as f32 / ticks_f;
        let over65_frac = over65 as f32 / ticks_f;
        depth * 1.9
            + avg_hspeed * 42.0 * gate
            + over45_frac * 450.0 * gate
            + over55_frac * 650.0 * gate
            + over65_frac * 700.0 * gate
            + avg_drop_mps * 42.0 * gate
            + air_sync_sum * 1.2 * gate
            + r.peak.min(105.) * 4.0 * gate
            + vaults as f32 * 16.0 * gate
            + glide_ticks as f32 * 0.05 * gate
            + (sky_ticks as f32 * 0.12 + sky_fast_ticks as f32 * 0.10) * gate
            - bonks as f32 * 22.0
            - (s_ground as f32 * 0.60 + s_slow_air as f32 * 0.14 + s_flat_air as f32 * 0.18) * gate
            - (white_gnd_ticks as f32 * 0.10 + white_noslide as f32 * 0.45 + white_slow as f32 * 0.06) * gate
            - match cause {
                DeathCause::Alive => 0.,
                DeathCause::Erased => 30.,
                DeathCause::Void => 18.,
                DeathCause::Stall => 70.,
            }
    } else if ludicrous {
        // Ludicrous horizontal speed mode: MASSIVE rewards for >45/>55/>65 m/s,
        // air-strafe sync, and vaults; harshly kills ground S-braking, flat-tile
        // S-diving, and white-tile speed bleed while keeping hairpins & depth solid.
        let gate = (depth / 160.).clamp(0., 1.);
        let over45_frac = over45 as f32 / ticks_f;
        let over55_frac = over55 as f32 / ticks_f;
        let over65_frac = over65 as f32 / ticks_f;
        depth * 1.8
            + best_idx as f32 * 2.2
            + avg_hspeed * 45.0 * gate
            + over45_frac * 550.0 * gate
            + over55_frac * 650.0 * gate
            + over65_frac * 600.0 * gate
            + avg_drop_mps * 24.0 * gate
            + air_sync_sum * 1.2 * gate
            + r.peak.min(100.) * 4.5 * gate
            + (perfects as f32).min(18.) * 3.0 * gate
            + vaults as f32 * 16.0 * gate
            + glide_ticks as f32 * 0.05 * gate
            - (s_ground as f32 * 0.55 + s_slow_air as f32 * 0.14 + s_flat_air as f32 * 0.18) * gate
            - (white_noslide as f32 * 0.45 + white_slow as f32 * 0.08) * gate
            - match cause {
                DeathCause::Alive => 0.,
                DeathCause::Erased => 30.,
                DeathCause::Void => 18.,
                DeathCause::Stall => 70.,
            }
    } else if hyper_speed {
        // Hyper-speed mode: optimize TRUE horizontal kinetic speed (>45/>55 m/s),
        // air-strafe sync, and vaults while killing S-braking and white-tile bleed.
        let gate = (depth / 140.).clamp(0., 1.);
        let over45_frac = over45 as f32 / ticks_f;
        let over55_frac = over55 as f32 / ticks_f;
        depth * 2.0
            + best_idx as f32 * 2.5
            + avg_hspeed * 20.0 * gate
            + over45_frac * 340.0 * gate
            + over55_frac * 240.0 * gate
            + avg_drop_mps * 26.0 * gate
            + air_sync_sum * 0.45 * gate
            + r.peak.min(85.) * 2.0 * gate
            + (perfects as f32).min(18.) * 4.0 * gate
            + vaults as f32 * 14.0 * gate
            + glide_ticks as f32 * 0.04 * gate
            - (s_ground as f32 * 0.12 + s_slow_air as f32 * 0.04) * gate
            - (white_noslide as f32 * 0.14 + white_slow as f32 * 0.03) * gate
            - match cause {
                DeathCause::Alive => 0.,
                DeathCause::Erased => 30.,
                DeathCause::Void => 18.,
                DeathCause::Stall => 65.,
            }
    } else if speed_mode {
        // Speed & bravery mode: push vertical drop speed, horizontal momentum,
        // and slide vaults hard while keeping deep survival rewarded and
        // punishing stalling / getting caught harder than bold void risks.
        let gate = (depth / 120.).clamp(0., 1.);
        depth * 2.2
            + best_idx as f32 * 3.0
            + avg_drop_mps * 55.0 * gate
            + avg_hspeed * 8.0 * gate
            + r.peak.min(75.) * 1.5 * gate
            + (perfects as f32).min(18.) * 5.0 * gate
            + vaults as f32 * 12.0 * gate
            + glide_ticks as f32 * 0.04 * gate
            - match cause {
                DeathCause::Alive => 0.,
                DeathCause::Erased => 28.,
                DeathCause::Void => 18.,
                DeathCause::Stall => 60.,
            }
    } else {
        // Truthful depth-first fitness: going deeper and surviving ALWAYS dominates.
        let progress_gate = (depth / 120.).clamp(0., 1.);
        depth * 3.0
            + best_idx as f32 * 4.0
            + avg_drop_mps * 14.0 * progress_gate
            + perfects as f32 * 8.0 * progress_gate
            + vaults as f32 * 6.0 * progress_gate
            + glide_ticks as f32 * 0.03 * progress_gate
            - match cause {
                DeathCause::Alive => 0.,
                DeathCause::Erased => 10.,
                DeathCause::Void => 18.,
                DeathCause::Stall => 24.,
            }
    };
    EvalResult {
        score,
        depth,
        seconds,
        hspeed: avg_hspeed,
        perfects: perfects as f32,
        vaults: vaults as f32,
        glides: glide_ticks as f32,
        ticks: r.ticks as u64,
        erased: usize::from(cause == DeathCause::Erased),
        voids: usize::from(cause == DeathCause::Void),
        stalls: usize::from(cause == DeathCause::Stall),
    }
}

fn eval_batch(
    brain: &Brain,
    seeds: &[u32],
    max_ticks: u32,
    speed_mode: bool,
    hyper_speed: bool,
    ludicrous: bool,
    sky_mode: bool,
) -> EvalResult {
    let mut sum_score = 0f32;
    let mut sum_depth = 0f32;
    let mut sum_secs = 0f32;
    let mut sum_hs = 0f32;
    let mut sum_perf = 0f32;
    let mut sum_vault = 0f32;
    let mut sum_glide = 0f32;
    let mut sum_ticks = 0u64;
    let (mut erased, mut voids, mut stalls) = (0usize, 0usize, 0usize);
    for &seed in seeds {
        let res = eval_seed(brain, seed, max_ticks, speed_mode, hyper_speed, ludicrous, sky_mode);
        sum_score += res.score;
        sum_depth += res.depth;
        sum_secs += res.seconds;
        sum_hs += res.hspeed;
        sum_perf += res.perfects;
        sum_vault += res.vaults;
        sum_glide += res.glides;
        sum_ticks += res.ticks;
        erased += res.erased;
        voids += res.voids;
        stalls += res.stalls;
    }
    let n = seeds.len().max(1) as f32;
    EvalResult {
        score: sum_score / n,
        depth: sum_depth / n,
        seconds: sum_secs / n,
        hspeed: sum_hs / n,
        perfects: sum_perf / n,
        vaults: sum_vault / n,
        glides: sum_glide / n,
        ticks: sum_ticks,
        erased,
        voids,
        stalls,
    }
}

fn find_hairpin_seeds(count: usize) -> Vec<u32> {
    let mut out = Vec::new();
    for seed in 0..800u32 {
        let c = Course::new(SURVIVE, seed);
        if c.bends.iter().any(|b| b.center.y > -140.) {
            out.push(seed);
            if out.len() >= count {
                break;
            }
        }
    }
    if out.is_empty() {
        out.push(15);
    }
    out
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

fn next_rideable(c: &Course, from: usize) -> Option<usize> {
    c.decks
        .iter()
        .enumerate()
        .skip(from)
        .find(|(_, d)| d.depth <= 2.)
        .map(|(i, _)| i)
}

fn deck_sign(c: &Course, idx: usize) -> f32 {
    let d = c.decks[idx];
    let center = d.point(0., d.length * 0.5);
    if let Some(next) = next_rideable(c, idx + 1) {
        let nd = c.decks[next];
        if (nd.point(0., nd.length * 0.5) - center).dot(d.dir) >= 0. {
            1.
        } else {
            -1.
        }
    } else {
        1.
    }
}

fn advance_idx(c: &Course, r: &Run, cur_idx: &mut usize) {
    if let Some(g) = r.ground
        && g < c.decks.len()
        && c.decks[g].depth <= 2.
        && g >= *cur_idx
    {
        *cur_idx = g;
        return;
    }
    let cutoff = c.erase_y(r.ticks as f32 * DT);
    while *cur_idx < c.decks.len() {
        let d = c.decks[*cur_idx];
        if d.depth > 2. || deck_anchor_y(d) > cutoff {
            *cur_idx += 1;
            continue;
        }
        let (_, lz) = d.local(r.pos);
        let prog = if deck_sign(c, *cur_idx) > 0. {
            lz
        } else {
            d.length - lz
        };
        if prog > d.length + 1.8 && r.pos.y <= d.height(lz.clamp(0., d.length)) + 4.5 {
            *cur_idx += 1;
            continue;
        }
        break;
    }
}

/// Strong bidirectional parkour teacher:
/// - Handles both LEFT (+across) and RIGHT (-across) orange gliding walls.
/// - Handles both left and right 180-degree hairpins seamlessly.
/// - Recovers cleanly onto narrow platforms when pushed off-center.
/// - Releases Shift in air and re-taps just before touchdown for PERFECT LAND-SLIDE.
fn teacher_action(c: &Course, r: &Run, cur_idx: usize) -> ([f32; ACT_DIM], Input, f32, f32) {
    let t = r.ticks as f32 * DT;
    let cutoff = c.erase_y(t);
    let mut want_yaw = r.yaw;
    let mut want_pitch = -0.10f32;
    let mut move_x = 0f32;
    let mut move_y = 1f32;
    let mut want_jump = false;
    let mut want_slide = false;

    if r.wall_glide {
        let mut tangent = Vec3::Y.cross(r.wall_normal);
        let h = vec3(r.velocity.x, 0., r.velocity.z);
        if tangent.dot(h) < 0. {
            tangent = -tangent;
        }
        if tangent.length_squared() > 0.001 {
            want_yaw = tangent.x.atan2(tangent.z);
        }
        // Hold level slightly below neutral to ride clean and carry full momentum around bends.
        want_pitch = -0.06;
        want_slide = true;
    } else if let Some(cur) = next_rideable(c, cur_idx) {
        let d = c.decks[cur];
        let sign = deck_sign(c, cur);
        let (lx, lz) = d.local(r.pos);
        let progress = if sign > 0. { lz } else { d.length - lz };
        let next = next_rideable(c, cur + 1);
        let wall_between = next.and_then(|n| {
            c.decks
                .iter()
                .enumerate()
                .skip(cur + 1)
                .take(n.saturating_sub(cur + 1))
                .find(|(_, wd)| wd.depth >= 15. && deck_anchor_y(**wd) <= cutoff)
                .map(|(j, _)| j)
        });

        if let Some(wi) = wall_between {
            let wall = c.decks[wi];
            let across = wall.across();
            // Detect whether this orange wall is on the LEFT (+across) or RIGHT (-across).
            let side_sign = if (wall.origin - d.origin).dot(across) >= 0. {
                1.
            } else {
                -1.
            };
            let contact_l = -side_sign * (wall.width * 0.5 + 0.38);
            let dx = contact_l - (r.pos - wall.origin).dot(across);
            let hspeed = r.velocity.x.hypot(r.velocity.z);
            let near_end = progress > d.length - 5.0 || dx.abs() < 1.8;
            if near_end || hspeed > 9.5 {
                // Straighten onto wall heading and hug it while holding Shift to enter glide smoothly.
                want_yaw = wall.dir.x.atan2(wall.dir.z);
                let push = (side_sign * dx * 2.1).clamp(0., 1.);
                move_x = -side_sign * push;
                move_y = 1.0;
                want_slide = near_end || hspeed > 10.5 || !r.ground.is_some();
                // Also jump slightly early if we drop below the wall approach edge without speed.
                if r.ground.is_none() && r.velocity.y > 1.5 {
                    want_jump = true;
                }
            } else {
                // Approach diagonally at running speed to build speed before contact.
                let aim = across * dx + wall.dir * (dx.abs() * 1.4 + 3.0).clamp(3.0, 8.0);
                if aim.x.hypot(aim.z) > 0.05 {
                    want_yaw = aim.x.atan2(aim.z);
                }
                move_x = 0.;
                move_y = 1.0;
                want_slide = false;
            }
        } else {
            let hspeed = r.velocity.x.hypot(r.velocity.z);
            let on_cur = r.ground == Some(cur);
            let on_ramp = d.grade > 0.;

            // Target lateral offset: center on ramps, pre-align toward next platform on flat pads.
            let mut aim_x = 0.;
            if !on_ramp
                && on_cur
                && let Some(ni) = next
            {
                let nd = c.decks[ni];
                let nc = nd.point(0., nd.length * 0.5);
                let dx = (nc - d.origin).dot(d.across());
                let lim = (d.width * 0.5 - 0.9).max(0.);
                aim_x = dx.clamp(-lim, lim);
            }

            // If we are off-center or airborne, steer aggressively back inside the target deck.
            let half_w = d.width * 0.5;
            let off_edge = lx.abs() > half_w - 0.9;
            let look = if on_ramp {
                10.
            } else if off_edge {
                3.5
            } else {
                6.
            };
            let ahead = if sign > 0. {
                (lz + look).clamp(0., d.length)
            } else {
                (lz - look).clamp(0., d.length)
            };

            let aim_target = if !on_cur && r.ground.is_none() && progress > d.length - 0.4 {
                if let Some(ni) = next {
                    let nd = c.decks[ni];
                    let nsign = deck_sign(c, ni);
                    let entry_z = if nsign > 0. {
                        (nd.length * 0.35).min(6.)
                    } else {
                        (nd.length * 0.65).max(nd.length - 6.)
                    };
                    nd.point(0., entry_z)
                } else {
                    d.point(aim_x, ahead)
                }
            } else {
                d.point(aim_x, ahead)
            };

            let aim = aim_target - r.pos;
            if aim.x.hypot(aim.z) > 0.08 {
                want_yaw = aim.x.atan2(aim.z);
            }

            // Keep velocity aligned with aim line during fast slides / air recovery.
            let f = forward(want_yaw);
            if hspeed > 2.5 {
                let lat_err = (f.z * r.velocity.x - f.x * r.velocity.z) / hspeed;
                move_x = (lat_err * 1.75).clamp(-0.92, 0.92);
            }

            // Check upcoming transition so we don't blindly blast sideways off tight flat pads.
            let mut braking = false;
            if on_cur
                && !on_ramp
                && let Some(ni) = next
            {
                let nd = c.decks[ni];
                let nsign = deck_sign(c, ni);
                let exit = if sign > 0. {
                    d.point(0., d.length)
                } else {
                    d.point(0., 0.)
                };
                let entry = if nsign > 0. {
                    nd.point(0., 0.)
                } else {
                    nd.point(0., nd.length)
                };
                let gap = entry - exit;
                let hgap = gap.x.hypot(gap.z);
                let remaining = (d.length - progress).max(0.);
                let cap = if gap.y < -1.0 && hgap > 1.0 {
                    20.
                } else if gap.y > 0.5 {
                    22.
                } else {
                    26.
                };
                let stop_dist = if hspeed > cap {
                    (hspeed * hspeed - cap * cap) / 145. + 0.8
                } else {
                    0.
                };
                let lateral = r.velocity.dot(d.across()).abs();
                let side_time = remaining / hspeed.max(1.);
                let slide_off_side = lateral * side_time > (d.width * 0.5 - lx.abs() - 0.6);
                if hspeed > cap + 0.6
                    && (remaining <= stop_dist || slide_off_side)
                    && remaining > 1.25
                {
                    braking = true;
                    move_y = -1.0;
                    move_x = 0.;
                    want_slide = false;
                    want_yaw = r.velocity.x.atan2(r.velocity.z);
                }
            }

            if !braking {
                if on_cur && on_ramp {
                    want_slide = true;
                } else if on_cur && hspeed > 10.6 {
                    want_slide = true;
                } else if r.ground.is_none() {
                    // Release Shift high in air so touchdown fires a fresh PERFECT LAND-SLIDE edge.
                    if let Some((ud, sy)) = deck_under(c, r, cur_idx, Some(cutoff)) {
                        let h = (r.pos.y - sy).max(0.);
                        let tl = time_to_land(h, r.velocity.y);
                        if ud.grade > 0. && tl <= 0.13 {
                            want_slide = true;
                        } else if ud.grade == 0. && hspeed > 12.0 && tl <= 0.11 {
                            want_slide = true;
                        } else {
                            want_slide = false;
                        }
                    }
                    // Hold Jump while rising ONLY for level/upward gaps, never when dropping into a chute.
                    let dropping = next.is_some_and(|ni| {
                        let nd = c.decks[ni];
                        let nsign = deck_sign(c, ni);
                        let entry = if nsign > 0. {
                            nd.point(0., 0.)
                        } else {
                            nd.point(0., nd.length)
                        };
                        entry.y < r.pos.y - 1.2
                    });
                    if r.velocity.y > 1.5 && !dropping {
                        want_jump = true;
                    }
                    move_y = 1.0;
                }
            }

            if !braking && let Some(ni) = next {
                let nd = c.decks[ni];
                let nsign = deck_sign(c, ni);
                let exit = if sign > 0. {
                    d.point(0., d.length)
                } else {
                    d.point(0., 0.)
                };
                let entry = if nsign > 0. {
                    nd.point(0., 0.)
                } else {
                    nd.point(0., nd.length)
                };
                let gap = entry - exit;
                let hgap = gap.x.hypot(gap.z);
                let lead = if gap.y > 0.5 && hgap <= 1.5 {
                    2.2
                } else if hgap > 1.5 {
                    0.55
                } else {
                    0.8
                };
                if on_cur
                    && progress > d.length - lead
                    && (gap.y > 0.4 || (hgap > 1.0 && gap.y > -1.0))
                {
                    want_jump = true;
                }
            }

            if r.ground.is_some() && hspeed < 2.0 && !braking {
                move_y = 1.0;
                want_jump = true;
            }
        }
    }

    let yaw_rate = (wrap_angle(want_yaw - r.yaw) * 7.2).clamp(-4.5, 4.5);
    let act = [
        (yaw_rate / 4.5).clamp(-0.98, 0.98),
        (want_pitch / 1.1).clamp(-0.98, 0.98),
        move_x.clamp(-0.95, 0.95),
        move_y.clamp(-0.95, 0.95),
        if want_jump { 0.85 } else { -0.85 },
        if want_slide { 0.88 } else { -0.88 },
    ];
    let inp = Input {
        movement: vec2(move_x, move_y),
        jump: want_jump,
        held: want_jump,
        slide: want_slide,
        pressed: want_slide,
    };
    (act, inp, yaw_rate, want_pitch)
}

fn eval_teacher(seeds: &[u32], max_ticks: u32) -> EvalResult {
    let mut sum_depth = 0f32;
    let mut sum_secs = 0f32;
    let mut sum_perf = 0f32;
    let mut sum_glide = 0f32;
    let mut sum_ticks = 0u64;
    let (mut erased, mut voids, mut stalls) = (0usize, 0usize, 0usize);

    for &seed in seeds {
        let mut c = Course::new(SURVIVE, seed);
        let mut r = Run::start();
        let mut cur_idx = 0usize;
        let mut prev_j = false;
        let mut prev_s = false;
        let mut perfects = 0u32;
        let mut glides = 0u32;
        let mut best_depth = 0f32;
        let mut best_idx = 0usize;
        let mut stall = 0u32;
        let mut cause = DeathCause::Alive;

        for _ in 0..max_ticks {
            advance_idx(&c, &r, &mut cur_idx);
            let (act, mut inp, yaw_rate, pitch_t) = teacher_action(&c, &r, cur_idx);
            let j = act[4] > 0.;
            let s = act[5] > 0.;
            inp.jump = j && !prev_j;
            inp.pressed = s && !prev_s;
            prev_j = j;
            prev_s = s;
            r.yaw += yaw_rate * DT;
            r.pitch = (r.pitch + (pitch_t - r.pitch) * (8. * DT)).clamp(-1.48, 1.48);
            r.step(&c, inp);
            for cue in r.cues.drain(..) {
                if cue == Cue::Perfect {
                    perfects += 1;
                }
            }
            if r.wall_glide {
                glides += 1;
            }
            if r.finished {
                cause = if r.caught {
                    DeathCause::Erased
                } else {
                    DeathCause::Void
                };
                break;
            }
            let cutoff = c.erase_y(r.ticks as f32 * DT);
            let removed = c.trim_survival(cutoff);
            if removed > 0 {
                if let Some(g) = r.ground {
                    r.ground = (g >= removed).then_some(g - removed);
                }
                cur_idx = cur_idx.saturating_sub(removed);
                best_idx = best_idx.saturating_sub(removed);
            }
            c.extend_survival(r.track_depth);
            let d = (-r.track_depth).max(0.);
            if d > best_depth + 1.2 || cur_idx > best_idx {
                best_depth = best_depth.max(d);
                best_idx = best_idx.max(cur_idx);
                stall = 0;
            } else {
                stall += 1;
                if stall > 320 {
                    cause = DeathCause::Stall;
                    break;
                }
            }
        }
        sum_depth += (-r.track_depth).max(0.);
        sum_secs += (r.ticks as f32 * DT).max(0.5);
        sum_perf += perfects as f32;
        sum_glide += glides as f32;
        sum_ticks += r.ticks as u64;
        erased += usize::from(cause == DeathCause::Erased);
        voids += usize::from(cause == DeathCause::Void);
        stalls += usize::from(cause == DeathCause::Stall);
        if env::var_os("DEBUG_TEACHER").is_some() {
            let d = (-r.track_depth).max(0.);
            let cur_d = c.decks.get(cur_idx).map(|dk| (dk.grade, dk.width, dk.depth));
            let has_wall = c.decks.iter().skip(cur_idx).take(4).any(|dk| dk.depth >= 15.);
            println!(
                "  seed={seed:>3} {cause:?} depth={d:>5.1}m t={:>4.1}s spd={:>4.1} gl={glides} p={perfects} wall={has_wall} gnd={} cur={cur_d:?}",
                r.ticks as f32 * DT,
                r.velocity.length(),
                r.ground.is_some()
            );
        }
    }
    let n = seeds.len().max(1) as f32;
    EvalResult {
        score: sum_depth / n * 3.0,
        depth: sum_depth / n,
        seconds: sum_secs / n,
        hspeed: 0.,
        perfects: sum_perf / n,
        vaults: 0.,
        glides: sum_glide / n,
        ticks: sum_ticks,
        erased,
        voids,
        stalls,
    }
}

struct AdamW {
    m: Vec<f32>,
    v: Vec<f32>,
    t: f32,
}

impl AdamW {
    fn new() -> Self {
        Self {
            m: vec![0.; PARAM_COUNT],
            v: vec![0.; PARAM_COUNT],
            t: 0.,
        }
    }

    fn step_grad(&mut self, weights: &mut [f32], grad: &[f32], lr: f32, wd: f32) {
        self.t += 1.;
        let b1 = 0.9f32;
        let b2 = 0.999f32;
        let eps = 1e-8f32;
        let bc1 = 1. - b1.powf(self.t);
        let bc2 = 1. - b2.powf(self.t);
        for i in 0..PARAM_COUNT {
            let g = grad[i];
            self.m[i] = b1 * self.m[i] + (1. - b1) * g;
            self.v[i] = b2 * self.v[i] + (1. - b2) * g * g;
            let mhat = self.m[i] / bc1;
            let vhat = self.v[i] / bc2;
            let upd = mhat / (vhat.sqrt() + eps) + wd * weights[i];
            weights[i] = (weights[i] - lr * upd).clamp(-4.5, 4.5);
        }
    }
}

fn backprop_batch(
    brain: &Brain,
    batch: &[([f32; OBS_DIM], [f32; ACT_DIM])],
    grad: &mut [f32],
) {
    grad.fill(0.);
    let w1_off = 0;
    let b1_off = w1_off + OBS_DIM * H1;
    let w2_off = b1_off + H1;
    let b2_off = w2_off + H1 * H2;
    let w3_off = b2_off + H2;
    let b3_off = w3_off + H2 * ACT_DIM;
    let w = &brain.weights;

    // Prioritize crisp yaw steering, jump timing, and land-slide Shift edge.
    let action_weights = [1.6f32, 0.7, 1.2, 1.0, 2.4, 2.8];

    for (obs, target) in batch {
        let mut h1 = [0f32; H1];
        for j in 0..H1 {
            let mut sum = w[b1_off + j];
            let row = w1_off + j * OBS_DIM;
            for i in 0..OBS_DIM {
                sum += w[row + i] * obs[i];
            }
            h1[j] = sum.tanh();
        }
        let mut h2 = [0f32; H2];
        for j in 0..H2 {
            let mut sum = w[b2_off + j];
            let row = w2_off + j * H1;
            for i in 0..H1 {
                sum += w[row + i] * h1[i];
            }
            h2[j] = sum.tanh();
        }
        let mut out = [0f32; ACT_DIM];
        for j in 0..ACT_DIM {
            let mut sum = w[b3_off + j];
            let row = w3_off + j * H2;
            for i in 0..H2 {
                sum += w[row + i] * h2[i];
            }
            out[j] = sum.tanh();
        }

        let mut d_out = [0f32; ACT_DIM];
        for j in 0..ACT_DIM {
            d_out[j] = action_weights[j] * (out[j] - target[j]) * (1. - out[j] * out[j]);
            grad[b3_off + j] += d_out[j];
            let row = w3_off + j * H2;
            for i in 0..H2 {
                grad[row + i] += d_out[j] * h2[i];
            }
        }
        let mut d_h2 = [0f32; H2];
        for i in 0..H2 {
            let mut s = 0f32;
            for j in 0..ACT_DIM {
                s += w[w3_off + j * H2 + i] * d_out[j];
            }
            d_h2[i] = s * (1. - h2[i] * h2[i]);
            grad[b2_off + i] += d_h2[i];
            let row = w2_off + i * H1;
            for k in 0..H1 {
                grad[row + k] += d_h2[i] * h1[k];
            }
        }
        for i in 0..H1 {
            let mut s = 0f32;
            for j in 0..H2 {
                s += w[w2_off + j * H1 + i] * d_h2[j];
            }
            let d_h1 = s * (1. - h1[i] * h1[i]);
            grad[b1_off + i] += d_h1;
            let row = w1_off + i * OBS_DIM;
            for k in 0..OBS_DIM {
                grad[row + k] += d_h1 * obs[k];
            }
        }
    }

    let inv_n = 1. / batch.len().max(1) as f32;
    let mut norm2 = 0f32;
    for g in grad.iter_mut() {
        *g *= inv_n;
        norm2 += *g * *g;
    }
    let norm = norm2.sqrt();
    if norm > 5.0 {
        let s = 5.0 / norm;
        for g in grad.iter_mut() {
            *g *= s;
        }
    }
}

fn collect_dagger_rollouts(
    student: &Brain,
    seeds: &[u32],
    beta: f32,
    max_ticks: u32,
    jitter: f32,
    rng: &mut Rng,
) -> Vec<([f32; OBS_DIM], [f32; ACT_DIM])> {
    let mut samples = Vec::with_capacity(seeds.len() * 600);
    for &seed in seeds {
        let mut c = Course::new(SURVIVE, seed);
        let mut r = Run::start();
        let mut cur_idx = 0usize;
        let mut prev_j = false;
        let mut prev_s = false;
        let mut sub_tick = 0u32;
        let mut hold_yaw_rate = 0f32;
        let mut hold_pitch = -0.10f32;
        let mut hold_move = vec2(0., 1.);
        let mut hold_j = false;
        let mut hold_s = false;

        for _ in 0..max_ticks {
            advance_idx(&c, &r, &mut cur_idx);
            let mut j_edge = false;
            let mut s_edge = false;
            if sub_tick == 0 {
                let obs = observe(&c, &r, cur_idx);
                let (t_act, _, t_yaw, t_pitch) = teacher_action(&c, &r, cur_idx);
                samples.push((obs, t_act));

                let use_teacher = rng.next_u01() < beta;
                let (yaw_r, pitch_t, mov, j, s) = if use_teacher {
                    (
                        t_yaw,
                        t_pitch,
                        vec2(t_act[2], t_act[3]),
                        t_act[4] > 0.,
                        t_act[5] > 0.,
                    )
                } else {
                    let s_act = student.forward(&obs);
                    (
                        s_act[0] * 4.5 + rng.next_normal() * jitter,
                        s_act[1] * 1.1,
                        vec2(s_act[2], s_act[3]),
                        s_act[4] > 0.,
                        s_act[5] > 0.,
                    )
                };
                hold_yaw_rate = yaw_r;
                hold_pitch = pitch_t;
                hold_move = mov;
                j_edge = j && !prev_j;
                s_edge = s && !prev_s;
                prev_j = j;
                prev_s = s;
                hold_j = j;
                hold_s = s;
            }
            sub_tick = (sub_tick + 1) % 3;

            r.yaw += hold_yaw_rate * DT;
            let pitch_goal = if r.wall_glide { hold_pitch } else { -0.12 };
            r.pitch = (r.pitch + (pitch_goal - r.pitch) * (8. * DT)).clamp(-1.48, 1.48);
            r.step(
                &c,
                Input {
                    movement: hold_move,
                    jump: j_edge,
                    held: hold_j,
                    slide: hold_s,
                    pressed: s_edge,
                },
            );
            r.cues.clear();
            if r.finished {
                break;
            }
            let cutoff = c.erase_y(r.ticks as f32 * DT);
            let removed = c.trim_survival(cutoff);
            if removed > 0 {
                if let Some(g) = r.ground {
                    r.ground = (g >= removed).then_some(g - removed);
                }
                cur_idx = cur_idx.saturating_sub(removed);
            }
            c.extend_survival(r.track_depth);
        }
    }
    samples
}

fn perturb(base: &[f32], noise: &[f32], sign: f32, sigma: f32) -> Brain {
    let mut w = Vec::with_capacity(PARAM_COUNT);
    for i in 0..PARAM_COUNT {
        w.push((base[i] + sign * sigma * noise[i]).clamp(-4.5, 4.5));
    }
    Brain { weights: w }
}

fn load_demos(path: &PathBuf) -> Vec<([f32; OBS_DIM], [f32; ACT_DIM])> {
    let Ok(text) = fs::read_to_string(path) else {
        eprintln!("[DEMOS] could not read {}", path.display());
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut runs = 0usize;
    let mut depth_sum = 0f32;
    let mut mps_sum = 0f32;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(run) = serde_json::from_str::<DemoRun>(trimmed) else {
            continue;
        };
        let mut valid = 0usize;
        for s in run.samples {
            if s.obs.len() == OBS_DIM {
                let mut obs = [0f32; OBS_DIM];
                obs.copy_from_slice(&s.obs);
                out.push((obs, s.act));
                valid += 1;
            }
        }
        if valid > 0 {
            runs += 1;
            depth_sum += run.depth;
            mps_sum += run.avg_drop_mps;
        }
    }
    if runs > 0 {
        println!(
            "[DEMOS] loaded {runs} runs ({} samples, avg {:.1}m, {:.1} m/s) from {}",
            out.len(),
            depth_sum / runs as f32,
            mps_sum / runs as f32,
            path.display()
        );
    }
    out
}

fn fmt_eval(e: &EvalResult) -> String {
    let spd = e.depth / e.seconds.max(0.1);
    if e.hspeed > 0.1 {
        format!(
            "depth={:>5.1}m ({:>4.1}s {:>4.1}d {:>4.1}h {:>3.1}p) [E{} V{} S{}]",
            e.depth, e.seconds, spd, e.hspeed, e.perfects, e.erased, e.voids, e.stalls
        )
    } else {
        format!(
            "depth={:>5.1}m ({:>4.1}s {:>4.1}m/s {:>3.1}p) [E{} V{} S{}]",
            e.depth, e.seconds, spd, e.perfects, e.erased, e.voids, e.stalls
        )
    }
}

fn main() {
    let cfg = Config::from_args();
    let start = Instant::now();
    let budget = Duration::from_secs_f64(cfg.minutes * 60.);
    let hairpin_seeds = find_hairpin_seeds(16);
    let mut val_seeds: Vec<u32> = vec![
        0, 2, 3, 5, 7, 11, 13, 17, 22, 29, 31, 41, 45, 53,
    ];
    for &hs in hairpin_seeds.iter().take(6) {
        if !val_seeds.contains(&hs) {
            val_seeds.push(hs);
        }
    }
    let val_ticks = 9600u32; // up to 80s survival evaluation

    // Stage 0: Verify the standalone teacher benchmark first.
    let teacher_val = eval_teacher(&val_seeds, val_ticks);
    println!(
        "[TEACHER] {}-seed audit: {}",
        val_seeds.len(),
        fmt_eval(&teacher_val)
    );
    if cfg.teacher_only {
        return;
    }

    let mut brain = if let Some(up) = &cfg.upgrade_from {
        upgrade_brain_44_to_52(up)
    } else if !cfg.fresh && cfg.out.exists() {
        let b = Brain::load(&cfg.out).expect("existing brain incompatible with new OBS_DIM/MLP (pass --fresh or --upgrade-from)");
        println!("Resuming from {}", cfg.out.display());
        b
    } else {
        Brain::new_initial(0xC0FF_EE42)
    };

    if cfg.audit {
        let (mut ticks, mut gnd, mut white_gnd, mut wall, mut sld, mut jmp, mut w_k, mut s_k) =
            (0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
        let (mut s_air, mut s_gnd, mut s_fast_air, mut white_hs_sum) = (0u64, 0u64, 0u64, 0f64);
        let (mut hs_sum, mut hs_max, mut over30, mut over45, mut sync_sum) =
            (0f64, 0f32, 0u64, 0u64, 0f64);
        let (mut depth_sum, mut secs_sum) = (0f32, 0f32);
        let (mut hp_ok, mut hp_fail, mut bonks, mut sky_ticks) = (0usize, 0usize, 0u64, 0u64);
        for &seed in &val_seeds {
            let mut c = Course::new(SURVIVE, seed);
            let is_hp = c.bends.iter().any(|b| b.center.y > -140.);
            let mut r = Run::start();
            let mut bot = BotState::default();
            let mut died_on_hp = false;
            let mut prev_hs = 0f32;
            for _ in 0..val_ticks {
                let inp = bot.next_input(&brain, &c, &mut r);
                r.step(&c, inp);
                ticks += 1;
                let hs = r.velocity.x.hypot(r.velocity.z);
                if r.ticks > 10 && hs < prev_hs - 10.0 {
                    bonks += 1;
                }
                prev_hs = hs;
                hs_sum += hs as f64;
                hs_max = hs_max.max(hs);
                if hs > 30. { over30 += 1; }
                if hs > 45. { over45 += 1; }
                sync_sum += r.air_sync as f64;
                let cutoff = c.erase_y(r.ticks as f32 * DT);
                let high_sky = deck_under(&c, &r, bot.deck_idx, Some(cutoff))
                    .is_none_or(|(_, sy)| r.pos.y - sy >= 15.);
                if high_sky {
                    sky_ticks += 1;
                }
                let holding_s = inp.movement.y < -0.1;
                if let Some(g) = r.ground {
                    gnd += 1;
                    if holding_s { s_gnd += 1; }
                    if c.decks.get(g).is_some_and(|d| d.grade == 0.) {
                        white_gnd += 1;
                        white_hs_sum += hs as f64;
                    }
                } else if holding_s {
                    s_air += 1;
                    if hs >= 38. { s_fast_air += 1; }
                }
                if r.wall_glide { wall += 1; }
                if inp.slide { sld += 1; }
                if inp.held { jmp += 1; }
                if inp.movement.y > 0.1 { w_k += 1; }
                if holding_s { s_k += 1; }
                if r.finished {
                    died_on_hp = c.bends.iter().any(|b| (b.center.y - r.pos.y).abs() < 35. && b.center.distance(r.pos) < 80.);
                    break;
                }
                let removed = c.trim_survival(cutoff);
                if removed > 0 {
                    if let Some(g) = r.ground {
                        r.ground = (g >= removed).then_some(g - removed);
                    }
                    bot.on_trim(removed);
                }
                c.extend_survival(r.track_depth);
            }
            if is_hp {
                if (-r.track_depth) > 200. { hp_ok += 1; } else { hp_fail += 1; }
            }
            if died_on_hp {
                println!("  [HP DEATH] seed={seed} depth={:.1}m t={:.1}s spd={:.1}", -r.track_depth, r.ticks as f32 * DT, r.velocity.length());
            }
            depth_sum += (-r.track_depth).max(0.);
            secs_sum += r.ticks as f32 * DT;
        }
        let tf = ticks.max(1) as f64;
        let n = val_seeds.len() as f32;
        println!(
            "[AUDIT {}] depth={:.1}m ({:.1}s, {:.2}d) | hspd avg={:.1} max={:.1} (>30:{:.1}% >45:{:.1}%) | gnd={:.1}% (white:{:.1}% @ {:.1}m/s) sky={:.1}% bonks/run={:.1} wall={:.1}% | W={:.1}% S={:.1}% (air:{:.1}% fast_air:{:.1}% gnd:{:.1}%) slide={:.1}% jump={:.1}% sync={:.3} | early_hp_ok={hp_ok}/{tot}",
            cfg.out.display(),
            depth_sum / n,
            secs_sum / n,
            depth_sum / secs_sum.max(0.1),
            hs_sum / tf,
            hs_max,
            over30 as f64 / tf * 100.,
            over45 as f64 / tf * 100.,
            gnd as f64 / tf * 100.,
            white_gnd as f64 / tf * 100.,
            white_hs_sum / white_gnd.max(1) as f64,
            sky_ticks as f64 / tf * 100.,
            bonks as f64 / n as f64,
            wall as f64 / tf * 100.,
            w_k as f64 / tf * 100.,
            s_k as f64 / tf * 100.,
            s_air as f64 / tf * 100.,
            s_fast_air as f64 / tf * 100.,
            s_gnd as f64 / tf * 100.,
            sld as f64 / tf * 100.,
            jmp as f64 / tf * 100.,
            sync_sum / tf,
            tot = hp_ok + hp_fail
        );
        return;
    }

    let init_val = eval_batch(&brain, &val_seeds, val_ticks, cfg.speed_mode, cfg.hyper_speed, cfg.ludicrous, cfg.sky_mode);
    let mut best_val = init_val;
    let mut best_brain = brain.clone();
    if cfg.upgrade_from.is_some() {
        best_brain.save(&cfg.out).expect("failed to save upgraded brain");
    }
    println!(
        "[START]   {}-seed val: score={:.1} {} (speed={}, hyper={}, ludicrous={}, sky={})",
        val_seeds.len(),
        init_val.score,
        fmt_eval(&init_val),
        cfg.speed_mode,
        cfg.hyper_speed,
        cfg.ludicrous,
        cfg.sky_mode
    );

    let mut rng = Rng(0xDA66_E200_1234_5678);
    let mut total_ticks = 0u64;

    // Optional human demo imitation warm-tune (works both fresh and resuming from brain.json!).
    if let Some(demo_path) = &cfg.demos {
        let demos = load_demos(demo_path);
        if !demos.is_empty() {
            let mut adam = AdamW::new();
            let mut grad = vec![0f32; PARAM_COUNT];
            let mut batch = Vec::with_capacity(64);
            let bs = 64usize.min(demos.len());
            let steps = if cfg.fresh { 900 } else { 80 };
            let lr = if cfg.fresh { 0.004 } else { 0.00025 };
            let before_brain = brain.clone();
            println!(
                "=== HUMAN DEMO IMITATION ({} samples, {} steps, lr={lr:.5}) ===",
                demos.len(),
                steps
            );
            for _ in 0..steps {
                batch.clear();
                for _ in 0..bs {
                    let idx = (rng.next_u32() as usize) % demos.len();
                    batch.push(demos[idx]);
                }
                backprop_batch(&brain, &batch, &mut grad);
                adam.step_grad(&mut brain.weights, &grad, lr, 1e-4);
            }
            let dv = eval_batch(&brain, &val_seeds, val_ticks, cfg.speed_mode, cfg.hyper_speed, cfg.ludicrous, cfg.sky_mode);
            println!("[DEMOS]   post-BC val: score={:.1} {}", dv.score, fmt_eval(&dv));
            if dv.score > best_val.score {
                best_val = dv;
                best_brain = brain.clone();
                let _ = best_brain.save(&cfg.out);
            } else if !cfg.fresh && dv.depth < init_val.depth * 0.55 {
                println!(
                    "[DEMOS]   reverted (post-BC depth {:.1}m < 55% of start {:.1}m); keeping strong start for speed-mode ES",
                    dv.depth, init_val.depth
                );
                brain = before_brain;
            }
        }
    }

    // -------------------------------------------------------------------------
    // Stage 1: DAgger + AdamW (fast imitation with student recovery states)
    // -------------------------------------------------------------------------
    // Stage 2: Antithetic OpenAI-ES + Adam (skip Stage 1 DAgger when resuming or Net2Net upgrading)
    if cfg.dagger_iters > 0 && (cfg.fresh || (!cfg.out.exists() && cfg.upgrade_from.is_none())) {
        println!(
            "\n=== STAGE 1: DAgger + AdamW ({} iters, {} threads) ===",
            cfg.dagger_iters, cfg.threads
        );
        let max_dataset = 320_000usize;
        let mut dataset: Vec<([f32; OBS_DIM], [f32; ACT_DIM])> = Vec::with_capacity(max_dataset);
        let mut adam = AdamW::new();
        let mut grad = vec![0f32; PARAM_COUNT];
        let mut batch = Vec::with_capacity(128);
        let bs = 128usize;

        for iter in 0..cfg.dagger_iters {
            if start.elapsed() >= budget {
                break;
            }
            let beta = match iter {
                0 => 1.0,
                1 => 0.70,
                2 => 0.45,
                3 => 0.30,
                4..=5 => 0.15,
                _ => 0.0,
            };
            let jitter = if iter <= 2 { 0.35 } else if iter <= 6 { 0.18 } else { 0.06 };
            let n_seeds = if iter == 0 { 96 } else { 42 };
            let roll_ticks = if iter <= 2 { 3600 } else if iter <= 6 { 5400 } else { 7200 };

            let mut iter_seeds = Vec::with_capacity(n_seeds);
            for h in 0..(n_seeds / 4) {
                iter_seeds.push(hairpin_seeds[(iter * 7 + h) % hairpin_seeds.len()]);
            }
            while iter_seeds.len() < n_seeds {
                iter_seeds.push(rng.next_u32() % 60_000);
            }

            let new_samples =
                collect_dagger_rollouts(&brain, &iter_seeds, beta, roll_ticks, jitter, &mut rng);
            let added = new_samples.len();
            dataset.extend(new_samples);
            if dataset.len() > max_dataset {
                let drop = dataset.len() - max_dataset;
                dataset.drain(..drop);
            }

            let train_steps = if iter == 0 { 1600 } else { 900 };
            let frac = iter as f32 / cfg.dagger_iters.max(1) as f32;
            let lr_base = 0.0045 * (0.5 * (1. + (std::f32::consts::PI * frac).cos())) + 0.0005;
            for _ in 0..train_steps {
                batch.clear();
                for _ in 0..bs {
                    let idx = (rng.next_u32() as usize) % dataset.len();
                    batch.push(dataset[idx]);
                }
                backprop_batch(&brain, &batch, &mut grad);
                adam.step_grad(&mut brain.weights, &grad, lr_base, 1e-4);
            }

            let v = eval_batch(&brain, &val_seeds, val_ticks, cfg.speed_mode, cfg.hyper_speed, cfg.ludicrous, cfg.sky_mode);
            total_ticks += v.ticks;
            let mut tag = "";
            if v.depth > best_val.depth || ((v.depth - best_val.depth).abs() < 2.0 && v.score > best_val.score) {
                best_val = v;
                best_brain = brain.clone();
                best_brain.save(&cfg.out).expect("failed to save brain");
                let _ = best_brain.save("brain_dagger.json");
                let _ = best_brain.save("brain_best.json");
                tag = " *BEST*";
            }
            println!(
                "dagger {:>2}/{} | {:>5.1}m | beta={:.2} | +{:>5} ({:>6}) | lr={:.4} | val {}{}",
                iter + 1,
                cfg.dagger_iters,
                start.elapsed().as_secs_f64() / 60.,
                beta,
                added,
                dataset.len(),
                lr_base,
                fmt_eval(&v),
                tag
            );
        }
        // Start ES from the strongest DAgger checkpoint.
        brain = best_brain.clone();
        println!(
            "=== DAgger complete! Best val: {} (saved brain_dagger.json) ===\n",
            fmt_eval(&best_val)
        );
    }

    if start.elapsed() >= budget {
        println!(
            "Done (budget reached in DAgger)! Best: {}",
            fmt_eval(&best_val)
        );
        return;
    }

    // -------------------------------------------------------------------------
    // Stage 2: Antithetic OpenAI-ES + Adam (depth-first refinement beyond teacher)
    // -------------------------------------------------------------------------
    let pairs = cfg.pop / 2;
    let mut adam = AdamW::new();
    let mut generation = 0u64;
    let mut horizon_secs = if best_val.depth > 300. {
        75u32
    } else if best_val.depth > 160. {
        55u32
    } else {
        40u32
    };
    let es_start = Instant::now();
    let es_budget = budget.saturating_sub(start.elapsed());
    println!(
        "=== STAGE 2: Antithetic OpenAI-ES + Adam (pairs={} pop={} seeds={} threads={} h={}s) ===",
        pairs, cfg.pop, cfg.seeds, cfg.threads, horizon_secs
    );

    let mut noises: Vec<Vec<f32>> = (0..pairs).map(|_| vec![0.; PARAM_COUNT]).collect();
    let mut fit_pos = vec![0f32; pairs];
    let mut fit_neg = vec![0f32; pairs];

    while start.elapsed() < budget {
        generation += 1;
        let max_ticks = horizon_secs * 120;
        let es_frac = (es_start.elapsed().as_secs_f64() / es_budget.as_secs_f64().max(1.)).min(1.) as f32;
        // Gently decay sigma & LR while adding mild periodic exploration waves.
        let wave = 1.0 + 0.35 * ((generation as f32) * 0.11).sin().max(0.);
        let sigma = (0.018 * (1. - 0.55 * es_frac)).max(0.007) * wave;
        let lr = (0.0022 * (1. - 0.65 * es_frac)).max(0.0005);

        let mut seeds = Vec::with_capacity(cfg.seeds);
        seeds.push(hairpin_seeds[generation as usize % hairpin_seeds.len()]);
        if cfg.ludicrous && cfg.seeds >= 3 {
            // Double down on 180-degree curves every generation so high-speed hairpins stick.
            seeds.push(hairpin_seeds[(generation as usize * 5 + 3) % hairpin_seeds.len()]);
        }
        while seeds.len() < cfg.seeds {
            seeds.push(rng.next_u32() % 80_000);
        }

        // Generate fresh Gaussian noise vectors for antithetic pairs.
        for nvec in &mut noises {
            for x in nvec.iter_mut() {
                *x = rng.next_normal();
            }
        }

        let mut results_pos = vec![0f32; pairs];
        let mut results_neg = vec![0f32; pairs];
        let mut depths = vec![0f32; cfg.pop];
        let mut ticks_vec = vec![0u64; cfg.pop];

        let base_ref = &brain.weights;
        let noises_ref = &noises;
        let seeds_ref = &seeds;
        let chunk = pairs.div_ceil(cfg.threads);

        thread::scope(|s| {
            let mut pos_chunks = results_pos.chunks_mut(chunk);
            let mut neg_chunks = results_neg.chunks_mut(chunk);
            let mut dep_chunks = depths.chunks_mut(chunk * 2);
            let mut tik_chunks = ticks_vec.chunks_mut(chunk * 2);
            for t_idx in 0..cfg.threads {
                let Some(pc) = pos_chunks.next() else { break };
                let nc = neg_chunks.next().unwrap();
                let dc = dep_chunks.next().unwrap();
                let tc = tik_chunks.next().unwrap();
                let base_i = t_idx * chunk;
                s.spawn(move || {
                    for li in 0..pc.len() {
                        let pi = base_i + li;
                        let bp = perturb(base_ref, &noises_ref[pi], 1., sigma);
                        let bn = perturb(base_ref, &noises_ref[pi], -1., sigma);
                        let rp = eval_batch(&bp, seeds_ref, max_ticks, cfg.speed_mode, cfg.hyper_speed, cfg.ludicrous, cfg.sky_mode);
                        let rn = eval_batch(&bn, seeds_ref, max_ticks, cfg.speed_mode, cfg.hyper_speed, cfg.ludicrous, cfg.sky_mode);
                        pc[li] = rp.score;
                        nc[li] = rn.score;
                        dc[li * 2] = rp.depth;
                        dc[li * 2 + 1] = rn.depth;
                        tc[li * 2] = rp.ticks;
                        tc[li * 2 + 1] = rn.ticks;
                    }
                });
            }
        });

        total_ticks += ticks_vec.iter().sum::<u64>();
        let mean_depth = depths.iter().sum::<f32>() / cfg.pop as f32;
        let top_depth = depths.iter().copied().fold(0f32, f32::max);

        // Rank-center fitness across all 2*pairs evaluations to stay outlier-robust.
        let mut all: Vec<(usize, bool, f32)> = Vec::with_capacity(cfg.pop);
        for i in 0..pairs {
            all.push((i, true, results_pos[i]));
            all.push((i, false, results_neg[i]));
        }
        all.sort_by(|a, b| a.2.total_cmp(&b.2));
        let denom = (all.len() - 1).max(1) as f32;
        for (rank, (i, is_pos, _)) in all.into_iter().enumerate() {
            let centered = rank as f32 / denom - 0.5;
            if is_pos {
                fit_pos[i] = centered;
            } else {
                fit_neg[i] = centered;
            }
        }

        // Antithetic gradient estimate (negated because AdamW descends).
        let mut grad = vec![0f32; PARAM_COUNT];
        let scale = 1. / (pairs as f32 * sigma.max(1e-4));
        for i in 0..pairs {
            let diff = fit_pos[i] - fit_neg[i];
            if diff.abs() < 1e-6 {
                continue;
            }
            let c = -diff * scale;
            let nv = &noises[i];
            for k in 0..PARAM_COUNT {
                grad[k] += c * nv[k];
            }
        }
        adam.step_grad(&mut brain.weights, &grad, lr, 0.0);

        let mut saved_tag = "";
        let mut val_line = String::new();
        if generation <= 3 || generation.is_multiple_of(4) {
            let v = eval_batch(&brain, &val_seeds, val_ticks, cfg.speed_mode, cfg.hyper_speed, cfg.ludicrous, cfg.sky_mode);
            total_ticks += v.ticks;
            let better = if cfg.ludicrous {
                let metric = |e: &EvalResult| {
                    let mps = e.depth / e.seconds.max(0.1);
                    let gate = (e.depth / 320.).clamp(0., 1.);
                    e.depth * 0.65 + (e.hspeed * 34.0 + mps * 28.0) * gate
                };
                metric(&v) > metric(&best_val)
            } else if cfg.hyper_speed {
                let metric = |e: &EvalResult| {
                    let mps = e.depth / e.seconds.max(0.1);
                    let gate = (e.depth / 300.).clamp(0., 1.);
                    e.depth * 1.0 + (e.hspeed * 18.0 + mps * 22.0) * gate
                };
                metric(&v) > metric(&best_val)
            } else if cfg.speed_mode {
                let speed_metric = |e: &EvalResult| {
                    let mps = e.depth / e.seconds.max(0.1);
                    e.depth * 1.0 + mps * 50.0 * (e.depth / 300.).clamp(0., 1.)
                };
                speed_metric(&v) > speed_metric(&best_val)
            } else {
                let improves_depth = v.depth > best_val.depth;
                let matches_faster = (v.depth - best_val.depth).abs() < best_val.depth * 0.015
                    && (v.depth / v.seconds.max(0.1))
                        > (best_val.depth / best_val.seconds.max(0.1)) + 0.25;
                improves_depth || matches_faster
            };
            if better {
                best_val = v;
                best_brain = brain.clone();
                best_brain.save(&cfg.out).expect("failed to save brain.json");
                if cfg.out.file_name().and_then(|s| s.to_str()) == Some("brain.json") {
                    let _ = best_brain.save("brain_best.json");
                }
                saved_tag = " *BEST*";
            }
            val_line = format!(" | val {}", fmt_eval(&v));

            if horizon_secs == 40 && best_val.depth > 220. {
                horizon_secs = 60;
            } else if horizon_secs == 60 && best_val.depth > 380. {
                horizon_secs = 90;
            } else if horizon_secs == 90 && best_val.depth > 580. {
                horizon_secs = 120;
            }
        }

        let elapsed = start.elapsed().as_secs_f64();
        let tps = total_ticks as f64 / elapsed.max(0.001);
        if generation <= 5 || generation.is_multiple_of(4) || !saved_tag.is_empty() {
            println!(
                "es  {:>4} | {:>5.1}m | h{:>3}s | sig={:.3} lr={:.4} | top {:>5.1}m mean {:>5.1}m | {:>4.2}M tps{}{}",
                generation,
                elapsed / 60.,
                horizon_secs,
                sigma,
                lr,
                top_depth,
                mean_depth,
                tps / 1_000_000.,
                val_line,
                saved_tag
            );
        }
    }

    println!(
        "\n=== DONE! Best {}-seed val: {} (saved to {}) ===",
        val_seeds.len(),
        fmt_eval(&best_val),
        cfg.out.display()
    );
}
