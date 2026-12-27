//! Rockets on their way into orbit: fire and clouds at the pad, the column of smoke, the stages they drop, and how the
//! satellite is let go at the end. All of it is seen by everybody, whoever looks at the place: a launch cannot be
//! hidden. What it carries is only told to friends and to those with an uplink.

use super::colors;
use super::effects::{Bit, Effects, FIRE};
use super::icons::{self, Icon, Shape, flag};
use super::mass::{Copy, Lists, Step, Tint};
use super::orbital::{
    BOOSTER, CARRIER, CORE, FAIRING, HALF, MODELS, Parts, ROCKET, SIGN_PIXELS, STAGE, UPPER,
    model_of, sign_place,
};
use super::puffs::Puff;
use super::units::{Eye, level};
use crate::game::orbital::is_linked;
use crate::game::{Battle, PLAYER};
use crate::sim::buildings::BuildingKind;
use crate::sim::orbital::{ALTITUDE, Line, PAD_HEIGHT, Phase, SatKind};
use crate::sim::rounds::RoundView;
use crate::sim::weapons::Weapon;
use bevy::math::{Vec3Swizzles, vec3};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::f32::consts::{FRAC_PI_2, TAU};

/// Metres above the pad at which the boosters fall off, and then the first stage.
const DROPS: [f32; 2] = [620.0, 2200.0];
/// Origins of the parts above that of the rocket, as `tools/space_models.py` has them.
const BOOSTER_UP: f32 = 8.8;
const STAGE_UP: f32 = 9.3;
const UPPER_UP: f32 = 17.2;
const BOOSTER_ASIDE: f32 = 2.22;
/// Half the rocket is never smaller than so many pixels, on its pad and in flight.
const LEAST: [f32; 2] = [3.0, 9.0];
/// Up to this height its fire reaches the ground.
const NEAR_GROUND: f32 = 170.0;

const STEAM: Vec3 = vec3(0.47, 0.465, 0.45);
/// What the fire tears off the ground.
const DUST: Vec3 = vec3(0.34, 0.27, 0.19);
const HOT: Vec3 = vec3(1.0, 0.62, 0.22);
const WHITE: Vec3 = vec3(1.0, 0.90, 0.74);
const COLD: Vec3 = vec3(0.62, 0.80, 1.0);
/// What the wind does to smoke at the ground, in m/s; high above it is stronger.
const WIND: Vec3 = vec3(3.2, 0.0, 1.2);

/// Seconds after the rocket is there: the satellite leaves it, its wings open, it flies away, it is out of sight.
const LEAVES: f32 = 1.0;
const OPENS: [f32; 2] = [2.0, 4.6];
const DEPARTS: f32 = 5.8;
const GONE: f32 = 9.0;

