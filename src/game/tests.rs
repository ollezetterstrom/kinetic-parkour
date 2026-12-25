use super::*;

fn walk() -> Input {
    Input {
        movement: Vec2::Y,
        ..Default::default()
    }
}

#[test]
fn idle_and_jump_height() {
    let c = Course::new(0, 0);
    let jump = |held| {
        let mut r = Run::start();
        r.step(&c, Input::default());
        assert_eq!(r.ticks, 0);
        let mut peak = 0f32;
        for n in 0..150 {
            r.step(
                &c,
                Input {
                    jump: n == 0,
                    held,
                    ..Default::default()
                },
            );
            peak = peak.max(r.pos.y);
        }
        assert_eq!(r.ground, Some(0));
        peak
    };
    assert!(jump(true) > 3.3 && jump(false) < 2.);
}

#[test]
fn late_jump_and_buffer() {
    let c = Course::new(0, 0);
    let mut r = Run::start();
    r.pos.z = 6.99;
    r.velocity = Vec3::Z * 10.;
    for _ in 0..12 {
        r.step(&c, walk());
    }
    assert!(r.ground.is_none());
    r.step(
        &c,
        Input {
            jump: true,
            ..walk()
        },
    );
    assert_eq!(r.message, "COYOTE JUMP");
    let mut r = Run::start();
    r.ground = None;
    r.pos.y = 0.2;
    for n in 0..19 {
        r.step(
            &c,
            Input {
                jump: n == 0,
                held: true,
                ..walk()
            },
        );
    }
    assert!(r.velocity.y > 10.);
}

#[test]
fn timed_slide_and_vault() {
    let c = Course::new(0, 0);
    let mut r = Run::start();
    for _ in 0..240 {
        r.step(&c, walk());
        if r.ground == Some(1) {
            break;
        }
    }
    assert_eq!(r.ground, Some(1));
    r.step(
        &c,
        Input {
            slide: true,
            pressed: true,
            ..walk()
        },
    );
    assert_eq!(r.message, "PERFECT LAND-SLIDE");
    assert!(r.velocity.length() > 17.);
    r.step(
        &c,
        Input {
            slide: true,
            jump: true,
            held: true,
            ..walk()
        },
    );
    assert_eq!(r.message, "SLIDE VAULT");
    assert!(r.velocity.y > 13.);
}

#[test]
fn kick_and_respawn() {
    let c = Course::new(2, 0);
    let mut r = Run::start();
    r.pos = c.decks[6].origin + vec3(1.06, -4., 3.);
    r.ground = None;
    r.step(
        &c,
        Input {
            jump: true,
            ..walk()
        },
    );
    assert!(r.velocity.x > 10. && r.velocity.y > 10.);
    r.pos = c.gates[0].pos;
    r.step(&c, walk());
    r.pos.y = c.void - 1.;
    r.step(&c, walk());
    assert_eq!(r.pos, c.gates[0].pos);
    assert_eq!(r.ticks, 3);
}

/// Sequential run of the rideable decks (pads and ramps, skipping solid wall
/// blocks), with camera control over the loop and the curved half-pipe.
struct Pilot {
    route: Vec<usize>,
    signs: Vec<f32>,
    wall_transitions: Vec<Option<usize>>,
    target: usize,
    wall_from: Option<usize>,
    stall: u32,
    slide: bool,
    skilled: bool,
    grounded: bool,
}

