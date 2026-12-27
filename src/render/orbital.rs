//! Satellites, their rockets and lasers (`OrbitalRenderSystem.cs`, `OrbitalOverlaySystem.cs`). Satellites fly far
//! above the camera, so each also has a sign between it and the land.

use super::colors;
use super::effects::Effects;
use super::icons::{self, Icon, Shape, flag};
use super::mass::{Copy, Lists, Step, Tint};
use super::puffs::Puff;
use super::units::{Eye, LEVELS, level};
use crate::game::orbital::is_linked;
use crate::game::{Battle, PLAYER};
use crate::sim::orbital::{ALTITUDE, PAD_HEIGHT, Sat, SatKind};
use bevy::math::{Vec3Swizzles, vec3};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

pub struct Figure {
    pub name: &'static str,
    /// Half its largest extent in metres.
    pub half: f32,
    pub shadow: bool,
}

const fn figure(name: &'static str, half: f32, shadow: bool) -> Figure {
    Figure { name, half, shadow }
}

/// The satellites in the order of `SatKind`, then the rocket and what it falls into. `tools/space_models.py` makes
/// them.
pub const MODELS: [Figure; 11] = [
    figure("Satellite", 6.9, false),
    figure("Icarus", 11.2, false),
    figure("OrbitalMissilePlatform", 20.4, false),
    figure("Hunter", 5.4, false),
    figure("SpaceRocket", HALF, true),
    figure("SpaceCore", HALF, true),
    figure("SpaceBooster", 8.7, true),
    figure("SpaceStage", 9.4, true),
    figure("SpaceUpper", 7.8, true),
    figure("SpaceCarrier", 4.4, false),
    figure("SpaceFairing", 3.8, false),
];
pub const ROCKET: usize = 4;
pub const CORE: usize = 5;
pub const BOOSTER: usize = 6;
pub const STAGE: usize = 7;
pub const UPPER: usize = 8;
pub const CARRIER: usize = 9;
pub const FAIRING: usize = 10;
/// Half the length of the rocket in metres.
pub const HALF: f32 = 16.4;
/// How much larger than life a satellite is drawn at its true height.
const LARGER: f32 = 6.0;
/// Half the width of a satellite that is shown over its sign, in pixels.
const SHOWN: f32 = 44.0;

pub const SIGN_PIXELS: f32 = 46.0;
const BEAM: Vec3 = Vec3::new(0.35, 0.9, 1.0);

/// Where the sign of a satellite is over this place on the ground: clearly above it, but still in the picture.
pub fn sign_place(eye: Vec3, ground: Vec3) -> Vec3 {
    let lift = (eye.y - ground.y) * 0.3;
    ground + Vec3::Y * lift.clamp(0.0, ALTITUDE)
}

pub fn model_of(kind: SatKind) -> usize {
    kind as usize
}

/// Numbers of the models, and that of the streak the laser is made of.
pub struct Parts<'a> {
    pub models: &'a [[usize; LEVELS]; MODELS.len()],
    pub streak: usize,
}