fn smooth(from: f32, to: f32, v: f32) -> f32 {
    let t = ((v - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Flight {
    /// The pad: its place, the height the rocket stood at, and how it is turned.
    from: Vec3,
    yaw: f32,
    owner: u8,
    at: Vec3,
    age: f32,
    /// Stages it has dropped.
    dropped: usize,
    /// Number, kind and line of the satellite on it.
    sat: Option<(u32, SatKind, Line)>,
    /// Still among the rounds.
    flies: bool,
    /// Parts of clouds that are due.
    owed: f32,
}

/// Something that falls off.
struct Piece {
    model: usize,
    at: Vec3,
    velocity: Vec3,
    /// To which side it tips over.
    side: Vec2,
    yaw: f32,
    age: f32,
    lasts: f32,
    owner: u8,
}

/// A rocket has arrived.
struct Release {
    ground: Vec3,
    owner: u8,
    sat: Option<(SatKind, Line)>,
    age: f32,
    /// Where its parts were in the last picture: the stage, both halves of the nose and the satellite. They go along
    /// with the camera.
    placed: [Option<Vec3>; 4],
}

#[derive(Default)]
pub struct Launches {
    flights: HashMap<u32, Flight>,
    pieces: Vec<Piece>,
    releases: Vec<Release>,
    tick: u32,
}

/// What everything here is drawn with.
struct Brush<'a> {
    parts: &'a Parts<'a>,
    eye: &'a Eye,
    lists: &'a mut Lists,
    effects: &'a mut Effects,
    over: &'a mut Vec<Icon>,
    dt: f32,
    now: f32,
    /// How far what is drawn next has come since the last picture.
    step: Step,
}

impl Brush<'_> {
    /// `size` is that of the model, whose half height is `half`.
    fn model(&mut self, which: usize, half: f32, copy: Copy, at: Vec3) {
        if let Some(pixels) = self.eye.pixels(at, half) {
            let model = self.parts.models[which][level(pixels)];
            self.lists.moving(model, copy, self.step);
        }
    }

    fn sign(&mut self, at: Vec3, glyph: u8, owner: u8) {
        let Some(spot) = self.eye.spot(at) else {
            return;
        };
        // It blinks, so that one looks there.
        let beat = 1.0 + 0.10 * (self.now * 7.0).sin();
        let color = colors::of(owner as usize);
        let size = SIGN_PIXELS * beat;
        let icon = Icon::new(spot, size, glyph, Shape::Diamond, color, flag::FIRES);
        self.over.push(icon);
    }

    /// Fire out of an engine whose bell is `wide`: a white core in yellow in orange, with knots of light in it.
    fn flame(&mut self, exit: Vec3, wide: f32, long: f32, power: f32) {
        if power < 0.02 || self.eye.pixels(exit, long).is_none() {
            return;
        }
        let beat =
            1.0 + 0.07 * (self.now * 61.0 + wide * 9.0).sin() + 0.05 * (self.now * 97.0).cos();
        let long = long * beat * (0.35 + 0.65 * power);
        let down = |far: f32| exit - Vec3::Y * far;
        let list = &mut self.effects.list;
        for (reach, half, color, cover, light) in [
            (1.0, 1.55, FIRE, 0.55, 9.0),
            (0.72, 1.05, HOT, 0.75, 20.0),
            (0.42, 0.62, WHITE, 0.95, 46.0),
        ] {
            let (tail, head) = (down(long * reach), down(-wide * 0.35));
            let light = light * power;
            list.push(Puff::streak(tail, head, wide * half, color, cover, light));
        }
        for i in 1..5 {
            let k = i as f32;
            let size = wide * (0.62 - 0.09 * k) * beat;
            let place = down(wide * 2.1 * k);
            let light = 34.0 * power;
            list.push(Puff::new(
                place,
                size,
                WHITE,
                0.55,
                light,
                k + self.now * 9.0,
            ));
        }
        // The air around it shines.
        let halo = Puff::new(
            down(long * 0.25),
            wide * 7.0,
            HOT,
            0.10 * power,
            7.0,
            self.now * 2.0,
        );
        list.push(halo);
    }
}

/// Bits of smoke for so many metres of the way, wide enough to be seen from afar.
fn column(brush: &mut Brush, exit: Vec3, step: f32, wide: f32, lasts: f32, high: f32) {
    let wide = wide.max(1.7 * brush.eye.grain(exit));
    let count = (step / (wide * 0.4)).ceil().min(60.0) as usize;
    for i in 0..count {
        let effects = &mut *brush.effects;
        let back = step * (i as f32 + effects.roll()) / count as f32;
        let (any, part) = (effects.any_way(), effects.roll());
        let wide = wide * (0.75 + 0.5 * part);
        let lasts = lasts * (0.75 + 0.5 * effects.roll());
        // The lowest ones rise, or they would grow into the ground.
        let rise = (1.0 - high / 60.0).max(0.0) * wide * 2.3 / lasts;
        let bit = Bit {
            at: exit - Vec3::Y * back + any * wide * 0.2,
            velocity: any * wide * 0.25,
            // Winds differ from height to height and bend the column.
            drift: Vec3::Y * rise
                + WIND * (0.6 + high / 900.0)
                + vec3((high / 410.0).sin(), 0.0, (high / 290.0).cos()) * 3.0,
            lasts,
            size: (wide * 0.6, wide * 2.3),
            color: STEAM * (0.85 + 0.35 * part),
            cover: 0.62,
            turn: effects.roll() * TAU,
            warm: 0.55,
            ..default()
        };
        effects.add(bit);
    }
}

impl Launches {
    /// Draws everything that is on its way, and takes note of what has begun or ended since the last picture.
    pub fn show(
        &mut self,
        battle: &Battle,
        parts: &Parts,
        (dt, now): (f32, f32),
        eye: &Eye,
        lists: &mut Lists,
        effects: &mut Effects,
        over: &mut Vec<Icon>,
    ) {
        let state = &battle.snapshot;
        if state.tick < self.tick {
            *self = Self::default();
        }
        self.tick = state.tick;
        let brush = &mut Brush {
            parts,
            eye,
            lists,
            effects,
            over,
            dt,
            now,
            step: Step::default(),
        };
        self.flights.values_mut().for_each(|f| f.flies = false);
        let rockets = state.rounds.iter();
        for round in rockets.filter(|r| r.weapon == Weapon::SpaceRocket) {
            let flight = self
                .flights
                .entry(round.number)
                .or_insert_with(|| Flight::new(battle, round));
            flight.flies = true;
            // As far as it has come since the last picture, however long ago that was.
            let before = flight.at;
            flight.at = round.last.lerp(round.at, battle.share);
            brush.step = Step::new(flight.at - before, 0.0);
            let step = (flight.at.y - before.y).max(0.0);
            flight.age += dt;
            let aboard = |phase: Phase| phase == Phase::Climbs(round.number);
            if let Some(sat) = state.orbit.sats.iter().find(|s| aboard(s.phase)) {
                flight.sat = Some((sat.id, sat.kind, sat.line));
            }
            flight.climb(brush, step, &mut self.pieces);
        }
        for (_, flight) in self.flights.extract_if(|_, f| !f.flies) {
            let there = match flight.sat {
                Some((id, ..)) => state.orbit.sat(id).is_some_and(|s| s.is_up()),
                None => flight.at.y > ALTITUDE * 0.9,
            };
            if there {
                self.releases.push(Release {
                    ground: flight.from,
                    owner: flight.owner,
                    sat: flight.sat.map(|s| (s.1, s.2)),
                    age: 0.0,
                    placed: [None; 4],
                });
            } else {
                flight.breaks(&mut self.pieces);
            }
        }
        self.pieces.retain_mut(|piece| piece.fall(brush));
        brush.step = Step::default();
        if !self.releases.is_empty() {
            let friends = state.relations.friends[PLAYER as usize];
            let linked = is_linked(state);
            self.releases.retain_mut(|release| {
                let known = linked || friends >> release.owner & 1 != 0;
                release.show(known, brush)
            });
        }
        self.vent(battle, brush);
    }

    /// Cold gas blows off from rockets that wait on their pads.
    fn vent(&self, battle: &Battle, brush: &mut Brush) {
        let state = &battle.snapshot;
        for pad in state.orbit.pads.iter().filter(|p| p.is_ready()) {
            let Some(b) = state.building(pad.id) else {
                continue;
            };
            let foot = vec3(b.at.x, battle.terrain.top(b.at) + PAD_HEIGHT, b.at.y);
            let shown = brush.eye.pixels(foot, HALF).is_some_and(|p| p > 30.0);
            if !shown || !state.fog.sees(b.at) || brush.effects.roll() > brush.dt * 14.0 {
                continue;
            }
            let effects = &mut *brush.effects;
            let (high, turn) = if effects.roll() < 0.6 {
                (18.2, 0.9)
            } else {
                (3.4, 4.0)
            };
            let out = Vec2::from_angle(b.angle + turn + effects.roll() * 0.3);
            let out = vec3(out.x, -0.15, out.y);
            let bit = Bit {
                at: foot + Vec3::Y * high + out * 1.6,
                velocity: out * 5.0,
                drift: WIND * 0.5 - Vec3::Y * 0.9,
                lasts: 1.8 + effects.roll() * 1.4,
                size: (0.3, 2.4),
                color: STEAM * 1.2,
                cover: 0.34,
                turn: effects.roll() * TAU,
                ..default()
            };
            effects.add(bit);
        }
    }

    /// Where rockets climb at the moment, whose they are, and for how long: for the map in the corner.
    pub fn seen(state: &crate::sim::runner::Snapshot) -> impl Iterator<Item = (Vec2, u8)> {
        let rockets = state.rounds.iter();
        let rockets = rockets.filter(|r| r.weapon == Weapon::SpaceRocket);
        rockets.map(|r| (r.at.xz(), r.owner))
    }
}

impl Flight {
    fn new(battle: &Battle, round: &RoundView) -> Self {
        let place = round.at.xz();
        let mut pads = battle.snapshot.buildings.iter();
        let pad = pads.find(|(_, b, _)| b.kind == BuildingKind::LaunchPad && b.at == place);
        Self {
            from: place.extend(battle.terrain.top(place) + PAD_HEIGHT).xzy(),
            yaw: pad.map_or(0.0, |p| p.1.angle),
            owner: round.owner,
            at: round.last,
            age: 0.0,
            // Whoever comes in late does not see again what has long fallen off.
            dropped: (0..2)
                .filter(|i| round.last.y > round_height(battle, place, *i))
                .count(),
            sat: None,
            flies: true,
            owed: 0.0,
        }
    }

    fn climb(&mut self, brush: &mut Brush, step: f32, pieces: &mut Vec<Piece>) {
        let high = self.at.y - self.from.y;
        while self.dropped < 2 && high > DROPS[self.dropped] {
            self.drop_stage(brush, pieces);
        }
        let grain = brush.eye.grain(self.at);
        let least = LEAST[0] + (LEAST[1] - LEAST[0]) * smooth(5.0, 300.0, high);
        let size = (least * grain / HALF).clamp(1.0, 9.0);
        let foot = self.at;
        let up = |metres: f32| foot + Vec3::Y * metres * size;
        let tint = Tint::new(colors::of(self.owner as usize), 0.0);
        let (model, origin) = [(ROCKET, 0.0), (CORE, 0.0), (UPPER, UPPER_UP)][self.dropped];
        let copy = Copy::new(up(origin), self.yaw, size, tint);
        brush.model(model, HALF * size, copy, up(HALF));

        // The engines come up while it is still held.
        let power = smooth(0.0, 0.55, self.age).max(smooth(1.0, 6.0, high));
        let aside = Vec2::from_angle(self.yaw).extend(0.0).xzy() * BOOSTER_ASIDE * size;
        // Close to the pad the fire has no room; in thin air it spreads.
        let room = (high + 7.0) / size;
        let thin = 1.0 + high / 2600.0;
        let exit = up(origin);
        match self.dropped {
            0 => {
                brush.flame(exit, 1.25 * size, 30f32.min(room) * size, power);
                for side in [aside, -aside] {
                    brush.flame(up(0.4) + side, 0.72 * size, 34f32.min(room) * size, power);
                }
            }
            1 => brush.flame(exit, 1.35 * thin * size, 30.0 * thin * size, 1.0),
            _ => brush.flame(exit, 0.95 * thin * size, 20.0 * thin * size, 1.0),
        }
        // Two boosters smoke far more than the clean fire of the other stages.
        let (wide, lasts) = match self.dropped {
            0 => (6.5 + high * 0.008, 24.0),
            1 => (7.0 + high * 0.0016, 15.0),
            _ => (6.0, 7.0),
        };
        if high > 2.0 {
            column(brush, exit - Vec3::Y * 9.0 * size, step, wide, lasts, high);
        }
        let near = 1.0 - smooth(NEAR_GROUND * 0.35, NEAR_GROUND, high);
        if near > 0.0 {
            self.scorch(brush, near * power, high);
        }
        // From afar a sign goes along; once the rocket is above the picture it stays over the pad.
        if grain > 0.55 || high > 260.0 {
            let tip = up(HALF * 2.0) + Vec3::Y * 34.0 * grain;
            let shown = brush.eye.spot(tip).is_some();
            let at = if shown && self.at.y < brush.eye.place().y {
                tip
            } else {
                sign_place(brush.eye.place(), self.from)
            };
            brush.sign(at, icons::ROCKET_SIGN, self.owner);
        }
    }

    /// Light on the ground, clouds out of the trench under the pad, and ice that falls off the tanks.
    fn scorch(&mut self, brush: &mut Brush, power: f32, high: f32) {
        let ground = self.from - Vec3::Y * (PAD_HEIGHT - 0.6);
        let beat = 1.0 + 0.12 * (brush.now * 43.0).sin();
        let light = power * beat;
        brush.effects.list.extend([
            Puff::glow(
                ground,
                Vec3::Y,
                115.0,
                HOT * vec3(1.0, 0.75, 0.5),
                0.10 * light,
            ),
            Puff::glow(ground, Vec3::Y, 48.0, HOT, 0.40 * light),
        ]);
        self.owed += brush.dt * 95.0 * power;
        // The side to which the trench is open.
        let open = self.yaw + FRAC_PI_2;
        let effects = &mut *brush.effects;
        while self.owed >= 1.0 {
            self.owed -= 1.0;
            let along = effects.roll() < 0.55 && high < 70.0;
            let turn = if along {
                open + (effects.roll() - 0.5) * 0.7
            } else {
                effects.roll() * TAU
            };
            let away = Vec2::from_angle(turn).extend(0.0).xzy();
            let speed = if along { 95.0 } else { 55.0 } * (0.35 + 1.1 * effects.roll());
            let start = if along { 13.0 } else { 7.0 };
            let part = effects.roll();
            let dusty = if along { 0.15 } else { 0.75 * effects.roll() };
            let bit = Bit {
                at: ground + away * start + Vec3::Y * 3.5,
                velocity: away * speed + Vec3::Y * speed * 0.10,
                // It rises as it grows, or the ground would cut it off.
                drift: WIND * 0.7 + Vec3::Y * (1.6 + 2.2 * part),
                lasts: 8.0 + 7.0 * effects.roll(),
                size: (3.5, 15.0 + 15.0 * part),
                color: STEAM.lerp(DUST, dusty) * (0.70 + 0.5 * part),
                cover: 0.60,
                turn: effects.roll() * TAU,
                warm: 0.7,
                ..default()
            };
            effects.add(bit);
            if effects.roll() < 0.5 {
                // Tongues of fire between the clouds.
                let lasts = 0.25 + effects.roll() * 0.3;
                let place = ground + away * start * 0.8 + Vec3::Y * 2.0;
                effects.fire(place, lasts, 6.0 + 5.0 * part, 8.0 * power);
            }
            if high < 60.0 && effects.roll() < 0.4 {
                let side = effects.any_way().with_y(0.0).normalize_or(Vec3::X);
                let up = 6.0 + effects.roll() * 20.0;
                let bit = Bit {
                    at: self.at + side * 1.7 + Vec3::Y * up,
                    velocity: side * 2.0,
                    lasts: 1.5,
                    size: (0.16, 0.08),
                    color: STEAM * 1.4,
                    cover: 0.9,
                    weight: 14.0,
                    streak: 0.05,
                    ..default()
                };
                effects.add(bit);
            }
        }
    }

    fn drop_stage(&mut self, brush: &mut Brush, pieces: &mut Vec<Piece>) {
        let speed = [200.0, 330.0][self.dropped];
        let out = Vec2::from_angle(self.yaw);
        let piece = |model: usize, up: f32, aside: f32, side: Vec2, push: f32, turn: f32| Piece {
            model,
            at: self.at + Vec3::Y * up + side.extend(0.0).xzy() * aside,
            velocity: vec3(side.x * push, speed, side.y * push),
            side,
            yaw: self.yaw + turn,
            age: 0.0,
            lasts: 7.0,
            owner: self.owner,
        };
        let size = 12.0f32.max(4.0 * brush.eye.grain(self.at));
        let place = if self.dropped == 0 {
            // Each one turns its outer side away from the rocket.
            pieces.push(piece(BOOSTER, BOOSTER_UP, BOOSTER_ASIDE, out, 26.0, 0.0));
            pieces.push(piece(
                BOOSTER,
                BOOSTER_UP,
                BOOSTER_ASIDE,
                -out,
                26.0,
                TAU / 2.0,
            ));
            self.at + Vec3::Y * 10.0
        } else {
            let side = out.perp();
            pieces.push(piece(STAGE, STAGE_UP, 0.0, side, 9.0, 0.0));
            self.at + Vec3::Y * UPPER_UP
        };
        self.dropped += 1;
        puff_out(brush.effects, place, size, vec3(0.0, speed * 0.6, 0.0));
    }

    /// Shot down: what is left of it tumbles to the ground.
    fn breaks(self, pieces: &mut Vec<Piece>) {
        let out = Vec2::from_angle(self.yaw + 0.7);
        for (model, up, side) in [(STAGE, STAGE_UP, out), (UPPER, UPPER_UP, -out)] {
            if model == STAGE && self.dropped == 2 {
                continue;
            }
            pieces.push(Piece {
                model,
                at: self.at + Vec3::Y * up,
                velocity: vec3(side.x * 24.0, 60.0, side.y * 24.0),
                side,
                yaw: self.yaw,
                age: 0.0,
                lasts: 9.0,
                owner: self.owner,
            });
        }
    }
}

fn round_height(battle: &Battle, place: Vec2, stage: usize) -> f32 {
    battle.terrain.top(place) + PAD_HEIGHT + DROPS[stage]
}

/// A ring of gas and a flash where two parts come away from each other.
fn puff_out(effects: &mut Effects, at: Vec3, size: f32, along: Vec3) {
    effects.fire(at, 0.22, size * 1.3, 22.0);
    for i in 0..14 {
        let away = Vec2::from_angle(i as f32 * TAU / 14.0 + effects.roll() * 0.3);
        let away = away.extend(0.0).xzy();
        let bit = Bit {
            at: at + away * size * 0.2,
            velocity: away * size * (2.6 + effects.roll()) + along,
            drift: WIND,
            lasts: 1.6 + effects.roll() * 1.2,
            size: (size * 0.25, size * 1.1),
            color: STEAM,
            cover: 0.42,
            turn: effects.roll() * TAU,
            ..default()
        };
        effects.add(bit);
    }
}

impl Piece {
    /// False when it is over.
    fn fall(&mut self, brush: &mut Brush) -> bool {
        let dt = brush.dt;
        self.age += dt;
        self.velocity *= 1.0 - (0.35 * dt).min(0.5);
        self.velocity.y -= 34.0 * dt;
        self.at += self.velocity * dt;
        self.yaw += 0.5 * dt;
        brush.step = Step::new(self.velocity * dt, 0.5 * dt);
        let grain = brush.eye.grain(self.at);
        let size = (LEAST[1] * 0.5 * grain / 8.0).clamp(1.0, 7.0);
        if self.age > self.lasts {
            // It breaks up high above the ground and harms nobody.
            let near = grain < 2.0;
            brush
                .effects
                .explode(self.at, 7.0 * size.sqrt(), near, false);
            return false;
        }
        let lean = 1.3 * (1.0 - (-self.age * 0.7).exp()) + 0.12 * (self.age * 2.3).sin();
        let side = self.side * lean.sin();
        let up = vec3(side.x, lean.cos(), side.y);
        let tint = Tint::new(colors::of(self.owner as usize), 0.0);
        let copy = Copy::new(self.at, self.yaw, size, tint).leaning(up);
        brush.model(self.model, 9.0 * size, copy, self.at);
        // It leaves a thin thread of smoke.
        let tail = self.at - up * 8.0 * size;
        let wide = 4.0f32.max(1.3 * grain);
        let way = self.velocity * dt;
        let count = (way.length() / (wide * 0.7)).ceil().min(12.0) as usize;
        for i in 0..count {
            let effects = &mut *brush.effects;
            let bit = Bit {
                at: tail - way * (i as f32 / count as f32),
                velocity: Vec3::ZERO,
                drift: WIND,
                lasts: 2.0 + effects.roll() * 1.5,
                size: (wide * 0.5, wide * 1.3),
                color: STEAM * 0.8,
                cover: 0.30,
                turn: effects.roll() * TAU,
                warm: if self.age < 1.6 { 0.4 } else { 0.0 },
                ..default()
            };
            effects.add(bit);
        }
        true
    }
}

impl Release {
    /// How far this part has come since the last picture.
    fn step(&mut self, part: usize, place: Vec3) -> Step {
        let before = self.placed[part].replace(place).unwrap_or(place);
        Step::new(place - before, 0.0)
    }

    /// The nose of the rocket opens, the satellite comes out, spreads its wings and leaves along its line. Orbits are
    /// far above the camera, so it is shown between the camera and the pad, where the signs of satellites are. False
    /// when it is over.
    fn show(&mut self, known: bool, brush: &mut Brush) -> bool {
        let begins = self.age == 0.0;
        // Also in a match that stands still it begins only once.
        self.age = (self.age + brush.dt).max(1e-4);
        let t = self.age;
        let eye = brush.eye.place();
        let at = release_place(eye, self.ground);
        let up = brush.eye.up();
        let grain = brush.eye.grain(at);
        let px = |pixels: f32| pixels * grain;
        let tint = Tint::new(colors::of(self.owner as usize), 0.0);
        if begins {
            let effects = &mut *brush.effects;
            effects.fire(at, 0.5, px(70.0), 30.0);
            for i in 0..40 {
                let away = Vec2::from_angle(i as f32 * TAU / 40.0).extend(0.0).xzy();
                let bit = Bit {
                    at: at + away * px(14.0),
                    velocity: away * px(230.0),
                    lasts: 1.1,
                    size: (px(9.0), px(30.0)),
                    color: COLD,
                    cover: 0.16,
                    light: 1.2,
                    turn: effects.roll() * TAU,
                    ..default()
                };
                effects.add(bit);
            }
        }
        if t < 0.7 {
            // One sees from everywhere that something has got there.
            let left = 1.0 - t / 0.7;
            shine(brush, at, px(150.0) * (1.3 - 0.3 * left), left * left);
        }

        // The last stage falls behind; it is 9 m high, each half of the nose 7.
        let sinks = smooth(1.4, 4.4, t);
        let size = px(62.0) / 8.8 * (1.0 - smooth(3.0, 4.4, t));
        if size > 0.02 * grain {
            let foot = at - up * px(40.0 + 90.0 * sinks);
            let copy = Copy::new(foot, 0.6, size, tint);
            brush.step = self.step(0, foot);
            brush.model(CARRIER, px(31.0), copy, foot);
            for (part, side) in [(1, 0.0), (2, TAU / 2.0)] {
                let yaw = 0.6 + side;
                let out = Vec2::from_angle(yaw);
                let open = smooth(0.15, 2.6, t);
                let lean = out * (1.25 * open).sin();
                let place = foot
                    + Vec3::Y * 11.4 * size
                    + up * (px(26.0) * open - px(80.0) * open * open)
                    + out.extend(0.0).xzy() * px(105.0) * open;
                let copy = Copy::new(place, yaw, size, tint);
                let tip = vec3(lean.x, 0.0, lean.y);
                brush.step = self.step(part, place);
                brush.model(FAIRING, px(31.0), copy.leaning(tip), place);
            }
        }

        if let Some((kind, line)) = self.sat {
            let way = (line[1] - line[0]).normalize_or(Vec2::X);
            let far = (t - DEPARTS).max(0.0);
            let out = way.extend(0.0).xzy();
            let place = at
                + up * px(52.0 * smooth(LEAVES - 0.8, LEAVES + 1.6, t) - 14.0)
                + (out + up * 0.25) * px(34.0) * far * far * far;
            let left = 1.0 - smooth(DEPARTS + 0.8, GONE, t);
            if known && t > 0.25 && left > 0.0 {
                let which = model_of(kind);
                // It grows out of the nose.
                let wide = px(62.0) * left * (0.35 + 0.65 * smooth(0.25, LEAVES + 1.0, t));
                let size = wide / MODELS[which].half;
                let across = if kind == SatKind::Hunter {
                    0.0
                } else {
                    FRAC_PI_2
                };
                let turns = 1.0 - smooth(LEAVES, DEPARTS, t);
                let yaw = way.to_angle() + across + turns * 1.9;
                let closed = 1.0 - smooth(OPENS[0], OPENS[1], t);
                let copy = Copy::new(place, yaw, size, tint).folded(closed);
                brush.step = self.step(3, place);
                brush.model(which, wide, copy, place);
            }
            if !known && t > LEAVES && left > 0.0 {
                // Without an uplink it is only a point of light.
                let beat = 0.7 + 0.3 * (t * 5.0).sin();
                shine(brush, place, px(34.0), beat * left);
            }
            let glint = 1.0 - ((t - OPENS[1] - 0.2) / 0.35).abs();
            if glint > 0.0 {
                shine(brush, place + up * px(6.0), px(44.0), glint);
            }
            if far > 0.0 && left > 0.0 {
                let back = place - out * px(12.0) * left;
                let tail = back - out * px(70.0) * left * smooth(0.0, 0.8, far);
                let list = &mut brush.effects.list;
                list.push(Puff::streak(
                    tail,
                    back,
                    px(5.0) * left,
                    COLD,
                    0.8,
                    22.0 * left,
                ));
            }
        }
        if t < GONE {
            let glyph = match self.sat {
                Some((kind, _)) if known => icons::satellite_sign(kind),
                _ => icons::ROCKET_SIGN,
            };
            let below = at - up * px(135.0);
            brush.sign(below, glyph, self.owner);
        }
        t < GONE
    }
}

/// Where a rocket that has arrived over this ground is shown: higher than the signs, clear of those of units.
fn release_place(eye: Vec3, ground: Vec3) -> Vec3 {
    if eye.y > ALTITUDE * 1.1 {
        ground.with_y(ALTITUDE)
    } else {
        ground + Vec3::Y * ((eye.y - ground.y) * 0.4).clamp(0.0, ALTITUDE)
    }
}

/// A light in the air: small and white in the middle, wide and faint around it.
fn shine(brush: &mut Brush, at: Vec3, size: f32, light: f32) {
    let toward = (brush.eye.place() - at).normalize_or(Vec3::Y);
    brush.effects.list.extend([
        Puff::glow(at, toward, size, COLD, 0.22 * light),
        Puff::glow(at, toward, size * 0.45, COLD, 0.45 * light),
        Puff::glow(at, toward, size * 0.16, Vec3::ONE, light),
    ]);
}