impl Pilot {
    fn new(c: &Course, _id: usize, skilled: bool) -> Self {
        let route: Vec<usize> = c
            .decks
            .iter()
            .enumerate()
            .filter(|(_, d)| d.depth <= 2.)
            .map(|(i, _)| i)
            .collect();
        let center = |idx: usize| {
            let d = c.decks[idx];
            d.point(0., d.length * 0.5)
        };
        let signs = (0..route.len())
            .map(|i| {
                let d = c.decks[route[i]];
                let delta = if i + 1 < route.len() {
                    center(route[i + 1]) - center(route[i])
                } else {
                    center(route[i]) - center(route[i - 1])
                };
                if delta.dot(d.dir) >= 0. { 1. } else { -1. }
            })
            .collect();
        let wall_transitions = (0..route.len())
            .map(|i| {
                if i + 1 >= route.len() {
                    return None;
                }
                let (a, b) = (route[i], route[i + 1]);
                c.decks
                    .iter()
                    .enumerate()
                    .skip(a + 1)
                    .take(b.saturating_sub(a + 1))
                    .find(|(_, d)| d.depth >= 15.)
                    .map(|(j, _)| j)
            })
            .collect();
        Self {
            route,
            signs,
            wall_transitions,
            target: 0,
            wall_from: None,
            stall: 0,
            slide: false,
            skilled,
            grounded: true,
        }
    }
    fn cap_for_exit(c: &Course, route: &[usize], signs: &[f32], target: usize) -> f32 {
        if target + 1 >= route.len() {
            return 60.;
        }
        let cur = c.decks[route[target]];
        let next = c.decks[route[target + 1]];
        let exit = if signs[target] > 0. {
            cur.point(0., cur.length)
        } else {
            cur.point(0., 0.)
        };
        let entry = if signs[target + 1] > 0. {
            next.point(0., 0.)
        } else {
            next.point(0., next.length)
        };
        let gap = entry - exit;
        let horizontal = gap.x.hypot(gap.z);
        let dy = gap.y;
        if dy > 0.5 || (horizontal > 1. && dy > -1.) {
            // Jump: land a little past the middle of the next deck. A flat
            // run can only reach RUN_SPEED, so aiming for a faster jump just
            // means "do not brake" (the bot cannot accelerate past the cap).
            let t = if dy > 0. {
                (13. + (169. - 50. * dy).max(0.).sqrt()) / 25.
            } else {
                1.04
            } * 1.12;
            ((horizontal + next.length * 0.52) / t).clamp(7., 24.)
        } else if horizontal > 1. && dy < -1. {
            // Drop-in chute: too much speed flies past the ramp.
            20.
        } else {
            60.
        }
    }
    fn input(&mut self, c: &Course, r: &mut Run) -> Input {
        let mut pressed = false;
        if self.skilled && !self.grounded && r.ground.is_some() && r.landing > 0.05 {
            pressed = true;
            self.slide = true;
        }
        self.grounded = r.ground.is_some();
        if r.wall_glide {
            self.slide = true;
            let mut tangent = Vec3::Y.cross(r.wall_normal);
            let h = vec3(r.velocity.x, 0., r.velocity.z);
            if tangent.dot(h) < 0. {
                tangent = -tangent;
            }
            if tangent.length_squared() > 0.001 {
                r.yaw = tangent.x.atan2(tangent.z);
            }
            if let Some(from) = self.wall_from {
                // The route index after the approach pad is the landing pad.
                self.target = self.target.max(from + 1);
            }
            return Input {
                movement: Vec2::Y,
                slide: true,
                held: true,
                pressed,
                ..Default::default()
            };
        }
        if let Some(pos) = r
            .ground
            .and_then(|g| self.route.iter().position(|&idx| idx == g))
            && pos > self.target
        {
            if self.wall_from.is_some_and(|from| pos > from) {
                self.wall_from = None;
            }
            self.target = pos;
        }
        // Slide friction is for carrying ramp momentum; once it has bled back
        // down to running speed on a flat pad, run instead.
        if !self
            .wall_transitions
            .get(self.target)
            .is_some_and(|w| w.is_some())
            && r.ground == Some(self.route[self.target])
            && c.decks[self.route[self.target]].grade == 0.
            && r.velocity.x.hypot(r.velocity.z) <= RUN_SPEED + 0.1
        {
            self.slide = false;
        }
        let mut jump = false;
        let mut advanced = false;
        if self.target + 1 < self.route.len() {
            let d = c.decks[self.route[self.target]];
            let (_, lz) = d.local(r.pos);
            let progress = if self.signs[self.target] > 0. {
                lz
            } else {
                d.length - lz
            };
            let on_target = r.ground == Some(self.route[self.target]);
            let next = c.decks[self.route[self.target + 1]];
            let exit = if self.signs[self.target] > 0. {
                d.point(0., d.length)
            } else {
                d.point(0., 0.)
            };
            let entry = if self.signs[self.target + 1] > 0. {
                next.point(0., 0.)
            } else {
                next.point(0., next.length)
            };
            // A step up right at the lip needs an early jump so the capsule
            // clears the leading face; across a gap, jump close to the lip
            // so the flight can actually reach the far deck.
            let hgap = (entry.x - exit.x).hypot(entry.z - exit.z);
            let lead = if entry.y - exit.y > 0.5 && hgap <= 1.5 {
                2.2
            } else if hgap > 1.5 {
                0.35
            } else {
                0.7
            };
            let passed = if on_target {
                progress > d.length - lead
            } else {
                r.ground.is_none() && progress > d.length + 2.0
            };
            let wall_ledge = self
                .wall_transitions
                .get(self.target)
                .is_some_and(|w| w.is_some());
            if passed && !wall_ledge {
                self.target += 1;
                advanced = true;
                let cur = c.decks[self.route[self.target - 1]];
                let next = c.decks[self.route[self.target]];
                let exit = if self.signs[self.target - 1] > 0. {
                    cur.point(0., cur.length)
                } else {
                    cur.point(0., 0.)
                };
                let entry = if self.signs[self.target] > 0. {
                    next.point(0., 0.)
                } else {
                    next.point(0., next.length)
                };
                let gap = entry - exit;
                let horizontal = gap.x.hypot(gap.z);
                jump = gap.y > 0.5 || (horizontal > 1. && gap.y > -1.);
            }
        }
        // Wall pieces put their tall wall on either the left (+across) or
        // right (-across) side of the approach lane. Detect the side, run
        // diagonally up to it, straighten out, then slide off the pad.
        if let Some(wall_idx) = self.wall_transitions.get(self.target).copied().flatten() {
            self.wall_from = Some(self.target);
            let wall = c.decks[wall_idx];
            let pad = c.decks[self.route[self.target]];
            let across = wall.across();
            let side_sign = if (wall.origin - pad.origin).dot(across) >= 0. {
                1.
            } else {
                -1.
            };
            let contact_l = -side_sign * (wall.width / 2. + RADIUS + 0.02);
            let dx = contact_l - (r.pos - wall.origin).dot(across);
            if !self.skilled {
                let (_, lz) = pad.local(r.pos);
                if self.slide || lz > pad.length - 1.8 {
                    self.slide = true;
                } else {
                    let look = (dx.abs() * 1.5 + 2.5).clamp(2.5, 7.);
                    let aim = across * dx + wall.dir * look;
                    if aim.x.hypot(aim.z) > 0.05 {
                        r.yaw = aim.x.atan2(aim.z);
                    }
                    self.stall = 0;
                    return Input {
                        movement: Vec2::Y,
                        held: true,
                        pressed,
                        ..Default::default()
                    };
                }
            } else {
                self.slide = true;
                r.yaw = wall.dir.x.atan2(wall.dir.z);
                let side = -side_sign * (side_sign * dx * 2.).clamp(0., 1.);
                return Input {
                    movement: vec2(side, 1.),
                    slide: true,
                    held: true,
                    pressed,
                    ..Default::default()
                };
            }
        }
        let d = c.decks[self.route[self.target]];
        let (lx, lz) = d.local(r.pos);
        let progress = if self.signs[self.target] > 0. {
            lz
        } else {
            d.length - lz
        };
        let mut braking = false;
        if self.skilled
            && !advanced
            && !jump
            && r.ground == Some(self.route[self.target])
            && d.grade == 0.
            && self.target + 1 < self.route.len()
        {
            let cap = Self::cap_for_exit(c, &self.route, &self.signs, self.target);
            let hspeed = r.velocity.x.hypot(r.velocity.z);
            let remaining = (d.length - progress).max(0.);
            let stop_distance = if hspeed > cap {
                (hspeed * hspeed - cap * cap) / 150. + 0.8
            } else {
                0.
            };
            // Also brake if the current slide line would run off the side of
            // the pad before reaching its end.
            let lateral = r.velocity.dot(d.across()).abs();
            let side_time = remaining / hspeed.max(1.);
            let slide_off_side = lateral * side_time > (d.width * 0.5 - lx.abs() - 0.6);
            if hspeed > cap + 0.5 && (remaining <= stop_distance || slide_off_side) {
                braking = true;
            }
        }
        let look = if self.skilled && d.grade != 0. {
            10.
        } else {
            5.
        };
        let ahead = if self.signs[self.target] > 0. {
            (lz + look).clamp(0., d.length)
        } else {
            (lz - look).clamp(0., d.length)
        };
        // On a flat pad, line up laterally with the next platform instead of
        // jumping from the middle and trying to cover all of the offset in
        // the air. Ramps stay centred so the slide line is clean.
        let mut aim_x = 0.;
        if self.skilled
            && d.grade == 0.
            && r.ground == Some(self.route[self.target])
            && self.target + 1 < self.route.len()
        {
            let next = c.decks[self.route[self.target + 1]];
            let nc = next.point(0., next.length * 0.5);
            let dx = (nc - d.origin).dot(d.across());
            let limit = (d.width * 0.5 - 0.8).max(0.);
            aim_x = dx.clamp(-limit, limit);
        }
        let aim = d.point(aim_x, ahead) - r.pos;
        let mut side = 0.;
        if braking {
            // Face straight along the travel direction so backing up brakes
            // directly instead of swinging the velocity sideways.
            r.yaw = r.velocity.x.atan2(r.velocity.z);
        } else if aim.x.hypot(aim.z) > 0.08 {
            r.yaw = aim.x.atan2(aim.z);
            if self.skilled {
                let f = forward(r.yaw);
                let h = vec2(r.velocity.x, r.velocity.z);
                let speed = h.length();
                if speed > 2. {
                    // Rotate travel toward the camera line while sliding.
                    side = ((f.z * h.x - f.x * h.y) / speed * 1.5).clamp(-1., 1.);
                }
            }
        }
        let hspeed = r.velocity.x.hypot(r.velocity.z);
        if r.ground.is_some() && hspeed < 2.5 {
            self.stall += 1;
        } else {
            self.stall = 0;
        }
        if self.stall > 10 {
            jump = true;
            self.stall = 0;
        }
        Input {
            movement: if braking {
                vec2(0., -1.)
            } else {
                vec2(side, 1.)
            },
            slide: self.slide && !braking,
            held: true,
            jump,
            pressed,
        }
    }
}

