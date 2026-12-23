//! Satellites, their rockets and lasers (`OrbitalRenderSystem.cs`, `OrbitalOverlaySystem.cs`). Satellites fly far
//! above the camera, so each also has a sign between it and the land.

use super::effects::Effects;
use super::icons::{self, Icon, Shape, flag};
use super::mass::{Copy, Lists, Tint};
use super::puffs::Puff;
use super::units::{COLORS, Eye, LEVELS, level};
use crate::game::orbital::is_linked;
use crate::game::{Battle, PLAYER};
use crate::sim::orbital::{ALTITUDE, PAD_HEIGHT, SatKind};
use crate::sim::rounds::RoundView;
use crate::sim::weapons::Weapon;
use bevy::math::{Vec3Swizzles, vec3};
use bevy::prelude::*;
use std::f32::consts::TAU;

/// Models and how much larger than life they are drawn. A hunter looks like a recon satellite.
pub const MODELS: [(&str, f32); 4] = [
    ("Satellite", 6.0),
    ("Icarus", 6.0),
    ("OrbitalMissilePlatform", 6.0),
    ("SpaceRocket", 1.0),
];
const ROCKET: usize = 3;
/// Half the length of the rocket in metres.
const HALF: f32 = 16.4;

const SIGN_PIXELS: f32 = 46.0;
const BEAM: Vec3 = Vec3::new(0.35, 0.9, 1.0);

/// Where the sign of a satellite is over this place on the ground: clearly above it, but still in the picture.
pub fn sign_place(eye: Vec3, ground: Vec3) -> Vec3 {
    let lift = (eye.y - ground.y) * 0.3;
    ground + Vec3::Y * lift.clamp(0.0, ALTITUDE)
}

/// Numbers of the models, and that of the streak the laser is made of.
pub struct Parts<'a> {
    pub models: &'a [[usize; LEVELS]; MODELS.len()],
    pub streak: usize,
}

impl Parts<'_> {
    fn upright(&self, foot: Vec3, owner: u8, eye: &Eye, lists: &mut Lists) {
        let middle = foot + Vec3::Y * HALF;
        if let Some(pixels) = eye.pixels(middle, HALF) {
            let size = (3.0 / pixels).clamp(1.0, 5.0);
            let tint = Tint::new(COLORS[owner as usize], 0.0);
            let model = self.models[ROCKET][level(pixels)];
            lists[model].push(Copy::new(foot, 0.0, size, tint));
        }
    }

    /// A rocket that climbs; the clouds at the pad are part of it.
    pub fn climb(
        &self,
        round: &RoundView,
        (share, step): (f32, f32),
        ground: f32,
        eye: &Eye,
        lists: &mut Lists,
        effects: &mut Effects,
    ) {
        let foot = round.last.lerp(round.at, share);
        self.upright(foot, round.owner, eye, lists);
        if eye.pixels(foot, HALF).is_none_or(|p| p < 0.3) {
            return;
        }
        effects.trail(
            foot + Vec3::Y * 9.0,
            Vec3::Y,
            Weapon::SpaceRocket,
            9.0,
            step,
        );
        if foot.y - ground < 160.0 && step > 0.0 {
            effects.blow_off(foot.with_y(ground + 3.0), step);
        }
    }

    pub fn show(
        &self,
        battle: &Battle,
        now: f32,
        chosen: Option<u32>,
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
            if friends >> pad.owner & 1 != 0 || state.visible_to(friends, b.at) {
                let foot = vec3(b.at.x, terrain.top(b.at) + PAD_HEIGHT, b.at.y);
                self.upright(foot, pad.owner, eye, lists);
            }
        }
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
            let seen = |to: Vec2| friends >> sat.owner & 1 != 0 || state.visible_to(friends, to);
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
            let color = COLORS[sat.owner as usize];
            let which = match sat.kind {
                SatKind::Recon | SatKind::Hunter => 0,
                SatKind::Laser => 1,
                SatKind::Platform => 2,
            };
            let half = 12.0 * MODELS[which].1;
            if let Some(pixels) = eye.pixels(at, half) {
                let yaw = (sat.line[1] - sat.line[0]).to_angle();
                let copy = Copy::new(at, yaw, 1.0, Tint::new(color, 0.0));
                lists[self.models[which][level(pixels)]].push(copy);
            }
            let ground = vec3(p.x, terrain.top(p), p.y);
            let Some(spot) = eye.spot(sign_place(eye.place(), ground)) else {
                continue;
            };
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
