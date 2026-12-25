use crate::{
    course::{Course, deck_anchor_y},
    game::{Cue, DT, Run},
};
use macroquad::audio::*;
use std::{collections::HashMap, f32::consts::TAU};

const RATE: u32 = 44100;
const DRILL_FAR_OGG: &[u8] = include_bytes!("../assets/drill_far.ogg");
const DRILL_CLOSE_OGG: &[u8] = include_bytes!("../assets/drill_close.ogg");
const DRILL_FAR_LEN: f32 = 17.6;

// Integrate an exponential frequency sweep, with a soft attack and decay.
fn note(t: f32, from: f32, to: f32, duration: f32, level: f32) -> f32 {
    if !(0.0..duration).contains(&t) {
        return 0.;
    }
    let k = (to / from).ln() / duration;
    let cycles = if k == 0. {
        from * t
    } else {
        from * (k * t).exp_m1() / k
    };
    let phase = TAU * cycles;
    let envelope =
        (t * 250.).min(1.) * (-5. * t / duration).exp() * ((duration - t) * 150.).min(1.);
    level * envelope * (phase.sin() + 0.065 * (3. * phase).sin())
}
fn effect(cue: Cue, t: f32, noise: f32) -> f32 {
    use Cue::*;
    let thump =
        note(t, 128., 54., 0.14, 0.12) + noise * 0.13 * (-52. * t).exp() * (t * 600.).min(1.);
    match cue {
        Step => 0.47 * thump,
        Land => thump + note(t, 77., 42., 0.22, 0.09),
        Jump => note(t, 160., 310., 0.12, 0.11) + thump * 0.35,
        Coyote => note(t, 520., 740., 0.11, 0.07),
        Vault => note(t, 340., 880., 0.17, 0.085) + thump,
        Kick => note(t, 260., 620., 0.13, 0.09) + thump,
        Glide => {
            note(t, 520., 190., 0.2, 0.075) + noise * 0.11 * (-24. * t).exp() * (t * 500.).min(1.)
        }
        Perfect => {
            note(t, 523.25, 784., 0.2, 0.09)
                + note(t - 0.03, 1046.5, 1318.5, 0.24, 0.052)
                + note(t, 160., 90., 0.16, 0.09)
        }
        Checkpoint => note(t, 587.3, 587.3, 0.18, 0.072) + note(t - 0.07, 880., 880., 0.24, 0.07),
        Fail => note(t, 220., 55., 0.42, 0.10) + note(t, 130., 42., 0.25, 0.08) + thump,
        Finish => [523.25, 659.25, 784., 1046.5]
            .into_iter()
            .enumerate()
            .map(|(i, f)| note(t - i as f32 * 0.08, f, f, 0.38, 0.078))
            .sum(),
    }
}

fn wav(duration: f32, low: f32, high: f32, mut sample: impl FnMut(f32, f32) -> f32) -> Vec<u8> {
    let count = (duration * RATE as f32) as u32;
    let mut bytes = b"RIFF".to_vec();
    bytes.extend((36 + count * 2).to_le_bytes());
    bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 2).to_le_bytes());
    bytes.extend(b"\x02\0\x10\0data");
    bytes.extend((count * 2).to_le_bytes());
    // Subtract two low-pass signals to isolate a band of noise.
    let filter = |freq: f32| 1. - (-TAU * freq / RATE as f32).exp();
    let (a, b) = (filter(low), filter(high));
    let (mut slow, mut fast) = (0., 0.);
    let mut seed = high as u32;
    for n in 0..count {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let white = seed as f32 / u32::MAX as f32 * 2. - 1.;
        slow += a * (white - slow);
        fast += b * (white - fast);
        let fade = (n.min(count - 1 - n) as f32 / 100.).min(1.);
        let value = sample(n as f32 / RATE as f32, fast - slow) * fade;
        bytes.extend(((value * 32767.) as i16).to_le_bytes());
    }
    bytes
}