fn autopilot(c: &Course, id: usize, seed: u32, limit: u32, skilled: bool) -> Run {
    let mut r = Run::start();
    let mut pilot = Pilot::new(c, id, skilled);
    for _ in 0..limit {
        let input = pilot.input(c, &mut r);
        let before = r.pos;
        r.step(c, input);
        assert!(
            !(r.ticks > 2 && r.pos.y > before.y + 1. && r.velocity.length() < 1.),
            "course {id} seed {seed} skilled {skilled} target {} respawned at {:?}",
            pilot.target,
            r.pos
        );
        assert!(
            r.pos.y > c.void + 1.,
            "course {id} seed {seed} skilled {skilled} target {} fell at {:?}",
            pilot.target,
            r.pos
        );
        if r.finished {
            return r;
        }
    }
    panic!(
        "course {id} seed {seed} skilled {skilled} target {} timed out at {:?} cp {}",
        pilot.target, r.pos, r.cp
    );
}

#[test]
fn run_all_courses() {
    let (mut lab_runs, mut lab_walls, mut lab_bends) = (0, 0, 0);
    for (id, seed) in (0..COURSE_COUNT)
        .filter(|&id| id != SURVIVE)
        .map(|id| (id, 0))
        .chain((0..100).map(|seed| (LAB, seed)))
    {
        let c = Course::new(id, seed);
        if id == LAB {
            lab_runs += 1;
            if c.decks.iter().any(|d| d.depth >= 15.) {
                lab_walls += 1;
            }
            if c.bend.is_some() {
                lab_bends += 1;
            }
        }
        let r = autopilot(&c, id, seed, 12_000, false);
        assert_eq!(r.cp, c.gates.len() - 1, "course {id} seed {seed}");
        assert!(
            r.ticks <= c.gates.len() as u32 * 2400,
            "course {id} seed {seed} took {} ticks",
            r.ticks
        );
    }
    assert_eq!(
        lab_walls, lab_runs,
        "Track Lab should always include a wall"
    );
    assert!(lab_bends > 0, "Track Lab should include hairpin bends");
}

