pub use kinetic::{ai, course, game};
mod sound;
mod view;

use course::{COURSE_COUNT, Course, LAB, SURVIVE};
use game::{DT, Input, Run};
use macroquad::prelude::*;
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use view::Action;

#[derive(Default, Serialize, Deserialize)]
struct Record {
    ticks: u32,
    samples: Vec<[f32; 3]>,
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Profile {
    sens: f32,
    fov: f32,
    render_dist: f32,
    ghost: bool,
    keys: bool,
    audio: bool,
    records: Vec<Record>,
    seed: u32,
    generated: std::collections::BTreeMap<u32, Record>,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            sens: 1.,
            fov: 78.,
            render_dist: 320.,
            ghost: true,
            keys: true,
            audio: true,
            records: (0..COURSE_COUNT).map(|_| Record::default()).collect(),
            seed: 42,
            generated: Default::default(),
        }
    }
}
impl Profile {
    fn record(&self, id: usize) -> Option<&Record> {
        if id == LAB {
            self.generated.get(&self.seed)
        } else {
            self.records.get(id)
        }
    }
    fn record_mut(&mut self, id: usize) -> &mut Record {
        if id == LAB {
            self.generated.entry(self.seed).or_default()
        } else {
            &mut self.records[id]
        }
    }
    fn path() -> PathBuf {
        std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("kinetic/profile.json")
    }
    fn decode(bytes: &[u8]) -> Self {
        let mut profile: Self = serde_json::from_slice(bytes).unwrap_or_default();
        profile.records.resize_with(COURSE_COUNT, Record::default);
        profile
    }
    fn load() -> Self {
        fs::read(Self::path())
            .map(|b| Self::decode(&b))
            .unwrap_or_default()
    }
    fn save(&self) {
        let path = Self::path();
        let tmp = path.with_extension("tmp");
        let result = fs::create_dir_all(path.parent().unwrap())
            .and_then(|_| fs::write(&tmp, serde_json::to_vec(self)?))
            .and_then(|_| fs::rename(tmp, path));
        if let Err(e) = result {
            eprintln!("Could not save profile: {e}");
        }
    }
}

#[test]
fn legacy_records_survive_and_seeds_are_independent() {
    let mut old = Profile::default();
    old.records.truncate(4);
    old.records[2].ticks = 1450;
    let mut data = serde_json::to_value(old).unwrap();
    data.as_object_mut().unwrap().remove("generated");
    data.as_object_mut().unwrap().remove("seed");
    let mut p = Profile::decode(&serde_json::to_vec(&data).unwrap());
    p.seed = 41;
    p.record_mut(LAB).ticks = 3500;
    p.seed = 42;
    assert!(p.record(LAB).is_none());
    let mut p = Profile::decode(&serde_json::to_vec(&p).unwrap());
    p.seed = 41;
    assert_eq!(p.record(LAB).unwrap().ticks, 3500);
    assert_eq!(p.record(2).unwrap().ticks, 1450);
    assert_eq!(p.record(6).unwrap().ticks, 0);
}

fn next_course(id: usize) -> usize {
    (id + 1) % COURSE_COUNT
}
fn fresh_survival_seed() -> u32 {
    macroquad::rand::gen_range(0u32, 1_000_000)
}

#[test]
fn course_navigation_wraps_without_panicking() {
    assert_eq!(next_course(0), 1);
    assert_eq!(next_course(course::HAIRPIN), SURVIVE);
    assert_eq!(next_course(COURSE_COUNT - 1), 0);
    for id in 0..COURSE_COUNT {
        let _ = Course::new(id, 0);
    }
}

fn axis(neg: KeyCode, pos: KeyCode) -> f32 {
    is_key_down(pos) as i32 as f32 - is_key_down(neg) as i32 as f32
}
fn config() -> Conf {
    Conf {
        window_title: "KINETIC | Parkour".into(),
        window_width: 1280,
        window_height: 720,
        sample_count: 0,
        platform: macroquad::miniquad::conf::Platform {
            swap_interval: Some(1),
            ..Default::default()
        },
        ..Default::default()
    }
}