pub struct Audio {
    effects: HashMap<Cue, Sound>,
    loops: Vec<(usize, Sound, f32)>,
    drill_far: Option<Sound>,
    drill_close: Option<Sound>,
    drill_close_vol: f32,
    drill_far_timer: f32,
    drill_far_playing: f32,
    was_survival: bool,
    far_rng: u32,
}
impl Audio {
    fn next_rand01(&mut self) -> f32 {
        self.far_rng = self.far_rng.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.far_rng >> 8) as f32 / (1u32 << 24) as f32
    }
    pub async fn new() -> Self {
        use Cue::*;
        let mut effects = HashMap::new();
        for cue in [
            Jump, Coyote, Vault, Kick, Perfect, Checkpoint, Finish, Step, Land, Glide, Fail,
        ] {
            let bytes = wav(
                if cue == Finish { 0.65 } else { 0.32 },
                180.,
                2400.,
                |t, n| effect(cue, t, n),
            );
            if let Ok(sound) = load_sound_from_bytes(&bytes).await {
                effects.insert(cue, sound);
            }
        }
        let mut loops = Vec::new();
        for (i, (low, high)) in [
            (140., 650.),
            (560., 2100.),
            (110., 550.),
            (850., 2800.),
            (320., 1500.),
        ]
        .into_iter()
        .enumerate()
        {
            let bytes = wav(2.7, low, high, |_, noise| noise);
            if let Ok(sound) = load_sound_from_bytes(&bytes).await {
                play_sound(
                    &sound,
                    PlaySoundParams {
                        looped: true,
                        volume: 0.,
                    },
                );
                loops.push((i, sound, 0.));
            }
        }
        let drill_far = load_sound_from_bytes(DRILL_FAR_OGG).await.ok();
        let drill_close = load_sound_from_bytes(DRILL_CLOSE_OGG).await.ok();
        if let Some(s) = &drill_close {
            play_sound(
                s,
                PlaySoundParams {
                    looped: true,
                    volume: 0.,
                },
            );
        }
        Self {
            effects,
            loops,
            drill_far,
            drill_close,
            drill_close_vol: 0.,
            drill_far_timer: 2.5,
            drill_far_playing: 0.,
            was_survival: false,
            far_rng: 0x9E37_79B9,
        }
    }
    pub fn update(
        &mut self,
        run: &mut Run,
        c: &Course,
        slide: bool,
        playing: bool,
        enabled: bool,
        dt: f32,
    ) {
        for cue in run.cues.drain(..) {
            if enabled && let Some(sound) = self.effects.get(&cue) {
                play_sound_once(sound);
            }
        }
        let speed = run.velocity.length();
        let wind = ((speed - 8.) / 36.).clamp(0., 1.);
        let scrape = if slide && run.ground.is_some() && speed > 1.5 {
            (speed / 28.).min(1.)
        } else {
            0.
        };
        let aligned = run
            .ground
            .map(|i| c.decks[i])
            .filter(|d| d.grade > 0.)
            .map_or(0., |d| run.align(d));
        let glide = if run.wall_glide {
            (speed / 24.).clamp(0., 1.)
        } else {
            0.
        };
        let mix = [
            wind * 0.14,
            wind * wind * 0.10,
            scrape * (1. - aligned) * 0.15,
            scrape * aligned * 0.10,
            glide * 0.16,
        ];
        for (idx, sound, volume) in &mut self.loops {
            let target = if enabled && playing { mix[*idx] } else { 0. };
            let tau = if *idx < 2 { 0.08 } else { 0.04 };
            let mut next = *volume + (target - *volume) * (1. - (-dt / tau).exp());
            if target == 0. && next < 0.001 {
                next = 0.;
            }
            if (next - *volume).abs() > 0.0015 || (next == 0. && *volume != 0.) {
                *volume = next;
                set_sound_volume(sound, next);
            }
        }

        // Survival sky armada audio:
        // - drill_close loops seamlessly and swells tensely as the saws close in.
        // - drill_far fires sparingly as a non-repeating colossal distant rumble.
        let active_survival = c.survival && playing && enabled && !run.finished;
        if active_survival && (!self.was_survival || run.ticks < 5) {
            self.drill_far_timer = self.drill_far_timer.min(2.5);
        }
        self.was_survival = active_survival;

        let (close_target, gap, eta) = if active_survival {
            let ref_y = run
                .ground
                .and_then(|idx| c.decks.get(idx))
                .map_or(run.pos.y, |d| deck_anchor_y(*d));
            let t = run.ticks as f32 * DT;
            let gap = (c.erase_y(t) - ref_y).max(0.);
            let eta = c.erase_eta(t, ref_y);
            let by_gap = ((42. - gap) / 38.).clamp(0., 1.);
            let by_eta = ((11. - eta) / 9.).clamp(0., 1.);
            let urgency = by_gap.max(by_eta);
            (urgency.powf(2.4) * 0.20, gap, eta)
        } else {
            (0., 0., 0.)
        };

        if let Some(close) = &self.drill_close {
            let tau = if close_target > self.drill_close_vol {
                0.28
            } else {
                0.42
            };
            let mut next = self.drill_close_vol
                + (close_target - self.drill_close_vol) * (1. - (-dt / tau).exp());
            if close_target == 0. && next < 0.001 {
                next = 0.;
            }
            if (next - self.drill_close_vol).abs() > 0.0015
                || (next == 0. && self.drill_close_vol != 0.)
            {
                self.drill_close_vol = next;
                set_sound_volume(close, next);
            }
        }

        if !active_survival {
            if self.drill_far_playing > 0. {
                if let Some(far) = &self.drill_far {
                    stop_sound(far);
                }
                self.drill_far_playing = 0.;
            }
        } else if self.drill_far_playing > 0. {
            self.drill_far_playing = (self.drill_far_playing - dt).max(0.);
        } else {
            self.drill_far_timer -= dt;
            if self.drill_far_timer <= 0. && (gap > 16. || eta > 4.0) {
                if let Some(far) = &self.drill_far {
                    let far_vol = (0.24 - ((gap - 24.).max(0.) / 120.) * 0.14).clamp(0.10, 0.24);
                    play_sound(
                        far,
                        PlaySoundParams {
                            looped: false,
                            volume: far_vol,
                        },
                    );
                    self.drill_far_playing = DRILL_FAR_LEN;
                }
                self.drill_far_timer = 22. + self.next_rand01() * 18.;
            }
        }
    }
}

#[test]
fn embedded_drill_audio_is_valid_ogg() {
    assert_eq!(&DRILL_FAR_OGG[..4], b"OggS");
    assert_eq!(&DRILL_CLOSE_OGG[..4], b"OggS");
    assert!(DRILL_FAR_OGG.len() > 10_000 && DRILL_CLOSE_OGG.len() > 10_000);
}

#[test]
fn effects_have_headroom_and_no_abrupt_edges() {
    use Cue::*;
    for cue in [
        Jump, Coyote, Vault, Kick, Perfect, Checkpoint, Finish, Step, Land, Glide, Fail,
    ] {
        let pcm = wav(0.65, 180., 2400., |t, n| effect(cue, t, n));
        let samples: Vec<_> = pcm[44..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|p| i16::from_le_bytes(*p).unsigned_abs())
            .collect();
        assert_eq!(samples[0], 0);
        assert_eq!(samples.last(), Some(&0));
        assert!((500..12000).contains(samples.iter().max().unwrap()));
    }
}