#[test]
fn air_control_rewards_turning_and_preserves_coasting() {
    let mut smooth = Run::start();
    let mut fixed = Run::start();
    smooth.velocity = Vec3::Z * 10.;
    fixed.velocity = smooth.velocity;
    for _ in 0..60 {
        let yaw = smooth.velocity.x.atan2(smooth.velocity.z);
        smooth.steer_air(forward(yaw + 0.18_f32.acos()), true);
        fixed.steer_air(Vec3::X, true);
    }
    assert!(smooth.velocity.length() > 12.5);
    assert!(
        fixed.velocity.length() < 10.5 && fixed.velocity.x > 7.,
        "{:?} speed {}",
        fixed.velocity,
        fixed.velocity.length()
    );
    let before = smooth.velocity;
    smooth.steer_air(Vec3::ZERO, false);
    assert_eq!(before, smooth.velocity);
    smooth.steer_air(-before.normalize(), false);
    assert!(smooth.velocity.length() < before.length());
}

#[test]
fn seeds_reproduce_the_same_geometry() {
    let layout = |seed| {
        Course::new(LAB, seed)
            .decks
            .into_iter()
            .map(|d| (d.origin, d.dir, d.width, d.length, d.grade, d.depth))
            .chain(
                Course::new(LAB, seed)
                    .bend
                    .map(|b| (b.center, Vec3::ZERO, b.radius, b.thickness, b.start, b.end)),
            )
            .collect::<Vec<_>>()
    };
    assert_eq!(layout(123456), layout(123456));
    assert_ne!(layout(123456), layout(123457));
}

#[test]
fn print_course_times() {
    for id in 0..COURSE_COUNT {
        if id == LAB || id == SURVIVE {
            continue;
        }
        let c = Course::new(id, 0);
        let w = autopilot(&c, id, 0, 12_000, false);
        let s = autopilot(&c, id, 0, 12_000, true);
        let walk_time = w.ticks as f32 * DT;
        let skilled_time = s.ticks as f32 * DT;
        assert_eq!(w.cp, c.gates.len() - 1);
        assert_eq!(s.cp, c.gates.len() - 1);
        assert!(
            skilled_time <= TARGETS[id][0],
            "course {id} skilled {skilled_time:.2}s misses gold {:?}",
            TARGETS[id]
        );
        assert!(
            walk_time <= TARGETS[id][2],
            "course {id} walk {walk_time:.2}s misses bronze {:?}",
            TARGETS[id]
        );
        println!(
            "{:2} {:12} walk {:6.2}s  slide {:6.2}s  targets {:?}",
            id, NAMES[id], walk_time, skilled_time, TARGETS[id]
        );
    }
}

fn glide_input() -> Input {
    Input {
        slide: true,
        held: true,
        ..Default::default()
    }
}

fn wall_test_course(length: f32) -> Course {
    let mut c = Course {
        void: -50.,
        ..Default::default()
    };
    // Tall wall occupying x in [0, 1.5], y in [-10, 10], z in [0, length].
    c.decks.push(Deck {
        origin: vec3(0.75, 10., 0.),
        dir: Vec3::Z,
        width: 1.5,
        length,
        grade: 0.,
        depth: 20.,
    });
    c
}

fn gliding_run(z: f32, speed: f32) -> Run {
    let mut r = Run::start();
    r.ticks = 1;
    r.ground = None;
    r.pos = vec3(-RADIUS - 0.01, 0., z);
    r.velocity = Vec3::Z * speed;
    r
}

#[test]
fn solid_boxes_block_faces_ends_and_corners() {
    let mut c = Course {
        void: -50.,
        ..Default::default()
    };
    let d = Deck {
        origin: vec3(0., 2., 0.),
        dir: Vec3::Z,
        width: 4.,
        length: 4.,
        grade: 0.,
        depth: 1.,
    };
    c.decks.push(d);

    let top = d.point(0., 2.);
    let (n, pen, face) = d
        .sphere_contact(top + Vec3::Y * (RADIUS - 0.05), RADIUS)
        .unwrap();
    assert!(n.y > 0.99 && face && (pen - 0.05).abs() < 1e-3);

    let bottom = top - Vec3::Y * d.depth;
    let (n, pen, face) = d
        .sphere_contact(bottom - Vec3::Y * (RADIUS - 0.05), RADIUS)
        .unwrap();
    assert!(n.y < -0.99 && face && (pen - 0.05).abs() < 1e-3);

    let mid = d.origin + d.along() * 2. + d.normal() * (-0.5);
    let (n, pen, face) = d
        .sphere_contact(mid - d.across() * (d.width / 2. + RADIUS - 0.05), RADIUS)
        .unwrap();
    assert!(n.x < -0.99 && face && (pen - 0.05).abs() < 1e-3);

    let front = d.origin + d.normal() * (-0.5);
    let (n, pen, face) = d
        .sphere_contact(front - d.along() * (RADIUS - 0.05), RADIUS)
        .unwrap();
    assert!(n.z < -0.99 && face && (pen - 0.05).abs() < 1e-3);

    let corner =
        d.origin + d.across() * (-d.width / 2. - 0.1) + d.along() * (-0.1) + d.normal() * (-0.5);
    let (n, pen, face) = d.sphere_contact(corner, RADIUS).unwrap();
    assert!(!face);
    assert!(n.x < -0.7 && n.z < -0.7 && n.y.abs() < 1e-3, "{n:?}");
    assert!((pen - (RADIUS - 0.02_f32.sqrt())).abs() < 1e-3, "{pen}");

    // Integration: a capsule pushed into the side cannot pass through it.
    let mut r = Run::start();
    r.ticks = 1;
    r.ground = None;
    r.pos = vec3(-2.36, 0.8, 2.);
    r.velocity = vec3(12., 0., 0.);
    for _ in 0..18 {
        r.step(&c, Input::default());
    }
    assert!(r.pos.x <= -2. - RADIUS + 0.002, "{:?}", r.pos);
    assert!(r.velocity.x <= 0.01);

    // Pushed into the front end.
    let mut r = Run::start();
    r.ticks = 1;
    r.ground = None;
    r.pos = vec3(0., 0.8, -0.36);
    r.velocity = vec3(0., 0., 12.);
    for _ in 0..18 {
        r.step(&c, Input::default());
    }
    assert!(r.pos.z <= -RADIUS + 0.002, "{:?}", r.pos);
    assert!(r.velocity.z <= 0.01);

    // Jumping up into the underside stops the capsule below the slab.
    let mut r = Run::start();
    r.ticks = 1;
    r.ground = None;
    r.pos = vec3(0., -1.2, 2.);
    r.velocity = Vec3::Y * 14.;
    let mut highest = r.pos.y;
    for _ in 0..40 {
        r.step(&c, Input::default());
        highest = highest.max(r.pos.y);
    }
    assert!(highest <= -0.78, "tunnelled through underside at {highest}");
    assert!(highest > -1.1);
}

