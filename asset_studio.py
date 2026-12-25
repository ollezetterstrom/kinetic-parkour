#!/usr/bin/env python3
"""
Kinetic Asset Studio — Standalone Human-Craft Asset Tracker
Zero external dependencies (Python 3 stdlib only).

Run:
    python3 asset_studio.py
Opens a local studio UI in your browser and persists progress to asset_progress.json.
"""

from __future__ import annotations

import datetime as dt
import http.server
import json
import mimetypes
import os
import pathlib
import socketserver
import struct
import subprocess
import sys
import threading
import urllib.parse
import webbrowser
import zlib

ROOT = pathlib.Path(__file__).resolve().parent
PROGRESS_FILE = ROOT / "asset_progress.json"

# Every visual, UI, audio, and itch.io asset currently synthesized by AI/code in Kinetic.
# Target paths are relative to the project root.
ASSETS = [
    # --- WORLD TEXTURES ---
    {
        "id": "deck_top",
        "category": "World Textures",
        "title": "White Pad Surface & Grid",
        "path": "assets/textures/deck_top.png",
        "format": "PNG (tileable)",
        "size": "512 x 512",
        "priority": "high",
        "desc": "Flat landing pads and starting platform. Currently a solid pale ice-white quad (#eff7ff) with thin 2m blue-grey grid lines (#b2cadd). Give it tactile concrete, painted parkour tile, or brushed fiberglass grip.",
        "tips": "Keep it bright & high-contrast so it pops against dark platform sides and blue ramps. Make left/right and top/bottom edges seamless.",
        "svg": "deck_top",
    },
    {
        "id": "ramp_top",
        "category": "World Textures",
        "title": "Blue Chute Ramp & Chevrons",
        "path": "assets/textures/ramp_top.png",
        "format": "PNG (tileable)",
        "size": "512 x 512",
        "priority": "high",
        "desc": "Downhill speed chutes. Currently deep teal-blue (#145476) with 2m grid lines (#216c88) and repeating glowing mint chevrons (#47f4d7) pointing down-slope.",
        "tips": "Strong downward directional cues are crucial at 50+ m/s! You can keep chevrons baked into the texture or paint sleek arrow strips.",
        "svg": "ramp_top",
    },
    {
        "id": "deck_side",
        "category": "World Textures",
        "title": "Platform Sides, Ends & Trim",
        "path": "assets/textures/deck_side.png",
        "format": "PNG (tileable)",
        "size": "512 x 256",
        "priority": "medium",
        "desc": "Thick side walls and undersides of regular pads & ramps. Currently flat dark navy (#0c1b30), slate end caps (#415879), and a thin mint/blue side trim strip.",
        "tips": "Industrial rivets, hazard stripes, chamfered concrete, or subtle panel seams read great when flashing past platforms.",
        "svg": "deck_side",
    },
    {
        "id": "wall_face",
        "category": "World Textures",
        "title": "Orange Glide Wall",
        "path": "assets/textures/wall_face.png",
        "format": "PNG (tileable)",
        "size": "512 x 512",
        "priority": "high",
        "desc": "Tall wall-riding slabs on both left and right sides. Currently solid flat orange (#ffa500) with a darker brown-orange trim strip (#9c5b22) and blue top rail (#2685b4).",
        "tips": "Horizontal speed lines, grip panels, scuff marks, or bold industrial striping make wall-gliding feel WAY faster.",
        "svg": "wall_face",
    },
    {
        "id": "bend_face",
        "category": "World Textures",
        "title": "180° Hairpin Curved Wall",
        "path": "assets/textures/bend_face.png",
        "format": "PNG (tileable)",
        "size": "512 x 512",
        "priority": "high",
        "desc": "Inside riding face and outer back face of the curved 180-degree hairpin bends (Hairpin course & Survival). Currently solid orange inner and rust-brown outer.",
        "tips": "Can share a style with wall_face.png or feature bold curved-lane chevrons / warning markings so riders spot the 180° bend immediately.",
        "svg": "bend_face",
    },
    {
        "id": "finish_checkers",
        "category": "World Textures",
        "title": "Finish Line Checkers",
        "path": "assets/textures/finish_checkers.png",
        "format": "PNG (transparent or opaque)",
        "size": "512 x 128",
        "priority": "low",
        "desc": "Finish pad strip across timed courses (courses 1–10). Currently a simple 2-row alternating #0c1b30 / #eff7ff checkerboard.",
        "tips": "Paint a crisp checkered racing stripe or stylized goal line with subtle wear.",
        "svg": "finish_checkers",
    },
    {
        "id": "spire_side",
        "category": "World Textures",
        "title": "Distant Canyon Spires",
        "path": "assets/textures/spire_side.png",
        "format": "PNG (tileable)",
        "size": "256 x 512",
        "priority": "low",
        "desc": "80 background monolith pillars surrounding the canyon abyss below the track. Currently untextured icy blue boxes fading into fog.",
        "tips": "Keep details low-contrast/broad (windows, brutalist concrete bands, or glacial ice striations) so they sit nicely behind distant fog.",
        "svg": "spire_side",
    },

    # --- SURVIVAL SKY ARMADA ---
    {
        "id": "drone_chassis",
        "category": "Survival Sky Armada",
        "title": "Drone Hull / Chassis Texture",
        "path": "assets/armada/drone_chassis.png",
        "format": "PNG",
        "size": "512 x 512",
        "priority": "high",
        "desc": "Construction yellow/amber body (#f2a91f / #d68414) and dark gunmetal steel outrigger arms (#363b45 / #23272f) of the 136 floating Survival sky machines.",
        "tips": "Think heavy excavator / industrial caution stripes, chipped yellow paint, bolts, grime, and worn steel.",
        "svg": "drone_chassis",
    },
    {
        "id": "drone_hazards",
        "category": "Survival Sky Armada",
        "title": "Hazard Panels & Alarm Beacon",
        "path": "assets/armada/drone_hazards.png",
        "format": "PNG (with alpha)",
        "size": "256 x 256",
        "priority": "medium",
        "desc": "Pulsing orange side/visor hazard lights (#ff741c) and top rotating red alarm beacon (#ff2820) mounted on every sky drone.",
        "tips": "Paint a bright glowing core with slatted industrial cage lines or Fresnel beacon ribs.",
        "svg": "drone_hazards",
    },
    {
        "id": "saw_blade",
        "category": "Survival Sky Armada",
        "title": "Spinning Circular Saw Blade",
        "path": "assets/armada/saw_blade.png",
        "format": "PNG (transparent alpha)",
        "size": "512 x 512",
        "priority": "high",
        "desc": "Wide brushed-steel toothed saw spinning beneath half the sky armada. Currently flat vertex-colored sectors (#d8e1eb / #8894a3).",
        "tips": "Draw centered on a square transparent canvas! Radial brushed metal, aggressive directional teeth, subtle heat tint / wear on tips, dark center bolt.",
        "svg": "saw_blade",
    },
    {
        "id": "drill_bit",
        "category": "Survival Sky Armada",
        "title": "Conical Steel Drill Bit",
        "path": "assets/armada/drill_bit.png",
        "format": "PNG (tileable wrap)",
        "size": "256 x 512",
        "priority": "medium",
        "desc": "Stepped conical steel drill bit spinning beneath the other half of the armada. Currently alternating light/dark steel rings (#c4ced9 / #4b5461).",
        "tips": "Diagonal auger flutes wrapping seamlessly left-to-right look awesome when spinning around the cone!",
        "svg": "drill_bit",
    },
    {
        "id": "searchlight_beam",
        "category": "Survival Sky Armada",
        "title": "Downward Searchlight Beam",
        "path": "assets/armada/searchlight_beam.png",
        "format": "PNG (transparent alpha)",
        "size": "256 x 512",
        "priority": "low",
        "desc": "Translucent warm amber-cream spotlight cone descending from each drone (#ffde8f -> transparent).",
        "tips": "Soft vertical alpha fade with subtle volumetric dust streaks makes it look cinematic against the blue sky.",
        "svg": "searchlight_beam",
    },
    {
        "id": "erase_horizon",
        "category": "Survival Sky Armada",
        "title": "Erase Horizon Plane & Warning Rim",
        "path": "assets/armada/erase_horizon.png",
        "format": "PNG (transparent alpha)",
        "size": "512 x 512",
        "priority": "medium",
        "desc": "The descending danger sheet in Survival that deletes track pieces above it. Currently a flat translucent red-orange quad with a thin glowing rim.",
        "tips": "A laser-grid scanline, industrial warning shimmer, or subtle plasma/heatwave edge makes the erase plane feel truly terrifying.",
        "svg": "erase_horizon",
    },

    # --- SKY & ENVIRONMENT ---
    {
        "id": "sky_classic",
        "category": "Sky & Atmosphere",
        "title": "Classic Course Sky Backdrop",
        "path": "assets/sky/sky_classic.png",
        "format": "PNG / JPG",
        "size": "1920 x 1080",
        "priority": "medium",
        "desc": "Background sky for timed courses 1–10. Currently a 1-quad linear vertical gradient from #74c9f5 to #e0f5ff.",
        "tips": "Paint crisp minimalist clouds, high-altitude haze, subtle sun halo, or stylized cel-shaded atmosphere matching the clean Mirror's Edge vibe.",
        "svg": "sky_classic",
    },
    {
        "id": "sky_survival",
        "category": "Sky & Atmosphere",
        "title": "Survival Sky Backdrop",
        "path": "assets/sky/sky_survival.png",
        "format": "PNG / JPG",
        "size": "1920 x 1080",
        "priority": "medium",
        "desc": "Richer royal-blue sky for Survival mode (#3a7ce4 -> #aad6fc) designed to make the yellow/red sky armada and warm beams pop.",
        "tips": "Keep the upper sky vibrant blue and horizon bright hazy blue so the drones silhouette clearly like your reference image!",
        "svg": "sky_survival",
    },
    {
        "id": "gate_style",
        "category": "Sky & Atmosphere",
        "title": "Checkpoint & Finish Gates",
        "path": "assets/sky/gate_style.png",
        "format": "PNG",
        "size": "256 x 512",
        "priority": "low",
        "desc": "Gold checkpoint arches (#ffbc48) and green active/finish arches (#00d598) with dark anchor bases (#0c1b30).",
        "tips": "Paint sleek metallic pillars, light-strip cores, or painted chevron banners.",
        "svg": "gate_style",
    },

    # --- UI, HUD & BRANDING ---
    {
        "id": "title_logo",
        "category": "UI & Branding",
        "title": "Game Title Wordmark / Logo",
        "path": "assets/ui/title_logo.png",
        "format": "PNG (transparent alpha)",
        "size": "1024 x 256",
        "priority": "high",
        "desc": "Main menu title (currently plain default-font text 'KINETIC'). Great opportunity to give the game your own iconic identity or final name!",
        "tips": "Sharp italic/angular speed aesthetic in crisp white + mint (#47f4d7) accent works great on both dark menus and itch.io covers.",
        "svg": "title_logo",
    },
    {
        "id": "ui_font",
        "category": "UI & Branding",
        "title": "Custom Display & HUD Font",
        "path": "assets/ui/ui_font.ttf",
        "format": "TTF or OTF",
        "size": "Single font file",
        "priority": "high",
        "desc": "Currently uses Macroquad's built-in default bitmap font everywhere (menus, timer, speedometer, GAP/ETA, badges). Swapping this single file transforms the entire UI instantly!",
        "tips": "Hand-letter one yourself OR pick a clean open-license athletic/industrial font (check license allows commercial/itch use, e.g. OFL).",
        "svg": "ui_font",
    },
    {
        "id": "menu_panel",
        "category": "UI & Branding",
        "title": "Menu Sidebar & Button Frames",
        "path": "assets/ui/menu_panel.png",
        "format": "PNG (9-slice, alpha)",
        "size": "512 x 128",
        "priority": "medium",
        "desc": "Currently solid flat navy rectangles (#0c1b30) with a 3px mint vertical divider and flat hover buttons.",
        "tips": "Clean angled/chamfered corners, subtle diagonal stripe texture, or crisp thin-line technical borders look super sharp.",
        "svg": "menu_panel",
    },
    {
        "id": "crosshair",
        "category": "UI & Branding",
        "title": "Center Aim Crosshair",
        "path": "assets/ui/crosshair.png",
        "format": "PNG (transparent alpha)",
        "size": "64 x 64",
        "priority": "low",
        "desc": "Tiny center reticle (currently just a 4px black circle with a 2px white dot inside).",
        "tips": "Keep it minimal & unobtrusive with a subtle dark outline so it stays readable against both white pads and blue sky.",
        "svg": "crosshair",
    },
    {
        "id": "keycaps_atlas",
        "category": "UI & Branding",
        "title": "Key Display Icons (WASD / SHIFT / SPACE)",
        "path": "assets/ui/keycaps.png",
        "format": "PNG (transparent alpha)",
        "size": "512 x 128",
        "priority": "low",
        "desc": "Bottom-left live input overlay showing pressed keys. Currently plain flat rectangles with text.",
        "tips": "Sketch crisp active (mint) and inactive (dark navy) rounded keycap shapes.",
        "svg": "keycaps",
    },
    {
        "id": "hud_badges",
        "category": "UI & Branding",
        "title": "Action Badges (WALL GLIDE / DIVE / SYNC / REC)",
        "path": "assets/ui/hud_badges.png",
        "format": "PNG (transparent alpha)",
        "size": "512 x 128",
        "priority": "low",
        "desc": "Small status pills above the speedometer & the red F9 recording badge. Currently flat colored bars.",
        "tips": "Bold slanted speed-tag banners give instant visual punch when chaining moves.",
        "svg": "hud_badges",
    },
    {
        "id": "danger_vignette",
        "category": "UI & Branding",
        "title": "Low-ETA Danger Screen Vignette",
        "path": "assets/ui/danger_vignette.png",
        "format": "PNG (transparent alpha)",
        "size": "1280 x 720",
        "priority": "low",
        "desc": "Pulsing red edge warning when Survival ETA < 3.5s. Currently 4 flat translucent rectangles around the border.",
        "tips": "A smooth radial red-orange vignette with subtle hazard-corner ticks looks 10x more dramatic and less boxy.",
        "svg": "danger_vignette",
    },

    # --- AUDIO & MUSIC ---
    {
        "id": "sfx_step_land",
        "category": "Audio & Music",
        "title": "Footstep & Landing Thud",
        "path": "assets/audio/sfx_step.ogg",
        "format": "OGG Vorbis (44.1 kHz)",
        "size": "0.1 – 0.3 s",
        "priority": "medium",
        "desc": "Replaces procedural sine-thump + noise Step & Land cues in src/sound.rs. Record real shoe taps/stomps on concrete or layer Foley!",
        "tips": "Trim tightly with a tiny 5ms fade-in/out so there are no clicks. Optionally add sfx_land.ogg right next to it.",
        "svg": "audio_wave",
    },
    {
        "id": "sfx_jump_coyote",
        "category": "Audio & Music",
        "title": "Jump & Coyote Jump SFX",
        "path": "assets/audio/sfx_jump.ogg",
        "format": "OGG Vorbis (44.1 kHz)",
        "size": "0.1 – 0.25 s",
        "priority": "medium",
        "desc": "Replaces synthesized upward chirp Jump & Coyote cues.",
        "tips": "A crisp cloth whoosh + subtle upward sneaker push feels grounded and super human.",
        "svg": "audio_wave",
    },
    {
        "id": "sfx_vault_kick",
        "category": "Audio & Music",
        "title": "Vault & Wall Kick SFX",
        "path": "assets/audio/sfx_vault.ogg",
        "format": "OGG Vorbis (44.1 kHz)",
        "size": "0.15 – 0.3 s",
        "priority": "medium",
        "desc": "Replaces synthesized Vault (slide/ledge vault) and Kick (wall kick-off) sounds.",
        "tips": "Snappy hand slap / metallic clang + air burst gives parkour kicks real physical weight.",
        "svg": "audio_wave",
    },
    {
        "id": "sfx_glide_perfect",
        "category": "Audio & Music",
        "title": "Wall Glide Entry & Perfect Land-Slide",
        "path": "assets/audio/sfx_perfect.ogg",
        "format": "OGG Vorbis (44.1 kHz)",
        "size": "0.2 – 0.45 s",
        "priority": "high",
        "desc": "Replaces the synthesized chime for PERFECT LAND-SLIDE and the initial Glide contact cue. One of the most-heard rewarding sounds in the whole game!",
        "tips": "A crisp tactile rush + gratifying subtle chord/bell hits hard when chaining boosts.",
        "svg": "audio_wave",
    },
    {
        "id": "sfx_cp_finish_fail",
        "category": "Audio & Music",
        "title": "Checkpoint, Finish & Fail Stingers",
        "path": "assets/audio/sfx_finish.ogg",
        "format": "OGG Vorbis (44.1 kHz)",
        "size": "0.2 – 1.2 s",
        "priority": "medium",
        "desc": "Replaces Checkpoint ding, 4-note Finish arpeggio, and downward Fail tone in src/sound.rs.",
        "tips": "Also add sfx_checkpoint.ogg and sfx_fail.ogg in assets/audio/ if you want separate custom takes.",
        "svg": "audio_wave",
    },
    {
        "id": "loop_wind",
        "category": "Audio & Music",
        "title": "High-Speed Wind Loops",
        "path": "assets/audio/loop_wind.ogg",
        "format": "OGG Vorbis (seamless loop)",
        "size": "4 – 10 s",
        "priority": "medium",
        "desc": "Replaces the 2 procedural filtered-noise wind beds that ramp up with speed.",
        "tips": "Go outside with a phone on a breezy day or blow gently over a foam mic, EQ & crossfade-loop!",
        "svg": "audio_loop",
    },
    {
        "id": "loop_scrape_glide",
        "category": "Audio & Music",
        "title": "Slide Scrape & Wall Glide Loops",
        "path": "assets/audio/loop_scrape.ogg",
        "format": "OGG Vorbis (seamless loop)",
        "size": "3 – 8 s",
        "priority": "medium",
        "desc": "Replaces the 3 procedural slide-scrape (flat / ramp) and wall-glide noise loops.",
        "tips": "Rubbing cardboard/plastic/shoe sole across concrete makes awesome authentic slide Foley!",
        "svg": "audio_loop",
    },
    {
        "id": "drill_far",
        "category": "Audio & Music",
        "title": "Survival Far Sky Drill (Existing)",
        "path": "assets/drill_far.ogg",
        "format": "OGG Vorbis (44.1 kHz, one-shot)",
        "size": "15 – 20 s",
        "priority": "low",
        "desc": "Already active in-game! Processed from your src/HEAVYDRILL.mp3 (varispeed 0.50x + sub layer + sky-canyon echo tail). Mark Done if you love it, or replace it with your own recording.",
        "tips": "Keep it non-looping with a smooth fade-out tail so distant sky booms feel gigantic.",
        "svg": "audio_loop",
        "is_audio": True,
    },
    {
        "id": "drill_close",
        "category": "Audio & Music",
        "title": "Survival Close Saw/Drill Swarm (Existing)",
        "path": "assets/drill_close.ogg",
        "format": "OGG Vorbis (44.1 kHz, seamless loop)",
        "size": "15 – 25 s",
        "priority": "low",
        "desc": "Already active in-game! Processed from your src/lighterdrill.mp3 (pitched, phased swarm layer, EQ'd, seamless crossfade loop). Mark Done/Keep or replace with your own!",
        "tips": "Use a 2–3s overlap crossfade so looping has zero audible seam or pop.",
        "svg": "audio_loop",
        "is_audio": True,
    },
    {
        "id": "music_theme",
        "category": "Audio & Music",
        "title": "Menu / Survival Music Track (Optional)",
        "path": "assets/audio/music_theme.ogg",
        "format": "OGG Vorbis (seamless loop)",
        "size": "60 – 180 s",
        "priority": "low",
        "desc": "Optional original music track — currently the game has no music at all, just wind/SFX/drills.",
        "tips": "Even a minimal pulsing bass/synth or ambient drum loop makes an itch.io release feel 100% crafted and memorable.",
        "svg": "audio_loop",
    },

    # --- ITCH.IO RELEASE KIT ---
    {
        "id": "itch_cover",
        "category": "itch.io Release Kit",
        "title": "itch.io Cover Art",
        "path": "assets/itch/cover_630x500.png",
        "format": "PNG / JPG",
        "size": "630 x 500",
        "priority": "high",
        "desc": "Required store thumbnail shown across itch.io browse pages and search results.",
        "tips": "Bold readability even at tiny sizes! Feature the title logo + vibrant blue sky + orange glide wall or yellow sky drone silhouette.",
        "svg": "itch_cover",
    },
    {
        "id": "itch_banner",
        "category": "itch.io Release Kit",
        "title": "itch.io Page Header Banner",
        "path": "assets/itch/banner_1280x300.png",
        "format": "PNG / JPG",
        "size": "1280 x 300",
        "priority": "medium",
        "desc": "Top hero banner displayed on your game's itch.io page.",
        "tips": "Keep key logo/subject centered with clean sky/track breathing room on the sides.",
        "svg": "itch_banner",
    },
    {
        "id": "itch_screenshots",
        "category": "itch.io Release Kit",
        "title": "Gameplay Screenshots (3–5 shots)",
        "path": "assets/itch/screenshots/shot_01.png",
        "format": "PNG / JPG",
        "size": "1280 x 720",
        "priority": "high",
        "desc": "Real screenshots taken from your final human-textured build (save shot_01.png, shot_02.png, etc. in assets/itch/screenshots/).",
        "tips": "Include: 1) fast blue chute dive, 2) orange wall glide / 180° hairpin, 3) Survival sky armada looming overhead, 4) clean menu shot.",
        "svg": "itch_shots",
    },
    {
        "id": "app_icon",
        "category": "itch.io Release Kit",
        "title": "Game Icon / Favicon",
        "path": "assets/itch/icon_256.png",
        "format": "PNG (transparent alpha)",
        "size": "256 x 256",
        "priority": "low",
        "desc": "Window icon, desktop shortcut icon, and itch.io favicon.",
        "tips": "Use a single unmistakable emblem (e.g. mint chevron + orange wall slash, or tiny saw drone badge).",
        "svg": "app_icon",
    },
]

