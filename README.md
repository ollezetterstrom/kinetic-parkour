# Kinetic

Native first-person parkour time trials written in Rust with Macroquad. The game builds its levels, graphics, and sound effects in code. `original.html` is kept for reference and can be removed without affecting the build or game.

## Quick Run

```bash
# Play (build & run)
cargo run --release
# Or run the already-built binary directly
./target/release/kinetic

# Watch the trained AI play Survival: press B in-game (uses brain.json)
# Record your own fast Survival run: press V, then F9 (saves to demos.jsonl)

# Train faster/braver AI (keeps your 457m backup in brain_best.json)
./target/release/train --minutes 30 --speed-mode --demos demos_clean.jsonl --out brain_fast.json
# Activate it for B-mode
cp brain_fast.json brain.json

# Make the game yours (standalone asset checklist & tracker)
python3 asset_studio.py

# Run tests
cargo test
```

## Play

Use a recent stable Rust toolchain and run `cargo run --release`. On Linux the audio backend needs ALSA development files (`alsa-lib-devel` on Fedora or `libasound2-dev` on Debian/Ubuntu). Once built, `target/release/kinetic` runs directly.

Select a course with **1–9** and **0** for course 10, or **V** for Survival, or click it in the menu, then press **Enter**. The clock starts on your first movement, jump, or slide. Aim downhill along the turquoise chevrons. Press Shift within 140 ms of landing for an extra boost. Keep sliding across flat sections to conserve speed, or release Shift to regain running control. Gold times are tight: they reward clean lines, well-timed land-slides, vaults, and wall riding.

| Input | Action |
| --- | --- |
| WASD | Run and air-strafe |
| Mouse or Q/E and Up/Down | Look around |
| Space | Jump; hold for height, tap near a canyon wall to kick off |
| Shift | Slide; jump during a fast aligned slide to vault; hold beside a tall orange wall to wall glide |
| R / T | Restart / return to checkpoint with the clock running (no checkpoints in Survival) |
| Esc | Pause or resume; leave settings or results |
| M | Toggle audio |
| Enter after finishing | Next course or new Track Lab seed |
| N in Track Lab | Shuffle the track and reset the run |

Platforms are solid boxes: tops, sides, undersides, ends, and corners all collide. Gold gates mark checkpoints. Green gates mark the finish or a checkpoint already reached; checkpoints and the finish must be crossed in order. Settings, times, and 20 Hz replay samples are stored in `$XDG_DATA_HOME/kinetic/profile.json`, falling back to `~/.local/share/kinetic/profile.json` on Linux. Browser records are separate.

## Air control

Use WASD to bend a jump, release movement keys to coast, or steer against your travel direction to brake. Faster jumps need wider turns. For a speed boost, jump forward, release W, hold D and smoothly turn right, or use A and turn left. Let the strafe start bending your path before following with the mouse. Keep the SYNC bar gold by matching the turn. The ideal strafe points about 80 degrees away from your direction of travel. At high speed you need smaller, more precise mouse movements.

Practice on **05 Crosswind** (offset islands), **06 Pinnacle** (ascending ledges), and **07 Afterburn** (long descents and narrow transfers).

## Wall riding

Hold **Shift** beside a tall orange wall with at least 8 m/s of horizontal speed to glide along it, even straight from the ground. Contact redirects your velocity along the wall without injecting speed, so momentum is conserved. You keep camera control and can steer with WASD; there is no forced camera or scripted line. Look up to climb the wall, look down to dive, or keep level to hold your height. Release Shift to drop away, run past the end of the wall, or press Space to jump and kick off the wall. The HUD shows **WALL GLIDE** while engaged.

**09 High Wire** has a long straight wall for fast wall riding. **10 Hairpin** carries the same momentum around the inside of a 180-degree curved wall and sends you back along the reversed track. The same look-based height control works on curved bends.

## Track Lab (experimental)

Press **8**, then **Enter** to run the selected seed. Use **N** to shuffle, **R** to retry, or click **Enter Seed** in the course menu and type up to six digits to replay a shared track. Each seed has its own best time and ghost. Generated tracks combine four sections of jumps, chutes, long wall-ride walls, and occasional 180-degree hairpin bends. Every seed includes at least one wall section. Medal targets are shared across seeds, so their difficulty varies.

## Survival

Press **V** (or pick **11 SURVIVE** from the course list) for an endless descending track generated from a fresh random seed every run. Instead of a following wall, the erase is a height boundary that sweeps down from above: track pieces vanish once it passes them, and you lose only when the piece supporting you vanishes or you fall too far below the track. The fall void is far below the track, so dropping down to lower pieces to shortcut is allowed. The erase ramps from 6.5 m/s up to 100 m/s, so speed and a clean line matter. Track pieces only stay loaded near the action, keeping high-speed runs smooth. The generated route mixes island hops, chutes, long wall rides, and 180-degree hairpin bends. Your longest survival time is saved.

## Development

`src/course.rs` defines track geometry and medal targets. `src/game.rs` handles movement, solid collision, wall gliding, and timing at 120 Hz. `src/view.rs` draws the world and UI. `src/sound.rs` synthesizes effects and loops. `src/main.rs` handles device input, audio, saves, and the game loop.

Run `cargo test` for movement, solid-collision, wall-glide, gate, survival, and audio checks, plus simulated skilled and unskilled runs through the ten timed courses, 100 Track Lab seeds, and bot runs on the endless survival track. The tests run without a display.