#[test]
fn wall_glide_conserves_momentum_without_injection() {
    let c = wall_test_course(100.);
    let mut r = gliding_run(2., 12.);
    let mut max_speed = 0f32;
    for tick in 0..90 {
        r.step(&c, glide_input());
        assert!(r.wall_glide, "lost wall at tick {tick}");
        max_speed = max_speed.max(r.velocity.length());
    }
    assert!((r.pos.x + RADIUS).abs() < 0.03, "left wall: {:?}", r.pos);
    assert!((r.velocity.z - 12.).abs() < 0.02, "{:?}", r.velocity);
    assert!(r.velocity.y.abs() < 0.05);
    assert!(max_speed <= 12.02, "speed injected: {max_speed}");
    assert!(r.cues.contains(&Cue::Glide));
    assert!(r.velocity.x.abs() < 0.02);

    // Releasing Shift drops off the wall under gravity.
    let mut r = gliding_run(2., 12.);
    for _ in 0..20 {
        r.step(&c, glide_input());
    }
    assert!(r.wall_glide);
    r.step(
        &c,
        Input {
            movement: Vec2::Y,
            slide: false,
            held: true,
            ..Default::default()
        },
    );
    assert!(!r.wall_glide);
    assert!(r.velocity.y < 0.);

    // Jumping kicks away from the wall and ends the glide.
    let mut r = gliding_run(2., 12.);
    for _ in 0..20 {
        r.step(&c, glide_input());
    }
    r.step(
        &c,
        Input {
            movement: Vec2::Y,
            slide: true,
            jump: true,
            held: true,
            pressed: true,
        },
    );
    assert!(!r.wall_glide);
    assert_eq!(r.message, "WALL KICK");
    assert!(r.velocity.x < -10., "{:?}", r.velocity);
    assert!(r.velocity.y > 11.);

    // Too slow to attach, and no automatic acceleration up to the minimum.
    let mut r = gliding_run(2., 5.);
    for _ in 0..30 {
        r.step(&c, glide_input());
    }
    assert!(!r.wall_glide);
    assert!(r.velocity.x.hypot(r.velocity.z) <= 5.05);

    // Running off the end of a short wall leaves the glide behind.
    let short = wall_test_course(8.);
    let mut r = gliding_run(6.5, 12.);
    let mut saw_glide = false;
    for _ in 0..90 {
        r.step(&short, glide_input());
        saw_glide |= r.wall_glide;
    }
    assert!(saw_glide);
    assert!(!r.wall_glide);
    assert!(r.pos.z > 8.);
}

#[test]
fn wall_glide_starts_from_ground_and_responds_to_look() {
    let mut c = Course {
        void: -50.,
        ..Default::default()
    };
    // A short floor next to a tall wall: gliding should start directly from a
    // grounded slide instead of requiring a wall jump first.
    c.decks.push(Deck {
        origin: vec3(-2., 0., 0.),
        dir: Vec3::Z,
        width: 4.,
        length: 8.,
        grade: 0.,
        depth: 1.,
    });
    c.decks.push(Deck {
        origin: vec3(0.75, 10., 0.),
        dir: Vec3::Z,
        width: 1.5,
        length: 100.,
        grade: 0.,
        depth: 20.,
    });
    let mut r = Run::start();
    r.ticks = 1;
    r.ground = Some(0);
    r.pos = vec3(-RADIUS - 0.02, 0., 1.);
    r.velocity = Vec3::Z * 12.;
    r.step(&c, glide_input());
    assert!(
        r.wall_glide,
        "grounded slide beside a wall should enter wall glide without jumping"
    );
    let speed = r.velocity.length();

    // Looking up tilts the glide up the wall while conserving speed.
    r.pitch = 0.8;
    let start_y = r.pos.y;
    for tick in 0..90 {
        r.step(&c, glide_input());
        assert!(r.wall_glide, "lost wall while climbing at tick {tick}");
        assert!(
            (r.velocity.length() - speed).abs() < 0.05,
            "climbing changed speed: {speed} -> {}",
            r.velocity.length()
        );
    }
    assert!(
        r.pos.y > start_y + 2.,
        "looking up should climb the wall: {start_y} -> {}",
        r.pos.y
    );
    assert!(r.velocity.y > 2., "no upward velocity: {:?}", r.velocity);

    // Looking down dives back down the wall without injecting or losing speed.
    let high = r.pos.y;
    r.pitch = -0.8;
    for tick in 0..90 {
        r.step(&c, glide_input());
        assert!(r.wall_glide, "lost wall while diving at tick {tick}");
        assert!(
            (r.velocity.length() - speed).abs() < 0.05,
            "diving changed speed: {speed} -> {}",
            r.velocity.length()
        );
    }
    assert!(
        r.pos.y < high - 2.5,
        "looking down should dive: {high} -> {}",
        r.pos.y
    );
    assert!(r.velocity.y < -2., "no downward velocity: {:?}", r.velocity);
}