ASSET_BY_ID = {a["id"]: a for a in ASSETS}


def load_progress() -> dict:
    if PROGRESS_FILE.exists():
        try:
            data = json.loads(PROGRESS_FILE.read_text(encoding="utf-8"))
            if isinstance(data, dict):
                data.setdefault("items", {})
                data.setdefault("updated_at", None)
                return data
        except Exception:
            pass
    return {"items": {}, "updated_at": None}


def save_progress(data: dict) -> None:
    data["updated_at"] = dt.datetime.now().isoformat(timespec="seconds")
    tmp = PROGRESS_FILE.with_suffix(".json.tmp")
    tmp.write_text(json.dumps(data, indent=2), encoding="utf-8")
    tmp.replace(PROGRESS_FILE)


def parse_target_dims(size_str: str) -> tuple[int, int]:
    # Extract "W x H" when present, else default 512x512.
    clean = size_str.lower().replace("×", "x")
    if "x" in clean:
        parts = clean.split("x")
        try:
            w = int("".join(ch for ch in parts[0] if ch.isdigit()))
            h = int("".join(ch for ch in parts[1].split()[0] if ch.isdigit()))
            return (max(32, min(1920, w)), max(32, min(1080, h)))
        except Exception:
            pass
    return (512, 512)


def make_starter_png(width: int, height: int) -> bytes:
    """Pure stdlib PNG generator: subtle dark grid with crisp border & center cross."""
    def chunk(tag: bytes, payload: bytes) -> bytes:
        return struct.pack(">I", len(payload)) + tag + payload + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF)

    raw = bytearray()
    step = max(32, min(width, height) // 8)
    cx, cy = width // 2, height // 2
    for y in range(height):
        raw.append(0)  # filter type 0
        border_y = y < 3 or y >= height - 3
        center_y = abs(y - cy) <= 1
        grid_y = (y % step) == 0
        for x in range(width):
            border = border_y or x < 3 or x >= width - 3
            center = center_y or abs(x - cx) <= 1
            grid = grid_y or (x % step) == 0
            if border:
                raw.extend((71, 244, 215, 255))  # mint border
            elif center:
                raw.extend((255, 188, 72, 180))  # amber guide
            elif grid:
                raw.extend((46, 78, 108, 255))
            else:
                checker = ((x // step) + (y // step)) % 2 == 0
                raw.extend((24, 38, 56, 255) if checker else (18, 30, 46, 255))
    ihdr = struct.pack(">IIBBBBB", width, height, 8, 6, 0, 0, 0)
    idat = zlib.compress(bytes(raw), level=6)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", idat) + chunk(b"IEND", b"")


def file_info(rel_path: str) -> dict | None:
    target = (ROOT / rel_path).resolve()
    try:
        target.relative_to(ROOT)
    except ValueError:
        return None
    if not target.exists():
        # For screenshot directory hint, check if any images exist in parent folder
        if rel_path.endswith("shot_01.png") and target.parent.exists():
            shots = sorted(
                p for p in target.parent.iterdir()
                if p.is_file() and p.suffix.lower() in {".png", ".jpg", ".jpeg", ".webp"}
            )
            if shots:
                total = sum(p.stat().st_size for p in shots)
                return {
                    "exists": True,
                    "bytes": total,
                    "mtime": dt.datetime.fromtimestamp(shots[-1].stat().st_mtime).isoformat(timespec="seconds"),
                    "kind": "image",
                    "url": "/files/" + urllib.parse.quote(str(shots[0].relative_to(ROOT))),
                    "note": f"{len(shots)} screenshot(s) found",
                }
        return None
    if target.is_dir():
        return None
    st = target.stat()
    ext = target.suffix.lower()
    kind = "file"
    if ext in {".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg"}:
        kind = "image"
    elif ext in {".ogg", ".wav", ".mp3", ".flac", ".m4a"}:
        kind = "audio"
    elif ext in {".ttf", ".otf", ".woff", ".woff2"}:
        kind = "font"
    return {
        "exists": True,
        "bytes": st.st_size,
        "mtime": dt.datetime.fromtimestamp(st.st_mtime).isoformat(timespec="seconds"),
        "kind": kind,
        "url": "/files/" + urllib.parse.quote(str(target.relative_to(ROOT))) + f"?v={int(st.st_mtime)}",
    }


def build_state() -> dict:
    prog = load_progress()
    items_out = []
    for a in ASSETS:
        saved = prog["items"].get(a["id"], {})
        info = file_info(a["path"])
        status = saved.get("status", "todo")
        # Default existing processed drill files to "wip" visually so user knows they exist & can swap or mark done.
        if "status" not in saved and a.get("is_audio") and info:
            status = "wip"
        items_out.append({
            **a,
            "status": status,
            "notes": saved.get("notes", ""),
            "file": info,
        })
    return {
        "root": str(ROOT),
        "updated_at": prog.get("updated_at"),
        "assets": items_out,
    }


HTML_PAGE = r"""<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>Kinetic — Asset Studio</title>
<style>
:root {
  --bg: #08121d;
  --panel: #0f1e30;
  --card: #12243a;
  --card-hover: #162c47;
  --line: #233f5e;
  --ink: #eef6ff;
  --muted: #8fb0cc;
  --mint: #47f4d7;
  --sun: #ffbc48;
  --orange: #ff8c28;
  --danger: #ff5648;
  --ok: #29e39d;
}
* { box-sizing: border-box; }
body {
  margin: 0;
  background: radial-gradient(circle at 12% 0%, #143254 0%, var(--bg) 48%);
  color: var(--ink);
  font-family: Inter, system-ui, -apple-system, Segoe UI, Roboto, sans-serif;
  min-height: 100vh;
}
header {
  position: sticky;
  top: 0;
  z-index: 20;
  background: rgba(8, 18, 29, 0.90);
  backdrop-filter: blur(12px);
  border-bottom: 1px solid var(--line);
  padding: 14px 24px;
}
.head-inner {
  max-width: 1320px;
  margin: 0 auto;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 18px;
}
.brand {
  display: flex;
  align-items: center;
  gap: 14px;
  margin-right: auto;
}
.brand-mark {
  width: 42px; height: 42px;
  border-radius: 10px;
  background: linear-gradient(135deg, #0d2138, #19456b);
  border: 2px solid var(--mint);
  display: grid;
  place-items: center;
  font-weight: 900;
  color: var(--mint);
  font-size: 20px;
  letter-spacing: -1px;
}
.brand h1 {
  margin: 0;
  font-size: 20px;
  letter-spacing: 1px;
}
.brand p {
  margin: 2px 0 0;
  color: var(--muted);
  font-size: 12px;
}
.progress-wrap {
  display: flex;
  align-items: center;
  gap: 14px;
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 12px;
  padding: 8px 14px;
}
.ring {
  width: 48px; height: 48px;
}
.stats {
  display: flex;
  gap: 16px;
  font-size: 12px;
  color: var(--muted);
}
.stats strong {
  display: block;
  font-size: 17px;
  color: var(--ink);
  font-variant-numeric: tabular-nums;
}
.stats .c-done strong { color: var(--ok); }
.stats .c-wip strong { color: var(--sun); }
.stats .c-files strong { color: var(--mint); }
.btn {
  appearance: none;
  border: 1px solid var(--line);
  background: var(--card);
  color: var(--ink);
  padding: 8px 12px;
  border-radius: 8px;
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
  transition: 0.14s ease;
}
.btn:hover { background: #1c3a5c; border-color: var(--mint); }
.btn-mint { background: var(--mint); color: #06141f; border-color: var(--mint); }
.btn-mint:hover { background: #7dfbe6; }
main {
  max-width: 1320px;
  margin: 0 auto;
  padding: 20px 24px 64px;
}
.banner-note {
  background: linear-gradient(90deg, rgba(71,244,215,0.10), rgba(255,188,72,0.08));
  border: 1px solid rgba(71,244,215,0.32);
  border-radius: 12px;
  padding: 12px 16px;
  margin-bottom: 18px;
  font-size: 13px;
  color: #cfe4f5;
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  justify-content: space-between;
  gap: 10px;
}
.cat-strip {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
  gap: 10px;
  margin-bottom: 18px;
}
.cat-pill {
  background: var(--panel);
  border: 1px solid var(--line);
  border-radius: 10px;
  padding: 10px 12px;
  cursor: pointer;
  transition: 0.15s ease;
  text-align: left;
  color: var(--ink);
}
.cat-pill:hover, .cat-pill.active { border-color: var(--mint); background: var(--card); }
.cat-pill .cat-name { font-size: 12px; font-weight: 700; display: flex; justify-content: space-between; }
.cat-bar {
  margin-top: 7px;
  height: 5px;
  background: #1b3149;
  border-radius: 99px;
  overflow: hidden;
}
.cat-bar > span { display: block; height: 100%; background: var(--mint); transition: width 0.25s ease; }
.toolbar {
  display: flex;
  flex-wrap: wrap;
  gap: 10px;
  align-items: center;
  margin-bottom: 18px;
}
.search {
  flex: 1;
  min-width: 220px;
  background: var(--panel);
  border: 1px solid var(--line);
  color: var(--ink);
  border-radius: 9px;
  padding: 9px 13px;
  font-size: 13px;
  outline: none;
}
.search:focus { border-color: var(--mint); }
.filter-group { display: flex; flex-wrap: wrap; gap: 6px; }
.chip {
  padding: 7px 11px;
  border-radius: 999px;
  border: 1px solid var(--line);
  background: var(--panel);
  color: var(--muted);
  font-size: 12px;
  font-weight: 600;
  cursor: pointer;
}
.chip.active { background: var(--mint); color: #06141f; border-color: var(--mint); }
.grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(390px, 1fr));
  gap: 16px;
}
.card {
  background: var(--card);
  border: 1px solid var(--line);
  border-radius: 14px;
  padding: 15px;
  display: flex;
  flex-direction: column;
  gap: 11px;
  transition: border-color 0.15s ease, transform 0.15s ease;
}
.card:hover { border-color: #3d6d99; transform: translateY(-1px); }
.card.status-done { border-color: rgba(41,227,157,0.45); background: linear-gradient(180deg, #102a2a, var(--card)); }
.card.status-wip { border-color: rgba(255,188,72,0.45); }
.card.status-keep { opacity: 0.78; }
.card-head { display: flex; align-items: flex-start; justify-content: space-between; gap: 10px; }
.card-cat { font-size: 10px; letter-spacing: 1px; text-transform: uppercase; color: var(--mint); font-weight: 700; }
.card-title { margin: 2px 0 0; font-size: 16px; font-weight: 700; }
.badges { display: flex; gap: 5px; flex-wrap: wrap; justify-content: flex-end; }
.badge {
  font-size: 10px; font-weight: 700; padding: 3px 7px; border-radius: 99px;
  text-transform: uppercase; letter-spacing: 0.5px;
}
.b-high { background: rgba(255,86,72,0.18); color: #ff9c94; border: 1px solid rgba(255,86,72,0.35); }
.b-medium { background: rgba(255,188,72,0.16); color: #ffd480; border: 1px solid rgba(255,188,72,0.32); }
.b-low { background: rgba(143,176,204,0.15); color: #b7cde0; border: 1px solid rgba(143,176,204,0.28); }
.b-found { background: rgba(41,227,157,0.18); color: #6af0bd; border: 1px solid rgba(41,227,157,0.45); }
.preview-row {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}
.preview-row.single { grid-template-columns: 1fr; }
.prev-box {
  background: #08131f;
  border: 1px solid #1e3752;
  border-radius: 10px;
  padding: 6px;
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-height: 124px;
}
.prev-label { font-size: 10px; text-transform: uppercase; letter-spacing: 0.7px; color: var(--muted); font-weight: 700; display: flex; justify-content: space-between; }
.prev-stage {
  flex: 1;
  display: grid;
  place-items: center;
  border-radius: 6px;
  overflow: hidden;
  background: repeating-conic-gradient(#122030 0% 25%, #0c1724 0% 50%) 50% / 16px 16px;
  min-height: 98px;
}
.prev-stage svg, .prev-stage img { max-width: 100%; max-height: 106px; object-fit: contain; display: block; }
.prev-stage audio { width: 100%; height: 34px; }
.empty-slot { color: #4e6b85; font-size: 11px; text-align: center; padding: 10px; }
.desc { margin: 0; font-size: 13px; line-height: 1.45; color: #d1e3f2; }
.tips {
  font-size: 12px; color: var(--sun); background: rgba(255,188,72,0.07);
  border-left: 2px solid var(--sun); padding: 6px 9px; border-radius: 4px; line-height: 1.4;
}
.meta {
  display: grid; grid-template-columns: auto 1fr; gap: 4px 10px; font-size: 12px;
  background: #0b1827; border: 1px solid #1e3650; border-radius: 8px; padding: 8px 10px;
}
.meta span { color: var(--muted); }
.meta code { color: var(--mint); font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; word-break: break-all; }
.actions { display: flex; flex-wrap: wrap; gap: 6px; }
.status-row { display: grid; grid-template-columns: repeat(4, 1fr); gap: 5px; }
.st-btn {
  padding: 6px 4px; border-radius: 7px; border: 1px solid var(--line);
  background: #0b1827; color: var(--muted); font-size: 11px; font-weight: 700; cursor: pointer;
}
.st-btn:hover { border-color: var(--mint); color: var(--ink); }
.st-btn.active-todo { background: #1e3650; color: var(--ink); border-color: #517da6; }
.st-btn.active-wip { background: rgba(255,188,72,0.22); color: #ffd480; border-color: var(--sun); }
.st-btn.active-done { background: rgba(41,227,157,0.22); color: #6af0bd; border-color: var(--ok); }
.st-btn.active-keep { background: rgba(143,176,204,0.18); color: #c7d9e8; border-color: var(--muted); }
textarea.notes {
  width: 100%; min-height: 46px; resize: vertical;
  background: #0a1624; border: 1px solid #1d354e; color: var(--ink);
  border-radius: 8px; padding: 7px 9px; font-size: 12px; font-family: inherit;
}
textarea.notes:focus { outline: none; border-color: var(--mint); }
.toast {
  position: fixed; bottom: 20px; right: 20px;
  background: #0f2926; border: 1px solid var(--ok); color: #8af5ca;
  padding: 9px 14px; border-radius: 9px; font-size: 12px; font-weight: 700;
  opacity: 0; transform: translateY(8px); transition: 0.2s ease; pointer-events: none;
  z-index: 50;
}
.toast.show { opacity: 1; transform: translateY(0); }
.celebrate {
  display: none;
  margin-bottom: 18px;
  padding: 16px 20px;
  border-radius: 12px;
  background: linear-gradient(90deg, rgba(41,227,157,0.22), rgba(255,188,72,0.20));
  border: 1px solid var(--ok);
  font-weight: 700;
  text-align: center;
}
.celebrate.show { display: block; }
@media (max-width: 520px) { .grid { grid-template-columns: 1fr; } }
</style>
</head>
<body>
<header>
  <div class="head-inner">
    <div class="brand">
      <div class="brand-mark">K</div>
      <div>
        <h1>KINETIC &mdash; ASSET STUDIO</h1>
        <p id="rootPath">Make every pixel, texture, UI badge &amp; sound yours.</p>
      </div>
    </div>
    <div class="progress-wrap">
      <svg class="ring" viewBox="0 0 48 48">
        <circle cx="24" cy="24" r="19" fill="none" stroke="#1b3149" stroke-width="5"/>
        <circle id="ringArc" cx="24" cy="24" r="19" fill="none" stroke="#47f4d7" stroke-width="5"
          stroke-linecap="round" transform="rotate(-90 24 24)"
          stroke-dasharray="119.38" stroke-dashoffset="119.38"/>
        <text id="ringText" x="24" y="28" text-anchor="middle" fill="#eef6ff" font-size="11" font-weight="800">0%</text>
      </svg>
      <div class="stats">
        <div class="c-done"><strong id="statDone">0</strong>Done</div>
        <div class="c-wip"><strong id="statWip">0</strong>WIP</div>
        <div><strong id="statTodo">0</strong>Todo</div>
        <div class="c-files"><strong id="statFiles">0</strong>On disk</div>
      </div>
    </div>
    <button class="btn btn-mint" onclick="refresh()">↻ Rescan Files</button>
  </div>
</header>

<main>
  <div id="celebrate" class="celebrate">🎉 100% HUMAN-CRAFTED! Every asset is Done or Kept — ready to wire into Rust &amp; ship on itch.io!</div>
  <div class="banner-note">
    <span><strong>How this works:</strong> Save your finished files into the exact paths shown below. This studio detects them live, saves your status &amp; notes to <code>asset_progress.json</code>, and lets you preview your art right next to the current AI look.</span>
    <span id="lastSaved" style="color:var(--mint);font-size:12px;"></span>
  </div>
  <div class="cat-strip" id="catStrip"></div>
  <div class="toolbar">
    <input class="search" id="search" placeholder="Search textures, drones, audio, itch.io..." oninput="render()" />
    <div class="filter-group" id="statusFilters">
      <button class="chip active" data-f="all" onclick="setStatusFilter('all')">All</button>
      <button class="chip" data-f="todo" onclick="setStatusFilter('todo')">Todo</button>
      <button class="chip" data-f="wip" onclick="setStatusFilter('wip')">WIP</button>
      <button class="chip" data-f="done" onclick="setStatusFilter('done')">Done</button>
      <button class="chip" data-f="keep" onclick="setStatusFilter('keep')">Keep</button>
      <button class="chip" data-f="found" onclick="setStatusFilter('found')">File On Disk</button>
    </div>
  </div>
  <div class="grid" id="grid"></div>
</main>
<div class="toast" id="toast">Saved ✓</div>

<script>
let STATE = { assets: [], root: "", updated_at: null };
let activeCat = "All";
let statusFilter = "all";
let noteTimers = {};

function toast(msg) {
  const el = document.getElementById("toast");
  el.textContent = msg;
  el.classList.add("show");
  clearTimeout(window._tt);
  window._tt = setTimeout(() => el.classList.remove("show"), 1600);
}

function fmtBytes(b) {
  if (b < 1024) return b + " B";
  if (b < 1024 * 1024) return (b / 1024).toFixed(1) + " KB";
  return (b / (1024 * 1024)).toFixed(2) + " MB";
}

function svgPreview(kind) {
  switch (kind) {
    case "deck_top":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#eff7ff"/>
        <g stroke="#b2cadd" stroke-width="1.5">
          <line x1="0" y1="27" x2="160" y2="27"/><line x1="0" y1="55" x2="160" y2="55"/><line x1="0" y1="82" x2="160" y2="82"/>
          <line x1="40" y1="0" x2="40" y2="110"/><line x1="80" y1="0" x2="80" y2="110"/><line x1="120" y1="0" x2="120" y2="110"/>
        </g>
        <rect x="0" y="0" width="8" height="110" fill="#2685b4"/><rect x="152" y="0" width="8" height="110" fill="#2685b4"/></svg>`;
    case "ramp_top":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#145476"/>
        <g stroke="#216c88" stroke-width="1.5">
          <line x1="0" y1="27" x2="160" y2="27"/><line x1="0" y1="55" x2="160" y2="55"/><line x1="0" y1="82" x2="160" y2="82"/>
          <line x1="40" y1="0" x2="40" y2="110"/><line x1="80" y1="0" x2="80" y2="110"/><line x1="120" y1="0" x2="120" y2="110"/>
        </g>
        <rect x="0" y="0" width="8" height="110" fill="#47f4d7"/><rect x="152" y="0" width="8" height="110" fill="#47f4d7"/>
        <g fill="none" stroke="#47f4d7" stroke-width="6" stroke-linecap="square">
          <polyline points="28,18 80,44 132,18"/><polyline points="28,50 80,76 132,50"/><polyline points="28,82 80,104 132,82"/>
        </g></svg>`;
    case "deck_side":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#09131f"/>
        <polygon points="10,28 115,28 150,46 45,46" fill="#eff7ff"/>
        <polygon points="10,28 45,46 45,86 10,68" fill="#415879"/>
        <polygon points="45,46 150,46 150,86 45,86" fill="#0c1b30"/>
        <rect x="45" y="54" width="105" height="6" fill="#47f4d7"/>
        <rect x="45" y="43" width="105" height="4" fill="#2685b4"/></svg>`;
    case "wall_face":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#ffa500"/>
        <rect x="0" y="0" width="160" height="11" fill="#2685b4"/>
        <rect x="0" y="18" width="160" height="9" fill="#9c5b22"/>
        <rect x="0" y="96" width="160" height="14" fill="#703f14"/>
        <text x="80" y="64" text-anchor="middle" fill="#633308" font-size="11" font-weight="800" opacity="0.55">FLAT ORANGE</text></svg>`;
    case "bend_face":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#0a1624"/>
        <path d="M18,86 A64,54 0 0,1 142,86 L142,50 A64,54 0 0,0 18,50 Z" fill="#9c5b22"/>
        <path d="M32,88 A50,42 0 0,1 128,88 L128,54 A50,42 0 0,0 32,54 Z" fill="#ffa500"/>
        <path d="M32,54 A50,42 0 0,1 128,54" fill="none" stroke="#2685b4" stroke-width="5"/></svg>`;
    case "finish_checkers":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#102235"/>
        <g transform="translate(0,30)">
          <rect x="0" y="0" width="20" height="25" fill="#eff7ff"/><rect x="20" y="0" width="20" height="25" fill="#0c1b30"/>
          <rect x="40" y="0" width="20" height="25" fill="#eff7ff"/><rect x="60" y="0" width="20" height="25" fill="#0c1b30"/>
          <rect x="80" y="0" width="20" height="25" fill="#eff7ff"/><rect x="100" y="0" width="20" height="25" fill="#0c1b30"/>
          <rect x="120" y="0" width="20" height="25" fill="#eff7ff"/><rect x="140" y="0" width="20" height="25" fill="#0c1b30"/>
          <rect x="0" y="25" width="20" height="25" fill="#0c1b30"/><rect x="20" y="25" width="20" height="25" fill="#eff7ff"/>
          <rect x="40" y="25" width="20" height="25" fill="#0c1b30"/><rect x="60" y="25" width="20" height="25" fill="#eff7ff"/>
          <rect x="80" y="25" width="20" height="25" fill="#0c1b30"/><rect x="100" y="25" width="20" height="25" fill="#eff7ff"/>
          <rect x="120" y="25" width="20" height="25" fill="#0c1b30"/><rect x="140" y="25" width="20" height="25" fill="#eff7ff"/>
        </g></svg>`;
    case "spire_side":
      return `<svg viewBox="0 0 160 110"><defs><linearGradient id="sg" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#74c9f5"/><stop offset="1" stop-color="#e0f5ff"/></linearGradient></defs>
        <rect width="160" height="110" fill="url(#sg)"/>
        <rect x="16" y="42" width="24" height="68" fill="#89c4f2"/><rect x="16" y="42" width="24" height="5" fill="#e4f6ff"/>
        <rect x="52" y="22" width="32" height="88" fill="#7dbdf0"/><rect x="52" y="22" width="32" height="6" fill="#e4f6ff"/>
        <rect x="96" y="54" width="22" height="56" fill="#99cdf5"/><rect x="96" y="54" width="22" height="4" fill="#e4f6ff"/>
        <rect x="128" y="34" width="20" height="76" fill="#86c0ee"/></svg>`;
    case "drone_chassis":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#4687e6"/>
        <polygon points="62,74 98,74 114,110 46,110" fill="#ffde8f" opacity="0.45"/>
        <rect x="26" y="42" width="108" height="12" fill="#363b45"/>
        <rect x="18" y="38" width="16" height="24" fill="#d68414"/><rect x="126" y="38" width="16" height="24" fill="#d68414"/>
        <rect x="16" y="45" width="10" height="8" fill="#ff741c"/><rect x="134" y="45" width="10" height="8" fill="#ff741c"/>
        <rect x="58" y="34" width="44" height="26" rx="2" fill="#f2a91f" stroke="#9b550c" stroke-width="2"/>
        <rect x="67" y="43" width="26" height="9" fill="#ff741c"/>
        <rect x="72" y="26" width="16" height="8" fill="#23272f"/>
        <rect x="74" y="14" width="12" height="13" rx="2" fill="#ff2820"/>
        <ellipse cx="80" cy="67" rx="34" ry="7" fill="#c4ced9" stroke="#555e69" stroke-width="1.5"/></svg>`;
    case "drone_hazards":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#18222e"/>
        <circle cx="52" cy="56" r="24" fill="#ff2820" opacity="0.25"/>
        <rect x="40" y="38" width="24" height="28" rx="6" fill="#ff2820"/>
        <rect x="36" y="66" width="32" height="8" fill="#23272f"/>
        <rect x="92" y="44" width="48" height="22" rx="3" fill="#ff741c" stroke="#9b3a08" stroke-width="2"/>
        <rect x="98" y="50" width="36" height="10" fill="#ffc233" opacity="0.8"/></svg>`;
    case "saw_blade":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#1c2734"/>
        <g transform="translate(80,55)">
          <polygon points="0,-44 10,-32 22,-38 24,-22 39,-21 32,-7 44,3 31,13 38,26 22,27 20,42 6,34 -5,44 -14,31 -27,37 -27,21 -42,18 -33,5 -44,-6 -31,-14 -37,-28 -21,-28 -18,-42 -5,-33" fill="#d8e1eb"/>
          <circle r="28" fill="#8894a3"/><circle r="11" fill="#363b45"/><circle r="5" fill="#18222e"/>
        </g></svg>`;
    case "drill_bit":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#1c2734"/>
        <rect x="52" y="12" width="56" height="20" fill="#c4ced9"/>
        <polygon points="55,32 105,32 98,52 62,52" fill="#4b5461"/>
        <polygon points="62,52 98,52 90,72 70,72" fill="#c4ced9"/>
        <polygon points="70,72 90,72 80,100" fill="#4b5461"/></svg>`;
    case "searchlight_beam":
      return `<svg viewBox="0 0 160 110"><defs><linearGradient id="bm" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ffe6a8" stop-opacity="0.9"/><stop offset="1" stop-color="#ffe6a8" stop-opacity="0"/></linearGradient></defs>
        <rect width="160" height="110" fill="#3a7ce4"/>
        <polygon points="68,14 92,14 134,104 26,104" fill="url(#bm)"/>
        <rect x="56" y="6" width="48" height="12" fill="#f2a91f"/></svg>`;
    case "erase_horizon":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#1b3a66"/>
        <rect x="0" y="34" width="160" height="14" fill="#ff7a2e" opacity="0.85"/>
        <rect x="0" y="48" width="160" height="62" fill="#ff5738" opacity="0.24"/>
        <line x1="0" y1="34" x2="160" y2="34" stroke="#ffd2a6" stroke-width="2"/></svg>`;
    case "sky_classic":
      return `<svg viewBox="0 0 160 110"><defs><linearGradient id="sc" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#74c9f5"/><stop offset="1" stop-color="#e0f5ff"/></linearGradient></defs>
        <rect width="160" height="110" fill="url(#sc)"/></svg>`;
    case "sky_survival":
      return `<svg viewBox="0 0 160 110"><defs><linearGradient id="ss" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3a7ce4"/><stop offset="1" stop-color="#aad6fc"/></linearGradient></defs>
        <rect width="160" height="110" fill="url(#ss)"/></svg>`;
    case "gate_style":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#13253a"/>
        <rect x="26" y="24" width="44" height="8" fill="#ffbc48"/><rect x="26" y="24" width="8" height="66" fill="#ffbc48"/><rect x="62" y="24" width="8" height="66" fill="#ffbc48"/>
        <rect x="22" y="82" width="16" height="12" fill="#0c1b30"/><rect x="58" y="82" width="16" height="12" fill="#0c1b30"/>
        <rect x="92" y="20" width="44" height="8" fill="#00d598"/><rect x="92" y="20" width="8" height="70" fill="#00d598"/><rect x="128" y="20" width="8" height="70" fill="#00d598"/>
        <rect x="88" y="82" width="16" height="12" fill="#0c1b30"/><rect x="124" y="82" width="16" height="12" fill="#0c1b30"/></svg>`;
    case "title_logo":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#0c1b30"/>
        <text x="80" y="56" text-anchor="middle" fill="#ffffff" font-size="30" font-weight="900" letter-spacing="2">KINETIC</text>
        <text x="80" y="74" text-anchor="middle" fill="#47f4d7" font-size="8" font-weight="700" letter-spacing="2.5">PARKOUR / TIME TRIAL</text></svg>`;
    case "ui_font":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#0c1b30"/>
        <text x="80" y="45" text-anchor="middle" fill="#fff" font-family="monospace" font-size="22" font-weight="700">01:23.456</text>
        <text x="80" y="72" text-anchor="middle" fill="#47f4d7" font-family="monospace" font-size="18">54.2 m/s</text>
        <text x="80" y="94" text-anchor="middle" fill="#8fb0cc" font-family="monospace" font-size="10">DEFAULT BITMAP FONT</text></svg>`;
    case "menu_panel":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#74c9f5"/>
        <rect x="0" y="0" width="84" height="110" fill="#0c1b30"/>
        <rect x="84" y="0" width="3" height="110" fill="#47f4d7"/>
        <rect x="10" y="18" width="64" height="16" fill="#47f4d7"/>
        <rect x="10" y="40" width="64" height="16" fill="#203953"/>
        <rect x="10" y="62" width="64" height="16" fill="#203953"/></svg>`;
    case "crosshair":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#18324e"/>
        <circle cx="80" cy="55" r="14" fill="#0c1b30"/><circle cx="80" cy="55" r="7" fill="#ffffff"/></svg>`;
    case "keycaps":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#18324e"/>
        <g font-family="monospace" font-size="11" font-weight="700">
          <rect x="16" y="40" width="22" height="26" fill="#0c1b30"/><text x="27" y="57" text-anchor="middle" fill="#fff">A</text>
          <rect x="42" y="40" width="22" height="26" fill="#47f4d7"/><text x="53" y="57" text-anchor="middle" fill="#0c1b30">W</text>
          <rect x="68" y="40" width="22" height="26" fill="#0c1b30"/><text x="79" y="57" text-anchor="middle" fill="#fff">S</text>
          <rect x="94" y="40" width="22" height="26" fill="#0c1b30"/><text x="105" y="57" text-anchor="middle" fill="#fff">D</text>
          <rect x="120" y="40" width="32" height="26" fill="#47f4d7"/><text x="136" y="56" text-anchor="middle" fill="#0c1b30" font-size="8">SHF</text>
        </g></svg>`;
    case "hud_badges":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#142940"/>
        <rect x="28" y="20" width="104" height="20" fill="#ffbc48"/><text x="80" y="34" text-anchor="middle" fill="#0c1b30" font-size="10" font-weight="800">WALL GLIDE</text>
        <rect x="28" y="46" width="104" height="20" fill="#92b6cd"/><text x="80" y="60" text-anchor="middle" fill="#0c1b30" font-size="10" font-weight="800">DIVE</text>
        <rect x="28" y="72" width="104" height="20" fill="#0c1b30"/><rect x="34" y="78" width="8" height="8" fill="#ff5648"/><text x="86" y="86" text-anchor="middle" fill="#fff" font-size="10" font-weight="800">REC 12.4s</text></svg>`;
    case "danger_vignette":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#1c3554"/>
        <rect x="0" y="0" width="160" height="16" fill="#ff473d" opacity="0.55"/>
        <rect x="0" y="94" width="160" height="16" fill="#ff473d" opacity="0.55"/>
        <rect x="0" y="16" width="16" height="78" fill="#ff473d" opacity="0.55"/>
        <rect x="144" y="16" width="16" height="78" fill="#ff473d" opacity="0.55"/></svg>`;
    case "audio_wave":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#091522"/>
        <g fill="#47f4d7">${[14,28,54,72,62,40,26,18,12,8,6,4].map((h,i)=>`<rect x="${18+i*11}" y="${55-h/2}" width="6" height="${h}" rx="2" opacity="${1-i*0.05}"/>`).join("")}</g>
        <text x="80" y="98" text-anchor="middle" fill="#8fb0cc" font-size="9" font-weight="700">ONE-SHOT SYNTH</text></svg>`;
    case "audio_loop":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#091522"/>
        <path d="M10,55 Q24,25 38,55 T66,55 T94,55 T122,55 T150,55" fill="none" stroke="#ffbc48" stroke-width="4"/>
        <path d="M10,55 Q24,78 38,55 T66,55 T94,55 T122,55 T150,55" fill="none" stroke="#47f4d7" stroke-width="2" opacity="0.65"/>
        <text x="80" y="98" text-anchor="middle" fill="#8fb0cc" font-size="9" font-weight="700">AMBIENT / LOOP</text></svg>`;
    case "itch_cover":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#3a7ce4"/>
        <rect x="20" y="16" width="120" height="78" rx="6" fill="none" stroke="#ffbc48" stroke-width="2" stroke-dasharray="6 4"/>
        <text x="80" y="52" text-anchor="middle" fill="#fff" font-size="16" font-weight="900">630 x 500</text>
        <text x="80" y="70" text-anchor="middle" fill="#ffe6a8" font-size="10" font-weight="700">ITCH.IO COVER</text></svg>`;
    case "itch_banner":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#0d1e30"/>
        <rect x="8" y="34" width="144" height="42" rx="4" fill="#3a7ce4" stroke="#47f4d7" stroke-width="2"/>
        <text x="80" y="59" text-anchor="middle" fill="#fff" font-size="11" font-weight="900">1280 x 300 BANNER</text></svg>`;
    case "itch_shots":
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#0d1e30"/>
        <rect x="14" y="20" width="60" height="34" rx="3" fill="#145476" stroke="#47f4d7"/><rect x="86" y="20" width="60" height="34" rx="3" fill="#ffa500" stroke="#fff"/>
        <rect x="14" y="60" width="60" height="34" rx="3" fill="#3a7ce4" stroke="#ffbc48"/><rect x="86" y="60" width="60" height="34" rx="3" fill="#0c1b30" stroke="#47f4d7"/></svg>`;
    default:
      return `<svg viewBox="0 0 160 110"><rect width="160" height="110" fill="#0c1b30"/>
        <rect x="46" y="21" width="68" height="68" rx="14" fill="#145476" stroke="#47f4d7" stroke-width="4"/>
        <polyline points="62,48 80,68 98,48" fill="none" stroke="#47f4d7" stroke-width="7"/></svg>`;
  }
}

async function refresh() {
  const res = await fetch("/api/state");
  STATE = await res.json();
  document.getElementById("rootPath").textContent = "Project: " + STATE.root;
  document.getElementById("lastSaved").textContent = STATE.updated_at ? "Saved " + STATE.updated_at.replace("T", " ") : "";
  updateDashboard();
  renderCats();
  render();
}

function updateDashboard() {
  const total = STATE.assets.length;
  const done = STATE.assets.filter(a => a.status === "done").length;
  const kept = STATE.assets.filter(a => a.status === "keep").length;
  const wip = STATE.assets.filter(a => a.status === "wip").length;
  const todo = total - done - kept - wip;
  const files = STATE.assets.filter(a => a.file && a.file.exists).length;
  const pct = total ? Math.round(((done + kept) / total) * 100) : 0;
  document.getElementById("statDone").textContent = done + (kept ? "+" + kept : "");
  document.getElementById("statWip").textContent = wip;
  document.getElementById("statTodo").textContent = todo;
  document.getElementById("statFiles").textContent = files + "/" + total;
  const circ = 2 * Math.PI * 19;
  document.getElementById("ringArc").style.strokeDashoffset = circ * (1 - pct / 100);
  document.getElementById("ringArc").style.stroke = pct === 100 ? "#29e39d" : "#47f4d7";
  document.getElementById("ringText").textContent = pct + "%";
  document.getElementById("celebrate").classList.toggle("show", total > 0 && pct === 100);
}

function renderCats() {
  const cats = ["All", ...new Set(STATE.assets.map(a => a.category))];
  const el = document.getElementById("catStrip");
  el.innerHTML = cats.map(cat => {
    const list = cat === "All" ? STATE.assets : STATE.assets.filter(a => a.category === cat);
    const done = list.filter(a => a.status === "done" || a.status === "keep").length;
    const pct = list.length ? Math.round((done / list.length) * 100) : 0;
    return `<button class="cat-pill ${activeCat === cat ? "active" : ""}" onclick="setCat('${cat.replace(/'/g, "\\'")}')">
      <div class="cat-name"><span>${cat}</span><span style="color:var(--muted)">${done}/${list.length}</span></div>
      <div class="cat-bar"><span style="width:${pct}%"></span></div>
    </button>`;
  }).join("");
}

function setCat(cat) { activeCat = cat; renderCats(); render(); }
function setStatusFilter(f) {
  statusFilter = f;
  document.querySelectorAll("#statusFilters .chip").forEach(b => b.classList.toggle("active", b.dataset.f === f));
  render();
}

async function setStatus(id, status) {
  const res = await fetch("/api/update", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id, status }),
  });
  if (res.ok) {
    const item = STATE.assets.find(a => a.id === id);
    if (item) item.status = status;
    STATE.updated_at = (await res.json()).updated_at;
    document.getElementById("lastSaved").textContent = "Saved " + STATE.updated_at.replace("T", " ");
    updateDashboard();
    renderCats();
    render();
    toast("Saved ✓");
  }
}

function saveNotesDebounced(id, val) {
  clearTimeout(noteTimers[id]);
  noteTimers[id] = setTimeout(async () => {
    const res = await fetch("/api/update", {
      method: "POST",
      headers: { "Content-Type": "application/json" },
      body: JSON.stringify({ id, notes: val }),
    });
    if (res.ok) {
      const item = STATE.assets.find(a => a.id === id);
      if (item) item.notes = val;
      STATE.updated_at = (await res.json()).updated_at;
      document.getElementById("lastSaved").textContent = "Saved " + STATE.updated_at.replace("T", " ");
      toast("Note saved ✓");
    }
  }, 450);
}

async function copyPath(p) {
  try { await navigator.clipboard.writeText(p); toast("Copied: " + p); }
  catch { prompt("Copy path:", p); }
}

async function openFolder(p) {
  const res = await fetch("/api/open-folder", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ path: p }),
  });
  if (res.ok) toast("Opened folder");
}

async function makeTemplate(id) {
  const res = await fetch("/api/template", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ id }),
  });
  const data = await res.json();
  if (res.ok) {
    toast(data.message || "Starter PNG created!");
    refresh();
  } else {
    toast(data.error || "Could not create template");
  }
}

function renderHumanSlot(a) {
  if (!a.file || !a.file.exists) {
    return `<div class="empty-slot">Drop file at<br><strong>${a.path}</strong></div>`;
  }
  if (a.file.kind === "image") {
    return `<img src="${a.file.url}" alt="${a.title}" />`;
  }
  if (a.file.kind === "audio") {
    return `<audio controls preload="none" src="${a.file.url}"></audio>`;
  }
  if (a.file.kind === "font") {
    return `<div class="empty-slot" style="color:var(--ok)">Font detected<br>${fmtBytes(a.file.bytes)}</div>`;
  }
  return `<div class="empty-slot" style="color:var(--ok)">File detected<br>${fmtBytes(a.file.bytes)}</div>`;
}

function esc(s) {
  return (s || "").replace(/[&<>"]/g, c => ({ "&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;" }[c]));
}

function render() {
  const q = document.getElementById("search").value.trim().toLowerCase();
  const list = STATE.assets.filter(a => {
    if (activeCat !== "All" && a.category !== activeCat) return false;
    if (statusFilter === "found") { if (!a.file || !a.file.exists) return false; }
    else if (statusFilter !== "all" && a.status !== statusFilter) return false;
    if (q) {
      const hay = (a.title + " " + a.desc + " " + a.path + " " + a.category + " " + a.notes).toLowerCase();
      if (!hay.includes(q)) return false;
    }
    return true;
  });

  const grid = document.getElementById("grid");
  if (!list.length) {
    grid.innerHTML = `<div style="grid-column:1/-1;text-align:center;color:var(--muted);padding:48px;">No assets match this filter.</div>`;
    return;
  }

  grid.innerHTML = list.map(a => {
    const canTemplate = a.path.toLowerCase().endsWith(".png") && !a.file;
    const foundBadge = a.file && a.file.exists
      ? `<span class="badge b-found">On disk · ${fmtBytes(a.file.bytes)}</span>`
      : "";
    return `<article class="card status-${a.status}">
      <div class="card-head">
        <div>
          <div class="card-cat">${esc(a.category)}</div>
          <h2 class="card-title">${esc(a.title)}</h2>
        </div>
        <div class="badges">
          <span class="badge b-${a.priority}">${a.priority}</span>
          ${foundBadge}
        </div>
      </div>
      <div class="preview-row">
        <div class="prev-box">
          <div class="prev-label"><span>Current AI look</span></div>
          <div class="prev-stage">${svgPreview(a.svg)}</div>
        </div>
        <div class="prev-box">
          <div class="prev-label"><span>Your file</span><span>${a.file && a.file.note ? esc(a.file.note) : ""}</span></div>
          <div class="prev-stage">${renderHumanSlot(a)}</div>
        </div>
      </div>
      <p class="desc">${esc(a.desc)}</p>
      <div class="tips"><strong>Tip:</strong> ${esc(a.tips)}</div>
      <div class="meta">
        <span>Path</span><code>${esc(a.path)}</code>
        <span>Format</span><code>${esc(a.format)} &middot; ${esc(a.size)}</code>
      </div>
      <div class="actions">
        <button class="btn" onclick="copyPath('${a.path}')">Copy Path</button>
        <button class="btn" onclick="openFolder('${a.path}')">Open Folder</button>
        ${canTemplate ? `<button class="btn" onclick="makeTemplate('${a.id}')">+ Starter PNG</button>` : ""}
      </div>
      <div class="status-row">
        ${["todo","wip","done","keep"].map(st =>
          `<button class="st-btn ${a.status === st ? "active-" + st : ""}" onclick="setStatus('${a.id}','${st}')">${st === "wip" ? "In Progress" : st[0].toUpperCase() + st.slice(1)}</button>`
        ).join("")}
      </div>
      <textarea class="notes" placeholder="Notes / ideas / credit reminder..." oninput="saveNotesDebounced('${a.id}', this.value)">${esc(a.notes)}</textarea>
    </article>`;
  }).join("");
}

refresh();
</script>
</body>
</html>
"""


class StudioHandler(http.server.BaseHTTPRequestHandler):
    def log_message(self, format: str, *args) -> None:
        return  # Keep terminal clean

    def _send_json(self, code: int, payload: dict) -> None:
        raw = json.dumps(payload).encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "application/json; charset=utf-8")
        self.send_header("Content-Length", str(len(raw)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(raw)

    def _read_json(self) -> dict:
        length = int(self.headers.get("Content-Length", "0"))
        body = self.rfile.read(length) if length > 0 else b"{}"
        return json.loads(body.decode("utf-8"))

    def do_GET(self) -> None:
        parsed = urllib.parse.urlparse(self.path)
        if parsed.path == "/":
            raw = HTML_PAGE.encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "text/html; charset=utf-8")
            self.send_header("Content-Length", str(len(raw)))
            self.end_headers()
            self.wfile.write(raw)
            return
        if parsed.path == "/api/state":
            self._send_json(200, build_state())
            return
        if parsed.path.startswith("/files/"):
            rel = urllib.parse.unquote(parsed.path[len("/files/"):])
            target = (ROOT / rel).resolve()
            try:
                target.relative_to(ROOT)
            except ValueError:
                self.send_error(403)
                return
            if not target.is_file():
                self.send_error(404)
                return
            ctype, _ = mimetypes.guess_type(str(target))
            data = target.read_bytes()
            self.send_response(200)
            self.send_header("Content-Type", ctype or "application/octet-stream")
            self.send_header("Content-Length", str(len(data)))
            self.send_header("Cache-Control", "no-store")
            self.end_headers()
            self.wfile.write(data)
            return
        self.send_error(404)

    def do_POST(self) -> None:
        parsed = urllib.parse.urlparse(self.path)
        if parsed.path == "/api/update":
            body = self._read_json()
            item_id = body.get("id")
            if item_id not in ASSET_BY_ID:
                self._send_json(400, {"error": "unknown asset id"})
                return
            prog = load_progress()
            entry = prog["items"].setdefault(item_id, {})
            if "status" in body and body["status"] in {"todo", "wip", "done", "keep"}:
                entry["status"] = body["status"]
            if "notes" in body and isinstance(body["notes"], str):
                entry["notes"] = body["notes"]
            save_progress(prog)
            self._send_json(200, {"ok": True, "updated_at": prog["updated_at"]})
            return

        if parsed.path == "/api/open-folder":
            body = self._read_json()
            rel = body.get("path", "")
            target = (ROOT / rel).resolve()
            try:
                target.relative_to(ROOT)
            except ValueError:
                self._send_json(403, {"error": "invalid path"})
                return
            folder = target if target.is_dir() else target.parent
            folder.mkdir(parents=True, exist_ok=True)
            try:
                if sys.platform.startswith("linux"):
                    subprocess.Popen(["xdg-open", str(folder)], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                elif sys.platform == "darwin":
                    subprocess.Popen(["open", str(folder)])
                else:
                    os.startfile(str(folder))  # type: ignore[attr-defined]
                self._send_json(200, {"ok": True, "folder": str(folder)})
            except Exception as e:
                self._send_json(500, {"error": str(e)})
            return

        if parsed.path == "/api/template":
            body = self._read_json()
            item_id = body.get("id")
            asset = ASSET_BY_ID.get(item_id)
            if not asset or not asset["path"].lower().endswith(".png"):
                self._send_json(400, {"error": "template only available for PNG assets"})
                return
            target = (ROOT / asset["path"]).resolve()
            try:
                target.relative_to(ROOT)
            except ValueError:
                self._send_json(403, {"error": "invalid path"})
                return
            if target.exists():
                self._send_json(409, {"error": "file already exists — not overwriting!"})
                return
            w, h = parse_target_dims(asset["size"])
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(make_starter_png(w, h))
            self._send_json(200, {"ok": True, "message": f"Created {w}x{h} starter PNG!"})
            return

        self.send_error(404)


def main() -> None:
    port = int(os.environ.get("ASSET_STUDIO_PORT", "0"))
    server = socketserver.TCPServer(("127.0.0.1", port), StudioHandler)
    actual_port = server.server_address[1]
    url = f"http://127.0.0.1:{actual_port}/"
    print(f"Kinetic Asset Studio running at {url}")
    print(f"Progress saves automatically to {PROGRESS_FILE}")
    print("Press Ctrl+C to quit.")
    if "--no-browser" not in sys.argv:
        threading.Timer(0.35, lambda: webbrowser.open(url)).start()
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        print("\nSaved! See you next session.")
    finally:
        server.server_close()


if __name__ == "__main__":
    main()