impl Parts<'_> {
    fn upright(&self, foot: Vec3, (yaw, owner): (f32, u8), eye: &Eye, lists: &mut Lists) {
        let middle = foot + Vec3::Y * HALF;
        if let Some(pixels) = eye.pixels(middle, HALF) {
            let size = (3.0 / pixels).clamp(1.0, 9.0);
            let tint = Tint::new(colors::of(owner as usize), 0.0);
            let model = self.models[ROCKET][level(pixels)];
            lists[model].push(Copy::new(foot, yaw, size, tint));
        }
    }

    pub fn show(
        &self,
        battle: &Battle,
        now: f32,
        (chosen, placed): (Option<u32>, &mut HashMap<u32, Vec3>),
        eye: &Eye,
        lists: &mut Lists,
        effects: &mut Effects,
        over: &mut Vec<Icon>,
    ) {
        let state = &battle.snapshot;
        let terrain = &*battle.terrain;
        let friends = state.relations.friends[PLAYER as usize];
        for pad in state.orbit.pads.iter().filter(|p| p.is_ready()) {
            let Some(b) = state.building(pad.id) else {
                continue;
            };
            if friends >> pad.owner & 1 != 0 || state.fog.sees(b.at) {
                let foot = vec3(b.at.x, terrain.top(b.at) + PAD_HEIGHT, b.at.y);
                self.upright(foot, (b.angle, pad.owner), eye, lists);
            }
        }
        // One that was not drawn in the last picture has no place there.
        let before = std::mem::take(placed);
        if state.orbit.sats.is_empty() {
            return;
        }
        let linked = is_linked(state);
        for sat in &state.orbit.sats {
            let Some(p) = sat.at(battle.share) else {
                continue;
            };
            let at = vec3(p.x, ALTITUDE, p.y);
            // A laser is seen by everybody who sees what it burns.
            let burns = sat.beam.map(|b| b.0);
            let seen = |to: Vec2| friends >> sat.owner & 1 != 0 || state.fog.sees(to);
            if let Some(to) = burns.filter(|to| seen(*to)) {
                self.beam(
                    at,
                    to.extend(terrain.top(to)).xzy(),
                    now,
                    eye,
                    lists,
                    effects,
                );
            }
            if !linked {
                continue;
            }
            let color = colors::of(sat.owner as usize);
            let ground = vec3(p.x, terrain.top(p), p.y);
            let Some(spot) = eye.spot(sign_place(eye.place(), ground)) else {
                continue;
            };
            self.satellite(
                sat,
                color,
                ground,
                (now, burns.is_some()),
                (eye, &before, placed),
                lists,
                effects,
            );
            let picked = chosen == Some(sat.id);
            let flags = if picked { flag::PICKED } else { 0 }
                | if burns.is_some() { flag::FIRES } else { 0 };
            let glyph = icons::satellite_sign(sat.kind);
            over.push(Icon::new(
                spot,
                SIGN_PIXELS,
                glyph,
                Shape::Diamond,
                color,
                flags,
            ));
            // What is left of its warheads or missiles; only its owner knows.
            if sat.owner == PLAYER && sat.kind.ammo() > 0 {
                let left = f32::from(sat.ammo) / f32::from(sat.kind.ammo());
                over.push(Icon::bar(spot + Vec2::Y * SIGN_PIXELS * 0.62, 34.0, left));
            }
        }
    }

    /// At its height if the camera is above it; else it hovers over its sign, as large as one can see it well.
    fn satellite(
        &self,
        sat: &Sat,
        color: Vec3,
        ground: Vec3,
        (now, burns): (f32, bool),
        (eye, before, placed): (&Eye, &HashMap<u32, Vec3>, &mut HashMap<u32, Vec3>),
        lists: &mut Lists,
        effects: &mut Effects,
    ) {
        let which = model_of(sat.kind);
        let place = eye.place();
        let (at, size) = if place.y > ALTITUDE * 1.1 {
            (ground.with_y(ALTITUDE), LARGER)
        } else {
            let sign = sign_place(place, ground);
            let grain = eye.grain(sign);
            // Close to the ground there is no room for it.
            let wide = SHOWN * ((place.y - ground.y - 120.0) / 260.0).clamp(0.0, 1.0);
            let lift = (SIGN_PIXELS * 0.5 + wide * 0.75) * grain;
            (sign + eye.up() * lift, wide * grain / MODELS[which].half)
        };
        let half = MODELS[which].half * size;
        let Some(pixels) = eye.pixels(at, half).filter(|p| *p > 1.0) else {
            return;
        };
        // Wings lie across the way, only a hunter flies head first.
        let across = if sat.kind == SatKind::Hunter {
            0.0
        } else {
            FRAC_PI_2
        };
        let yaw = (sat.line[1] - sat.line[0]).to_angle() + across;
        let copy = Copy::new(at, yaw, size, Tint::new(color, 0.0));
        // Over its sign it goes along with the camera.
        placed.insert(sat.id, at);
        let step = Step::new(at - *before.get(&sat.id).unwrap_or(&at), 0.0);
        lists.moving(self.models[which][level(pixels)], copy, step);
        // A lamp that flashes, and the lens while it burns.
        let beat = (now * 0.8 + sat.id as f32 * 0.37).fract();
        if beat < 0.12 {
            let lamp = at + Vec3::Y * half * 0.22;
            let light = 20.0 * (1.0 - beat / 0.12);
            let puff = Puff::new(
                lamp,
                half * 0.16,
                color.lerp(Vec3::ONE, 0.5),
                0.8,
                light,
                0.0,
            );
            effects.list.push(puff);
        }
        if burns {
            let lens = at - Vec3::Y * half * 0.36;
            let light = 12.0 + 4.0 * (now * 47.0).sin();
            effects
                .list
                .push(Puff::new(lens, half * 0.3, BEAM, 0.8, light, now * 3.0));
        }
    }

    fn beam(
        &self,
        from: Vec3,
        to: Vec3,
        now: f32,
        eye: &Eye,
        lists: &mut Lists,
        effects: &mut Effects,
    ) {
        let way = to - from;
        let flat = way.xz().length().max(0.01);
        let flicker = 1.0 + 0.15 * (now * 47.0).sin();
        let pixels = eye.pixels(to, 1.0).unwrap_or(1.0).max(0.01);
        let wide = (1.6 * flicker).max(1.2 / pixels);
        let beam = Copy::new(from, way.z.atan2(way.x), wide, Tint::new(BEAM, 0.9));
        lists[self.streak].push(beam.stretched(way.length(), way.y / flat));
        // Its light, thinner and thinner upwards: far from the ground nobody looks at it.
        const HALOS: usize = 90;
        for i in 0..HALOS {
            let share = i as f32 / HALOS as f32;
            let place = to - way.normalize_or(Vec3::NEG_Y) * (4.0 + share * 340.0);
            let size = 7.0 * flicker;
            if eye.pixels(place, size).is_some_and(|p| p > 0.5) {
                let (turn, cover) = (i as f32 * 1.3 + now * 5.0, 0.13 * (1.0 - share));
                let halo = Puff::new(place, size, BEAM, cover, 5.0, turn);
                effects.list.push(halo);
            }
        }
        let glare = 12.0 * flicker;
        let place = to + Vec3::Y * 9.0;
        effects
            .list
            .push(Puff::new(place, glare, BEAM, 0.5, 9.0, now * 3.0 % TAU));
    }
}