#[test]
fn high_wire_is_long_and_keeps_glide_speed() {
    let c = Course::new(WALL_RUN, 0);
    let wall = c.decks.iter().find(|d| d.depth > 2.).unwrap();
    assert!(wall.length >= 100., "wall is too short: {}", wall.length);
    assert!(wall.depth >= 20., "wall is too shallow: {}", wall.depth);

    let mut r = Run::start();
    let mut pilot = Pilot::new(&c, WALL_RUN, true);
    let (mut glides, mut first, mut last, mut max_speed) = (0u32, 0f32, 0f32, 0f32);
    let mut was_gliding = false;
    for _ in 0..3000 {
        let input = pilot.input(&c, &mut r);
        r.step(&c, input);
        if r.wall_glide {
            let hspeed = r.velocity.x.hypot(r.velocity.z);
            if !was_gliding {
                first = hspeed;
            }
            last = hspeed;
            max_speed = max_speed.max(hspeed);
            glides += 1;
        }
        was_gliding = r.wall_glide;
        if r.finished {
            break;
        }
    }
    assert!(r.finished && r.cp == c.gates.len() - 1);
    assert!(glides > 250, "only glided {glides} ticks");
    assert!(first >= WALL_MIN_SPEED);
    assert!((last - first).abs() < first * 0.01, "{first} -> {last}");
    assert!(max_speed <= first * 1.01, "speed injected: {max_speed}");
}

#[test]
fn hairpin_rides_curve_and_reverses_direction() {
    let c = Course::new(HAIRPIN, 0);
    let bend = c.bend.expect("hairpin has a curved wall");
    assert!((bend.end - bend.start - std::f32::consts::PI).abs() < 1e-4);

    // The curved slab is solid on both faces.
    let y = bend.top - 1.;
    let outer = bend.radius + bend.thickness;
    let inside = bend.point(0.4, bend.radius - RADIUS + 0.05, y);
    let (n, pen) = bend.sphere_contact(inside, RADIUS).unwrap();
    let radial = vec3(0.4_f32.cos(), 0., 0.4_f32.sin());
    assert!(n.dot(-radial) > 0.999 && (pen - 0.05).abs() < 1e-3);
    let outside = bend.point(0.4, outer + RADIUS - 0.05, y);
    let (n, pen) = bend.sphere_contact(outside, RADIUS).unwrap();
    assert!(n.dot(radial) > 0.999 && (pen - 0.05).abs() < 1e-3);

    let mut r = Run::start();
    let mut pilot = Pilot::new(&c, HAIRPIN, true);
    let (mut glides, mut max_speed) = (0u32, 0f32);
    let (mut first, mut last) = (Vec3::ZERO, Vec3::ZERO);
    let mut was_gliding = false;
    for _ in 0..3000 {
        let input = pilot.input(&c, &mut r);
        r.step(&c, input);
        if r.wall_glide {
            let hspeed = r.velocity.x.hypot(r.velocity.z);
            if !was_gliding {
                first = r.velocity;
            }
            last = r.velocity;
            max_speed = max_speed.max(hspeed);
            glides += 1;
        }
        was_gliding = r.wall_glide;
        if r.finished {
            break;
        }
    }
    assert!(r.finished && r.cp == c.gates.len() - 1);
    assert!(glides > 150, "only glided {glides} ticks");
    assert!(first.z > 15., "entry {first:?}");
    assert!(last.z < -15., "did not turn around: {last:?}");
    let fh = vec2(first.x, first.z).normalize();
    let lh = vec2(last.x, last.z).normalize();
    assert!(fh.dot(lh) < -0.95, "turn was not 180 degrees");
    assert!(
        last.length() >= first.length() * 0.95,
        "lost speed on bend: {} -> {}",
        first.length(),
        last.length()
    );
    assert!(max_speed <= first.length() * 1.02, "speed injected");
}