#[macroquad::main(config)]
async fn main() {
    use KeyCode::*;
    let entropy = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x5AFE_1234);
    macroquad::rand::srand(entropy ^ (u64::from(std::process::id()) << 32));
    let mut audio = sound::Audio::new().await;
    let mut renderer = view::Renderer::new();
    let mut profile = Profile::load();
    let mut id = 0;
    let mut course = Course::new(id, profile.seed);
    let mut seed_edit: Option<String> = None;
    let mut run = Run::start();
    let mut playing = false;
    let mut settings = false;
    let mut confirm = false;
    let mut new_pb = false;
    let mut lag = 0.;
    let mut input = Input::default();
    let mut bot_brain: Option<ai::Brain> = None;
    let mut bot_state = ai::BotState::default();
    let mut bot_playing = false;
    let mut demo_rec = ai::DemoRecorder::default();
    let mut run_seed = profile.seed;
    let mut frame_start = std::time::Instant::now();
    loop {
        let dt = get_frame_time().min(0.1);
        let was_playing = playing;
        if let Some(text) = &mut seed_edit {
            while let Some(ch) = get_char_pressed() {
                if ch.is_ascii_digit() && text.len() < 6 {
                    text.push(ch);
                }
            }
            if is_key_pressed(Backspace) {
                text.pop();
            }
            if is_key_pressed(Escape) {
                seed_edit = None;
            } else if is_key_pressed(Enter)
                && let Ok(seed) = text.parse()
            {
                profile.seed = seed;
                profile.save();
                course = Course::new(LAB, seed);
                run = Run::start();
                seed_edit = None;
            }
            renderer.scene(&course, &run, &profile, id, true, 1.);
            if let Some(text) = &seed_edit {
                view::seed_entry(text);
            }
            next_frame().await;
            continue;
        }
        if is_key_pressed(M) {
            profile.audio = !profile.audio;
            profile.save();
        }
        if is_key_pressed(Escape) {
            if settings {
                settings = false;
                confirm = false;
                profile.save();
            } else if run.finished {
                if id == SURVIVE {
                    course = Course::new(id, fresh_survival_seed());
                }
                run = Run::start();
            } else {
                playing = !playing;
                if !playing {
                    bot_playing = false;
                }
            }
        }
        let mut action = None;
        if !settings {
            if !playing
                && let Some(n) = [Key1, Key2, Key3, Key4, Key5, Key6, Key7, Key8, Key9, Key0]
                .iter()
                .position(|k| is_key_pressed(*k))
            {
                action = Some(Action::Select(n));
            } else if id == LAB && is_key_pressed(N) {
                action = Some(Action::Shuffle);
            } else if is_key_pressed(B) {
                if bot_playing {
                    bot_playing = false;
                } else {
                    let loaded = ai::Brain::load("brain.json").or_else(|e| {
                        serde_json::from_slice::<ai::Brain>(include_bytes!("../brain.json"))
                            .ok()
                            .filter(|b| b.weights.len() == ai::PARAM_COUNT)
                            .ok_or(e)
                    });
                    match loaded {
                        Ok(b) => {
                            id = SURVIVE;
                            course = Course::new(SURVIVE, fresh_survival_seed());
                            run = Run::start();
                            bot_brain = Some(b);
                            bot_state.reset();
                            bot_playing = true;
                            playing = true;
                            input = Input::default();
                            lag = 0.;
                            println!("[BOT] watching brain.json play SURVIVE (press B to stop)");
                        }
                        Err(e) => eprintln!("[BOT] could not load brain.json: {e}"),
                    }
                }
            } else if !playing && is_key_pressed(V) {
                action = Some(Action::Select(SURVIVE));
            } else if id == SURVIVE && is_key_pressed(F9) {
                if demo_rec.active {
                    let depth = (-run.track_depth).max(0.);
                    if let Ok(Some(n)) =
                        demo_rec.flush_jsonl("demos.jsonl", run_seed, run.ticks, depth)
                    {
                        println!("[DEMO] saved {n} samples ({depth:.1}m) -> demos.jsonl");
                    }
                    demo_rec.active = false;
                    println!("[DEMO] recording OFF");
                } else {
                    demo_rec.reset_run();
                    demo_rec.active = true;
                    println!("[DEMO] recording ON (press F9 again or finish run to save -> demos.jsonl)");
                }
            } else if is_key_pressed(R) {
                if id == SURVIVE {
                    if demo_rec.active {
                        let depth = (-run.track_depth).max(0.);
                        if let Ok(Some(n)) =
                            demo_rec.flush_jsonl("demos.jsonl", run_seed, run.ticks, depth)
                        {
                            println!("[DEMO] saved {n} samples ({depth:.1}m) -> demos.jsonl");
                        }
                    }
                    run_seed = fresh_survival_seed();
                    course = Course::new(id, run_seed);
                }
                run = Run::start();
                bot_state.reset();
                demo_rec.reset_run();
                playing = true;
                input = Input::default();
                lag = 0.;
            } else if !playing && is_key_pressed(Enter) {
                action = Some(if run.finished && id != SURVIVE {
                    Action::Next
                } else {
                    Action::Play
                });
            } else if playing && id != SURVIVE && is_key_pressed(T) {
                run.respawn(&course);
            }
        }
        if playing && was_playing {
            let using_bot = bot_playing && id == SURVIVE && bot_brain.is_some();
            if !using_bot {
                let delta = mouse_delta_position()
                    * vec2(screen_width(), screen_height())
                    * 0.0011
                    * profile.sens;
                run.yaw += delta.x + axis(E, Q) * dt * 2.2;
                run.pitch = (run.pitch + delta.y + axis(Down, Up) * dt * 1.6).clamp(-1.48, 1.48);
                input.movement = vec2(axis(A, D), axis(S, W));
                input.jump |= is_key_pressed(Space);
                input.held = is_key_down(Space);
                input.pressed |= is_key_pressed(LeftShift) || is_key_pressed(RightShift);
                input.slide = is_key_down(LeftShift) || is_key_down(RightShift);
            }
            lag += dt;
            while lag >= DT {
                if using_bot
                    && let Some(brain) = &bot_brain
                {
                    input = bot_state.next_input(brain, &course, &mut run);
                }
                run.step(&course, input);
                if demo_rec.active && !using_bot && id == SURVIVE {
                    demo_rec.record_step(&course, &run, input);
                }
                if id == SURVIVE && !run.finished {
                    let cutoff = course.erase_y(run.ticks as f32 * DT);
                    let removed = course.trim_survival(cutoff);
                    if removed > 0 {
                        if let Some(g) = run.ground {
                            run.ground = (g >= removed).then_some(g - removed);
                        }
                        bot_state.on_trim(removed);
                        demo_rec.on_trim(removed);
                    }
                    course.extend_survival(run.track_depth);
                }
                lag -= DT;
                input.jump = false;
                input.pressed = false;
                if run.finished {
                    if demo_rec.active && !using_bot && id == SURVIVE {
                        let depth = (-run.track_depth).max(0.);
                        if let Ok(Some(n)) =
                            demo_rec.flush_jsonl("demos.jsonl", run_seed, run.ticks, depth)
                        {
                            println!("[DEMO] saved {n} samples ({depth:.1}m) -> demos.jsonl");
                        }
                    }
                    let record = profile.record_mut(id);
                    new_pb = if id == SURVIVE {
                        record.ticks == 0 || run.ticks > record.ticks
                    } else {
                        record.ticks == 0 || run.ticks < record.ticks
                    };
                    if new_pb {
                        record.ticks = run.ticks;
                        if id != SURVIVE {
                            record.samples = std::mem::take(&mut run.ghost);
                        }
                        profile.save();
                    }
                    playing = false;
                    break;
                }
            }
        }
        audio.update(
            &mut run,
            &course,
            playing && input.slide,
            playing,
            profile.audio,
            dt,
        );
        renderer.set_spectate(bot_playing && id == SURVIVE && !run.finished && playing);
        renderer.scene(
            &course,
            &run,
            &profile,
            id,
            !playing && (run.ticks == 0 || run.finished),
            if playing { lag / DT } else { 1. },
        );
        if playing {
            view::hud(id, &run, &profile, &course, input);
            if demo_rec.active && id == SURVIVE && !bot_playing {
                view::rec_badge(demo_rec.samples.len());
            }
        } else {
            action =
                action.or_else(|| view::menu(id, &run, &mut profile, settings, new_pb, confirm));
        }
        match action {
            Some(Action::Seed) => {
                while get_char_pressed().is_some() {}
                seed_edit = Some(String::new());
            }
            Some(Action::Select(_) | Action::Next | Action::Shuffle) => {
                bot_playing = false;
                bot_state.reset();
                if let Some(Action::Select(n)) = action {
                    id = n;
                } else if id == LAB {
                    profile.seed =
                        (profile.seed + macroquad::rand::gen_range(1u32, 1_000_000)) % 1_000_000;
                    profile.save();
                    playing |= run.finished;
                } else {
                    id = next_course(id);
                    playing = true;
                }
                let seed = if id == SURVIVE {
                    run_seed = fresh_survival_seed();
                    run_seed
                } else {
                    profile.seed
                };
                course = Course::new(id, seed);
                run = Run::start();
                demo_rec.reset_run();
                input = Input::default();
                lag = 0.;
            }
            Some(Action::Play) => {
                if run.finished {
                    if id == SURVIVE {
                        run_seed = fresh_survival_seed();
                        course = Course::new(id, run_seed);
                    }
                    run = Run::start();
                    demo_rec.reset_run();
                }
                playing = true;
            }
            Some(Action::Settings) => {
                settings = !settings;
                confirm = false;
                profile.save();
            }
            Some(Action::Clear) => {
                if confirm {
                    profile.records.fill_with(Record::default);
                    profile.generated.clear();
                    profile.save();
                }
                confirm = !confirm;
            }
            Some(Action::Quit) => break,
            None => {}
        }
        if was_playing != playing {
            let grab = playing && !bot_playing;
            set_cursor_grab(grab);
            show_mouse(!grab);
            input = Input::default();
            lag = 0.;
        }
        // Keep fanless laptops cool: cap idle menus/pause at 30 FPS on all OSes,
        // and cap active play at 60 FPS on macOS where miniquad forces swap_interval = 0.
        let target_frame_secs = if !playing {
            1. / 30.
        } else if cfg!(target_os = "macos") {
            1. / 60.
        } else {
            0.
        };
        if target_frame_secs > 0. {
            let target = std::time::Duration::from_secs_f32(target_frame_secs);
            let elapsed = frame_start.elapsed();
            if elapsed < target {
                std::thread::sleep(target - elapsed);
            }
        }
        frame_start = std::time::Instant::now();
        next_frame().await;
    }
}