#[test]
fn gates_use_yaw_frame_and_must_be_reached_in_order() {
    let mut c = Course {
        void: -50.,
        ..Default::default()
    };
    c.decks.push(Deck {
        origin: vec3(0., 0., -40.),
        dir: Vec3::Z,
        width: 40.,
        length: 80.,
        grade: 0.,
        depth: 1.,
    });
    c.gates = vec![
        Gate {
            pos: vec3(-10., 0., 0.),
            width: 4.,
            yaw: 0.,
            finish: false,
        },
        Gate {
            pos: vec3(10., 0., 0.),
            width: 4.,
            yaw: 0.,
            finish: false,
        },
        Gate {
            pos: vec3(0., 0., 20.),
            width: 6.,
            yaw: std::f32::consts::FRAC_PI_2,
            finish: true,
        },
    ];

    let at = |c: &Course, pos: Vec3| {
        let mut r = Run::start();
        r.ticks = 1;
        r.pos = pos;
        r.step(c, Input::default());
        r
    };

    // Skipping ahead to the second gate or the finish does nothing.
    let r = at(&c, vec3(10., 0., 0.));
    assert_eq!(r.cp, 0);
    assert!(!r.finished);
    let r = at(&c, vec3(0., 0., 20.));
    assert_eq!(r.cp, 0);
    assert!(!r.finished);

    // The rotated finish gate accepts points along its own width axis (Z),
    // not points that an axis-aligned test would have accepted.
    let mut r = Run::start();
    r.ticks = 1;
    r.cp = 2;
    r.pos = vec3(3.1, 0., 20.);
    r.step(&c, Input::default());
    assert!(!r.finished, "off-axis finish should not count");
    r.cp = 2;
    r.pos = vec3(0., 0., 23.);
    r.step(&c, Input::default());
    assert!(r.finished, "on-axis finish should count");

    // Ordered checkpoints complete the run.
    let mut r = Run::start();
    r.ticks = 1;
    r.pos = vec3(-10., 0., 0.);
    r.step(&c, Input::default());
    assert_eq!(r.cp, 1);
    r.pos = vec3(10., 0., 0.);
    r.step(&c, Input::default());
    assert_eq!(r.cp, 2);
    r.pos = vec3(0., 0., 20.);
    r.step(&c, Input::default());
    assert!(r.finished);
}

#[test]
fn survival_generates_endless_track_and_purge_accelerates() {
    let mut c = Course::new(SURVIVE, 0);
    assert!(c.survival);
    assert!(c.gates.is_empty(), "survival should not use checkpoints");
    let start_decks = c.decks.len();
    assert!(c.survival_edge.y < -190.);
    assert!(c.survival_edge.y > -320.);
    assert!(c.decks.iter().any(|d| d.grade > 0.));
    c.extend_survival(-1200.);
    assert!(c.decks.len() > start_decks);
    assert!(c.survival_edge.y < -1270.);
    assert!(
        c.decks.iter().any(|d| d.depth >= 15.),
        "survival uses wall rides"
    );
    assert!(!c.bends.is_empty(), "survival uses 180-degree bends");
    // The erase boundary ramps fast early, then flattens toward 100 m/s.
    assert!((c.purge_speed(0.) - 6.5).abs() < 0.01);
    assert!((c.purge_speed(30.) - 29.8).abs() < 0.3);
    assert!((c.purge_speed(60.) - 47.2).abs() < 0.4);
    assert!((c.purge_speed(240.) - 90.5).abs() < 0.3);
    assert!(c.purge_speed(2000.) > 99.9);
    assert!(c.erase_y(1.) < c.erase_y(0.));
    assert!(c.erase_y(600.) < c.erase_y(240.));
}

#[test]
fn survival_ends_when_caught_or_after_falling() {
    let c = Course::new(SURVIVE, 0);
    let mut caught = Run::start();
    caught.ticks = 12_000;
    caught.step(&c, walk());
    assert!(
        caught.finished && caught.caught,
        "should be caught by the erase"
    );

    let mut fell = Run::start();
    fell.pos = vec3(0., c.void - 1., 20.);
    fell.ground = None;
    fell.step(&c, walk());
    assert!(
        fell.finished && !fell.caught,
        "falling should end the survival run"
    );
    assert!(fell.ticks < 100);

    // Falling a long way is allowed so big shortcuts can land on lower track,
    // but dropping past the fall cap still ends the run even with deep track
    // already streamed ahead.
    let mut deep = Course::new(SURVIVE, 0);
    deep.extend_survival(-3000.);
    let mut dropping = Run::start();
    dropping.pos = vec3(0., -(SURVIVE_FALL_DEPTH - 20.), 20.);
    dropping.ground = None;
    dropping.step(&deep, walk());
    assert!(!dropping.finished, "shortcut drop should be allowed");

    let mut dropped = Run::start();
    dropped.pos = vec3(0., -SURVIVE_FALL_DEPTH - 2., 20.);
    dropped.ground = None;
    dropped.step(&deep, walk());
    assert!(dropped.finished && !dropped.caught);
}

#[test]
fn survival_track_is_rideable_by_the_bot() {
    let mut c = Course::new(SURVIVE, 0);
    c.extend_survival(-900.);
    let mut r = Run::start();
    let mut pilot = Pilot::new(&c, SURVIVE, true);
    for _ in 0..1400 {
        let input = pilot.input(&c, &mut r);
        r.step(&c, input);
        if !r.finished {
            c.extend_survival(r.track_depth);
        }
        assert!(!r.finished, "survival bot ended at {:?} cp {}", r.pos, r.cp);
    }
    assert!(r.pos.y < -40., "bot should keep descending");
}

#[test]
fn survival_seeds_vary_and_include_curves() {
    let mut layouts = std::collections::HashSet::new();
    for seed in 0..12 {
        let mut c = Course::new(SURVIVE, seed);
        c.extend_survival(-700.);
        assert!(c.gates.is_empty(), "survival has no checkpoints");
        assert!(
            c.decks.iter().any(|d| d.depth >= 15.),
            "seed {seed} should include wall rides"
        );
        assert!(
            !c.bends.is_empty(),
            "seed {seed} should include 180-degree bends"
        );
        assert!(!c.decks.is_empty());
        let sig: Vec<u32> = c
            .decks
            .iter()
            .take(20)
            .map(|d| {
                (d.origin.x * 100.) as i32 as u32
                    ^ (((d.origin.y * 100.) as i32 as u32) << 8)
                    ^ (((d.origin.z * 100.) as i32 as u32) << 16)
            })
            .collect();
        layouts.insert(sig);
    }
    assert_eq!(layouts.len(), 12, "seeds should generate different tracks");
}

#[test]
fn survival_trim_keeps_active_track_bounded() {
    let mut c = Course::new(SURVIVE, 3);
    let mut depth = 0f32;
    let mut max_decks = 0usize;
    let mut max_bends = 0usize;
    for _ in 0..800 {
        depth -= 3.;
        assert!(c.trim_survival(depth + 4.) <= c.decks.len());
        c.extend_survival(depth);
        max_decks = max_decks.max(c.decks.len());
        max_bends = max_bends.max(c.bends.len());
    }
    assert!(
        max_decks < 400,
        "active deck set should stay bounded, peaked at {max_decks}"
    );
    assert!(
        max_bends < 12,
        "active bend set should stay bounded, peaked at {max_bends}"
    );
}

#[test]
fn survival_hairpin_is_rideable_by_the_bot() {
    let mut c = Course::new(SURVIVE, 15);
    c.extend_survival(-900.);
    let bend = *c
        .bends
        .first()
        .expect("seed 15 starts with a hairpin section");
    let mut r = Run::start();
    let mut pilot = Pilot::new(&c, SURVIVE, true);
    let (mut glides, mut reversed_at_end) = (0u32, false);
    for _ in 0..1200 {
        let input = pilot.input(&c, &mut r);
        r.step(&c, input);
        if r.wall_glide {
            glides += 1;
        }
        if r.pos.x < bend.center.x && r.ground.is_some() && r.velocity.z < -15. {
            reversed_at_end = true;
            break;
        }
        assert!(
            !r.finished,
            "bot ended during survival hairpin at {:?}",
            r.pos
        );
    }
    assert!(glides > 150, "only glided {glides} ticks around the bend");
    assert!(
        reversed_at_end,
        "bot did not exit the hairpin on the reversed leg"
    );
}

#[test]
fn survival_stays_safe_on_track_above_the_erase_boundary() {
    let c = Course::new(SURVIVE, 0);
    // Pick a steep ramp whose top is above some erase height while its lower
    // end is still below it, so the ramp piece is still present.
    let idx = c
        .decks
        .iter()
        .position(|d| d.grade > 0.3 && d.point(0., 0.).y - deck_anchor_y(*d) > 4.)
        .expect("survival has a descending ramp");
    let d = c.decks[idx];
    let cutoff = (d.point(0., 0.).y + deck_anchor_y(d)) * 0.5;
    let mut ticks = 0u32;
    while c.erase_y((ticks + 1) as f32 * DT) > cutoff {
        ticks += 1;
    }
    let mut r = Run::start();
    r.ticks = ticks;
    r.pos = d.point(0., d.length * 0.25);
    r.ground = Some(idx);
    r.ground_normal = d.normal();
    r.velocity = d.dir * 8.;
    assert!(
        r.pos.y > c.erase_y((r.ticks + 1) as f32 * DT),
        "test setup should put the rider above the height boundary"
    );
    for _ in 0..8 {
        r.step(&c, Input::default());
        assert!(
            !r.finished,
            "alive rider on a visible ramp was killed at {:?}",
            r.pos
        );
    }
    assert_eq!(r.ground, Some(idx));
}

#[test]
fn right_side_walls_glide_and_spawn_in_survival() {
    // Tall wall on the RIGHT side (-X when looking along +Z): x in [-1.5, 0].
    let mut c = Course {
        void: -50.,
        ..Default::default()
    };
    c.decks.push(Deck {
        origin: vec3(-0.75, 10., 0.),
        dir: Vec3::Z,
        width: 1.5,
        length: 100.,
        grade: 0.,
        depth: 20.,
    });
    let mut r = Run::start();
    r.ticks = 1;
    r.ground = None;
    r.pos = vec3(RADIUS + 0.01, 0., 2.);
    r.velocity = Vec3::Z * 12.;
    for tick in 0..90 {
        r.step(&c, glide_input());
        assert!(r.wall_glide, "lost right-side wall at tick {tick}");
        assert!(r.wall_normal.x > 0.99, "expected +X normal: {:?}", r.wall_normal);
    }
    assert!((r.velocity.z - 12.).abs() < 0.02);
    // Kicking off a right-side wall pushes toward +X (left, away from wall).
    r.step(
        &c,
        Input {
            movement: Vec2::Y,
            slide: true,
            jump: true,
            held: true,
            pressed: true,
        },
    );
    assert!(!r.wall_glide);
    assert!(r.velocity.x > 10., "expected kick toward +X: {:?}", r.velocity);

    // Survival should spawn flat orange gliding walls on both left and right sides.
    let (mut saw_left, mut saw_right) = (false, false);
    for seed in 0..16 {
        let mut sc = Course::new(SURVIVE, seed);
        sc.extend_survival(-1400.);
        for i in 1..sc.decks.len() {
            let wall = sc.decks[i];
            if wall.depth >= 15. {
                let pad = sc.decks[i - 1];
                let side = (wall.origin - pad.origin).dot(wall.across());
                if side > 0. {
                    saw_left = true;
                } else {
                    saw_right = true;
                }
            }
        }
    }
    assert!(saw_left && saw_right, "left={saw_left} right={saw_right}");
}
