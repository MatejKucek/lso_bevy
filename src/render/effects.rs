//! Explosions, clouds of smoke, trails, flares and burnt ground. They only follow from what has happened; the
//! simulation knows nothing of them.

use super::puffs::Puff;
use super::units::Eye;
use crate::sim::Burst;
use crate::sim::runner::{Happened, Snapshot};
use crate::sim::terrain::Terrain;
use crate::sim::units::TICKS;
use crate::sim::weapons::{Flight, Warhead, Weapon};
use bevy::math::{Vec3Swizzles, vec3};
use bevy::prelude::*;
use std::f32::consts::TAU;

pub const FIRE: Vec3 = Vec3::new(1.0, 0.36, 0.06);
/// Dark smoke of burning things, that of motors and of smoke shells, and earth.
pub const SOOT: Vec3 = Vec3::new(0.035, 0.032, 0.03);
const VAPOUR: Vec3 = Vec3::new(0.55, 0.55, 0.54);
const SCREEN: Vec3 = Vec3::new(0.60, 0.61, 0.62);
/// Water that is thrown up.
const SPRAY: Vec3 = Vec3::new(0.72, 0.78, 0.80);
const EARTH: Vec3 = Vec3::new(0.13, 0.10, 0.07);
/// Smoke in the light of a rocket's fire.
const GLOWING: Vec3 = Vec3::new(1.0, 0.50, 0.17);
const SPARK: Vec3 = Vec3::new(0.25, 0.55, 1.0);

/// Something that moves, grows and fades.
#[derive(Default)]
pub(super) struct Bit {
    pub at: Vec3,
    pub velocity: Vec3,
    /// What the wind and its own heat do to it all the time; the air does not stop this.
    pub drift: Vec3,
    pub age: f32,
    pub lasts: f32,
    /// Radius at the beginning and at the end.
    pub size: (f32, f32),
    pub color: Vec3,
    pub cover: f32,
    pub light: f32,
    /// Seconds for which it shines in the fire it comes from.
    pub warm: f32,
    pub turn: f32,
    /// How fast it falls faster, in m/sÂ²; what has none is held by the air.
    pub weight: f32,
    /// Drawn as a streak, as long as its way in this many seconds.
    pub streak: f32,
    /// Height below which it does not fall.
    pub floor: Option<f32>,
}

struct Mark {
    at: Vec3,
    normal: Vec3,
    size: f32,
    age: f32,
    turn: f32,
    /// White water, which spreads and is soon gone.
    foam: bool,
}

/// The cloud of an atomic explosion.
struct Mushroom {
    at: Vec3,
    age: f32,
    /// It went off high up and has no stem.
    high: bool,
}

#[derive(Default)]
pub struct Effects {
    bits: Vec<Bit>,
    marks: Vec<Mark>,
    mushrooms: Vec<Mushroom>,
    dice: u32,
    /// What there is to draw in this frame.
    pub list: Vec<Puff>,
}

const MOST_BITS: usize = 16_000;
const MOST_MARKS: usize = 2500;
/// Seconds a burnt mark stays, and a mushroom cloud.
const MARK_STAYS: f32 = 90.0;
const FOAM_STAYS: f32 = 9.0;
const MUSHROOM: f32 = 24.0;

impl Effects {
    pub(super) fn roll(&mut self) -> f32 {
        self.dice = self.dice.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.dice >> 8) as f32 / (1 << 24) as f32
    }

    /// From -1 to 1 in each direction.
    pub(super) fn any_way(&mut self) -> Vec3 {
        vec3(self.roll(), self.roll(), self.roll()) * 2.0 - 1.0
    }

    pub(super) fn add(&mut self, bit: Bit) {
        if self.bits.len() < MOST_BITS {
            self.bits.push(bit);
        }
    }

    pub fn smoke(&mut self, at: Vec3, lasts: f32, size: f32, color: Vec3, cover: f32) {
        let turn = self.roll() * TAU;
        let drift = self.any_way() * size * 0.12;
        self.add(Bit {
            at,
            velocity: drift + vec3(0.8, 1.6, 0.0),
            age: 0.0,
            lasts,
            size: (size * 0.35, size),
            color,
            cover,
            light: 0.0,
            turn,
            ..default()
        });
    }

    pub fn fire(&mut self, at: Vec3, lasts: f32, size: f32, light: f32) {
        let turn = self.roll() * TAU;
        self.add(Bit {
            at,
            velocity: Vec3::Y * size * 0.3,
            age: 0.0,
            lasts,
            size: (size * 0.4, size),
            color: FIRE,
            cover: 0.9,
            light,
            turn,
            ..default()
        });
    }

    /// An explosion of this radius. Small ones and those far away are simple.
    pub fn explode(&mut self, at: Vec3, size: f32, near: bool, ground: bool) {
        self.fire(at, 0.12, size * 1.1, 26.0);
        if near {
            self.sparks(at, size);
        }
        let count = if near { 5 } else { 1 };
        for _ in 0..count {
            let way = self.any_way();
            let way = way.with_y(way.y.abs()) * size * 0.45;
            let lasts = 0.35 + self.roll() * 0.3;
            self.fire(at + way, lasts, size * 0.7, 9.0);
        }
        for _ in 0..count {
            let way = self.any_way();
            let way = way.with_y(way.y.abs() + 0.4) * size * 0.5;
            let lasts = 1.6 + self.roll() * 1.8;
            let (wide, shade) = (0.8 + self.roll() * 0.6, 1.2 + self.roll() * 1.6);
            self.smoke(at + way, lasts, size * wide, SOOT * shade, 0.7);
        }
        if ground && near {
            // Dust runs out over the ground, and clods of earth fly in bows.
            for i in 0..6 {
                let away = Vec2::from_angle(i as f32 * TAU / 6.0 + self.roll());
                let turn = self.roll() * TAU;
                let lasts = 0.9 + self.roll() * 0.5;
                self.add(Bit {
                    at,
                    velocity: vec3(away.x, 0.12, away.y) * size * 2.4,
                    age: 0.0,
                    lasts,
                    size: (size * 0.3, size * 0.9),
                    color: EARTH,
                    cover: 0.55,
                    light: 0.0,
                    turn,
                    ..default()
                });
            }
            for _ in 0..7 {
                let away = Vec2::from_angle(self.roll() * TAU) * (0.25 + self.roll() * 0.7);
                let up = 1.0 + self.roll() * 1.3;
                self.add(Bit {
                    at,
                    velocity: vec3(away.x, up, away.y) * size * 1.9,
                    lasts: 0.8 + up * 0.6,
                    size: (size * 0.10, size * 0.20),
                    color: EARTH * 0.6,
                    cover: 0.95,
                    weight: size * 2.8,
                    streak: 0.10,
                    ..default()
                });
            }
        }
    }

    /// Glowing pieces that fly away from an explosion.
    fn sparks(&mut self, at: Vec3, size: f32) {
        for _ in 0..9 {
            let way = self.any_way();
            let way = way.with_y(way.y.abs() + 0.25).normalize_or(Vec3::Y);
            let (speed, lasts) = (4.0 + self.roll() * 5.0, 0.35 + self.roll() * 0.55);
            self.add(Bit {
                at: at + way * size * 0.3,
                velocity: way * size * speed,
                lasts,
                size: (size * 0.045, size * 0.02),
                color: FIRE,
                cover: 1.0,
                light: 24.0,
                weight: size * 4.0,
                streak: 0.07,
                ..default()
            });
        }
    }

    /// What an explosion in the water throws up: a column that falls back, spray around it, and foam that stays.
    pub fn splash(&mut self, at: Vec3, size: f32) {
        for i in 0..18 {
            let column = i % 3 == 0;
            let (turn, up) = (self.roll() * TAU, self.roll());
            let away = Vec2::from_angle(i as f32 * TAU / 18.0 + up);
            let (up, away) = if column {
                (1.6 + up * 1.2, away * 0.12)
            } else {
                (0.7 + up * 0.9, away * (0.35 + self.roll() * 0.6))
            };
            self.add(Bit {
                at,
                velocity: vec3(away.x, up, away.y) * size * 1.6,
                lasts: 0.5 + up * 1.1,
                size: (size * 0.25, size * if column { 0.9 } else { 0.8 }),
                color: SPRAY,
                cover: if column { 0.6 } else { 0.4 },
                turn,
                weight: size * 2.9,
                floor: Some(at.y + size * 0.2),
                ..default()
            });
        }
        self.leave(Mark {
            at: at + Vec3::Y * 0.05,
            normal: Vec3::Y,
            size: size * 1.5,
            age: 0.0,
            turn: at.x,
            foam: true,
        });
    }

    fn mark(&mut self, terrain: &Terrain, at: Vec2, size: f32) {
        let turn = self.roll() * TAU;
        self.leave(Mark {
            at: vec3(at.x, terrain.height(at), at.y),
            normal: terrain.normal(at),
            size,
            age: 0.0,
            turn,
            foam: false,
        });
    }

    fn leave(&mut self, mark: Mark) {
        if self.marks.len() >= MOST_MARKS {
            self.marks.swap_remove(0);
        }
        self.marks.push(mark);
    }

    fn burst(&mut self, burst: &Burst, terrain: &Terrain, eye: &Eye) {
        let def = burst.weapon.with(burst.ammo);
        let p = burst.at.xz();
        let height = burst.at.y - terrain.top(p);
        let on_land = height < 5.0 && terrain.height(p) > 0.0;
        if burst.shot_down {
            // A satellite or its rocket is large, and far away.
            let large = burst.weapon == Weapon::SpaceRocket;
            let size = if large { 34.0 } else { 3.0 };
            self.explode(burst.at, size, large, false);
            return;
        }
        if burst.weapon == Weapon::Beam {
            // It comes in every tick as long as the laser burns.
            let place = burst.at + self.any_way().with_y(0.3) * def.blast() * 0.5;
            self.fire(place, 0.5, 11.0, 7.0);
            self.smoke(place, 4.0, 20.0, SOOT * 1.6, 0.6);
            if on_land && self.roll() < 0.15 {
                self.mark(terrain, place.xz(), def.blast() * 0.6);
            }
            return;
        }
        match def.warhead {
            Warhead::Nuclear => {
                self.mushrooms.push(Mushroom {
                    at: burst.at,
                    age: 0.0,
                    high: height > 100.0,
                });
                if on_land {
                    self.mark(terrain, p, 120.0);
                }
            }
            // The cloud itself comes from the simulation.
            Warhead::Smoke => self.smoke(burst.at + Vec3::Y * 3.0, 1.5, 14.0, SCREEN, 0.8),
            Warhead::Emp => {
                self.add(Bit {
                    at: burst.at + Vec3::Y * 10.0,
                    velocity: Vec3::ZERO,
                    age: 0.0,
                    lasts: 0.7,
                    size: (20.0, def.blast()),
                    color: SPARK,
                    cover: 0.35,
                    light: 5.0,
                    turn: 0.0,
                    ..default()
                });
                self.explode(burst.at, 6.0, true, false);
            }
            _ => {
                let part = if def.warhead == Warhead::Cluster {
                    8.0
                } else {
                    1.0
                };
                let hot = if def.warhead == Warhead::Thermobaric {
                    1.6
                } else {
                    1.0
                };
                let size = ((def.damage / part).sqrt() * 0.75 * hot).clamp(2.0, 16.0);
                let near = eye.pixels(burst.at, size).is_some_and(|p| p > 4.0);
                if height < 3.0 && terrain.height(p) <= 0.0 {
                    let surface = burst.at.with_y(terrain.top(p));
                    self.splash(surface, size);
                    if height < -1.0 {
                        return;
                    }
                }
                self.explode(burst.at, size, near, on_land);
                if on_land && size > 3.5 {
                    self.mark(terrain, p, size * 0.9);
                }
            }
        }
    }

    /// Takes over what has happened in the last tick.
    pub fn remember(
        &mut self,
        happened: &mut Happened,
        state: &Snapshot,
        terrain: &Terrain,
        eye: &Eye,
    ) {
        for burst in happened.bursts.drain(..) {
            // Rockets are seen by everybody, and so is their end.
            let high =
                matches!(burst.weapon, Weapon::Icbm | Weapon::SpaceRocket) || burst.at.y > 5000.0;
            if high || state.fog.sees(burst.at.xz()) {
                self.burst(&burst, terrain, eye);
            }
        }
        for at in happened.flares.drain(..) {
            for side in [-1.0, 0.0, 1.0] {
                let way = self.any_way() * 5.0;
                self.add(Bit {
                    at,
                    velocity: way + vec3(side * 12.0, -14.0, side * 9.0),
                    age: 0.0,
                    lasts: 2.6,
                    size: (1.3, 0.8),
                    color: vec3(1.0, 0.75, 0.45),
                    cover: 1.0,
                    light: 40.0,
                    turn: 0.0,
                    ..default()
                });
            }
        }
        for b in happened.collapses.drain(..) {
            if !state.fog.sees(b.at) {
                continue;
            }
            let half = b.kind.def().half;
            let y = terrain.height(b.at);
            let count = (half.x * half.y / 12.0).clamp(4.0, 26.0) as usize;
            for i in 0..count {
                let p = vec3(self.roll(), 0.0, self.roll()) * 2.0 - 1.0;
                let p = b.frame().outer(p.xz() * half);
                let at = vec3(p.x, y + 2.0, p.y);
                if i % 3 == 0 {
                    self.explode(at, 5.0, true, true);
                }
                let lasts = 3.0 + self.roll() * 3.0;
                self.smoke(at, lasts, 11.0, EARTH * 1.8, 0.75);
            }
            self.mark(terrain, b.at, half.max_element() * 1.2);
        }
    }

    /// The trail behind a rocket or missile that was at `from` in the last picture, `since` metres after its last
    /// cloud. Gives back how many it is now, so that clouds are equally far from each other at any frame rate.
    pub fn trail(
        &mut self,
        at: Vec3,
        (from, since): (Vec3, f32),
        way: Vec3,
        weapon: Weapon,
        half: f32,
    ) -> f32 {
        let step = at.distance(from);
        let places = |gap: f32| {
            let count = ((since + step) / gap).min(200.0) as usize;
            let place = move |i: usize| {
                let part = ((i + 1) as f32 * gap - since) / step.max(1e-3);
                from.lerp(at, part) - way * half
            };
            (count, place, (since + step) % gap)
        };
        let flight = weapon.def().flight;
        if matches!(flight, Flight::Torpedo | Flight::DepthCharge) {
            if at.y > 1.0 {
                return 0.0;
            }
            // Bubbles where it passes below.
            let (count, place, left) = places(half * 0.35);
            for i in 0..count {
                let turn = self.roll() * TAU;
                self.add(Bit {
                    at: place(i).with_y(at.y.max(0.15)),
                    velocity: Vec3::ZERO,
                    age: 0.0,
                    lasts: 3.0,
                    size: (half * 0.3, half * 0.9),
                    color: SPRAY,
                    cover: 0.35,
                    light: 0.0,
                    turn,
                    ..default()
                });
            }
            return left;
        }
        let icbm = flight == Flight::Ballistic;
        let (lasts, wide) = if icbm {
            (7.0, half * 1.3)
        } else {
            (2.0, half * 0.75)
        };
        let light = if icbm { 30.0 } else { 14.0 };
        let turn = self.roll() * TAU;
        let flame = Puff::new(at - way * half, half * 0.6, FIRE, 1.0, light, turn);
        self.list.push(flame);
        let tail = at - way * half * (3.6 + 0.8 * turn.sin());
        let flame = Puff::streak(tail, at - way * half * 0.8, half * 0.38, FIRE, 0.9, light);
        self.list.push(flame);
        // One cloud for so many metres, whatever the frame rate is.
        let gap = wide * 0.5;
        let (count, place, left) = places(gap);
        for i in 0..count {
            let place = place(i) - way * gap * self.roll() * 0.8;
            // No two are the same, and the wind pulls them apart.
            let (drift, wide) = (self.any_way() * wide, wide * (0.75 + self.roll() * 0.5));
            let (turn, lasts) = (self.roll() * TAU, lasts * (0.7 + self.roll() * 0.5));
            self.add(Bit {
                at: place,
                velocity: drift * if icbm { 0.3 } else { 0.9 },
                age: 0.0,
                lasts,
                size: (wide * 0.4, wide * 1.9),
                color: VAPOUR,
                cover: 0.42,
                light: 0.0,
                turn,
                ..default()
            });
        }
        left
    }

    /// Lists everything that is to be seen now.
    pub fn show(&mut self, dt: f32, now: f32, state: &Snapshot, terrain: &Terrain, eye: &Eye) {
        let list = &mut self.list;
        self.bits.retain_mut(|b| {
            b.age += dt;
            let part = b.age / b.lasts;
            if part >= 1.0 {
                return false;
            }
            b.at += (b.velocity + b.drift) * dt;
            // The air stops everything soon, except what falls.
            if b.weight > 0.0 {
                b.velocity *= 1.0 - (0.7 * dt).min(0.5);
                b.velocity.y -= b.weight * dt;
                b.at.y = b.floor.map_or(b.at.y, |floor| b.at.y.max(floor));
            } else if b.velocity.y >= 0.0 {
                b.velocity *= 1.0 - (2.2 * dt).min(0.5);
            }
            let size = b.size.0 + (b.size.1 - b.size.0) * part.sqrt();
            if b.streak > 0.0 {
                let way = b.velocity * b.streak;
                if let Some(long) = eye.pixels(b.at, way.length()).filter(|p| *p > 3.0) {
                    // Never thinner than a pixel.
                    let half = size.max(way.length() / long);
                    let (left, tail) = (1.0 - part, b.at - way);
                    let (cover, light) = (b.cover * left.sqrt(), b.light * left);
                    list.push(Puff::streak(tail, b.at, half, b.color, cover, light));
                }
                return true;
            }
            if eye.pixels(b.at, size).is_some_and(|p| p > 0.7) {
                let left = 1.0 - part;
                let light = b.light * left * left;
                let cover = b.cover * left.powf(0.8) * (part * 12.0 + 0.3).min(1.0);
                let turn = b.turn + part * 0.5;
                let shine = (1.0 - b.age / b.warm.max(1e-3)).max(0.0).powi(2);
                let color = b.color.lerp(GLOWING, shine);
                let light = light + 5.0 * shine;
                let puff = Puff::new(b.at, size, color, cover, light, turn).worn(part * part);
                list.push(if b.color == FIRE {
                    puff.burning()
                } else {
                    puff
                });
            }
            true
        });
        self.marks.retain_mut(|m| {
            m.age += dt;
            if m.foam {
                let part = m.age / FOAM_STAYS;
                let size = m.size * (0.5 + 0.9 * part.min(1.0).sqrt());
                if part < 1.0 && eye.pixels(m.at, size).is_some_and(|p| p > 1.5) {
                    let cover = (1.0 - part) * (m.age * 3.0).min(1.0);
                    list.push(Puff::foam(m.at, size, cover, m.turn));
                }
                return part < 1.0;
            }
            let left = ((MARK_STAYS - m.age) / 20.0).min(1.0);
            if left > 0.0 && eye.pixels(m.at, m.size).is_some_and(|p| p > 1.5) {
                list.push(Puff::mark(
                    m.at,
                    m.normal,
                    m.size,
                    SOOT * 0.5,
                    0.75 * left,
                    m.turn,
                ));
            }
            left > 0.0
        });
        for cloud in &state.arms.clouds {
            let tick = state.tick as f32;
            let since = (tick - cloud.since as f32) / TICKS;
            let left = (cloud.until as f32 - tick) / TICKS;
            let thick = (since / 1.2).clamp(0.15, 1.0) * (left / 3.0).clamp(0.0, 1.0);
            let wide = cloud.radius * (since / 1.5).clamp(0.25, 1.0).sqrt();
            let y = terrain.top(cloud.at);
            if eye
                .pixels(vec3(cloud.at.x, y, cloud.at.y), cloud.radius)
                .is_none()
            {
                continue;
            }
            const COUNT: usize = 46;
            for i in 0..COUNT {
                // They cover the circle evenly and drift slowly around in it.
                let k = i as f32;
                let far = ((k + 0.5) / COUNT as f32).sqrt() * wide * 0.86;
                let angle = k * 2.399_963 + now * 0.05 + (now * 0.3 + k).sin() * 0.05;
                let p = cloud.at + Vec2::from_angle(angle) * far;
                let size = wide * (0.26 + 0.07 * (k * 1.7).sin());
                let lift = size * (0.35 + 0.35 * (k * 2.3 + now * 0.2).sin().abs());
                let at = vec3(p.x, terrain.top(p) + lift, p.y);
                list.push(Puff::new(
                    at,
                    size,
                    SCREEN,
                    0.72 * thick,
                    0.0,
                    k + now * 0.06,
                ));
            }
        }
        self.mushrooms.retain_mut(|m| {
            m.age += dt;
            if eye.pixels(m.at, 500.0).is_some() {
                m.show(list);
            }
            m.age < MUSHROOM
        });
        for (n, at) in state.arms.stunned.iter().enumerate() {
            // Sparks jump over whatever an EMP has switched off.
            let beat = (now * 9.0 + n as f32 * 1.7).sin();
            if beat > 0.3 && eye.pixels(*at, 1.0).is_some_and(|p| p > 0.8) {
                let place = *at + vec3((now * 31.0).sin(), 0.8, (now * 23.0).cos()) * 1.4;
                list.push(Puff::new(place, 0.7 * beat, SPARK, 0.8, 30.0, now * 5.0));
            }
        }
    }
}

impl Mushroom {
    fn show(&self, list: &mut Vec<Puff>) {
        let t = self.age;
        let left = ((MUSHROOM - t) / 9.0).clamp(0.0, 1.0);
        if t < 0.5 {
            let part = t / 0.5;
            let size = 180.0 + 260.0 * part.sqrt();
            list.push(Puff::new(
                self.at,
                size,
                vec3(1.0, 0.85, 0.6),
                1.0 - part,
                60.0 * (1.0 - part),
                0.0,
            ));
        }
        // The ball of fire rises and turns into smoke from outside.
        let heat = 1.35 * (-t * 0.16).exp() * (1.0 - t / 15.0).max(0.0);
        let rise = 330.0 * (1.0 - (-t * 0.22).exp());
        let wide = 60.0 + 130.0 * (1.0 - (-t * 0.35).exp());
        let top = self.at + Vec3::Y * if self.high { rise * 0.2 } else { rise + 40.0 };
        let smoke = Vec3::new(0.19, 0.16, 0.14);
        let color = SOOT.lerp(smoke, ((t - 4.0) / 11.0).clamp(0.0, 1.0));
        let mut pattern = 0;
        let mut boil = |at: Vec3, size: f32, heat: f32, turn: f32| {
            pattern += 1;
            list.push(Puff::new(at, size, color, 0.9 * left, heat, turn).boiling(pattern));
        };
        // It is a ring that rolls: hot gas comes up in the middle, cools on its way outwards and sinks there.
        let roll = 3.2 * (1.0 - (-t * 0.16).exp());
        const RING: usize = 17;
        for i in 0..RING * 3 {
            let k = i as f32;
            let angle = k * TAU / (RING * 3) as f32;
            let round = (i % 3) as f32 * TAU / 3.0 + (k * 1.7).sin() * 0.4 - roll;
            let far = wide * (0.62 + 0.30 * round.cos());
            let lift = wide * 0.30 * round.sin();
            let at = top + vec3(angle.cos() * far, lift, angle.sin() * far);
            // Hottest inside and below.
            let hot = 0.80 - 0.28 * round.cos() - 0.10 * round.sin();
            let hot = hot + 0.16 * (k * 2.9 + t * 0.4).sin();
            let size = wide * (0.42 + 0.07 * (k * 1.3).sin());
            boil(at, size, heat * hot, k + t * 0.12);
        }
        for i in 0..7 {
            let k = i as f32;
            let far = if i == 0 { 0.0 } else { wide * 0.36 };
            let at = top + vec3((k * 1.05).cos() * far, wide * 0.36, (k * 1.05).sin() * far);
            boil(at, wide * 0.44, heat * 0.95, k * 2.3 + t * 0.12);
        }
        if self.high {
            return;
        }
        const STEM: usize = 16;
        for i in 0..STEM {
            let k = i as f32;
            let share = k / STEM as f32;
            let sway = vec3((k * 1.9).sin(), 0.0, (k * 2.7).cos()) * wide * 0.07;
            let at = self.at.lerp(top, share) + sway;
            let size = wide * (0.34 - 0.10 * (share * 3.1).sin());
            boil(at, size, heat * (0.62 + 0.38 * share), k + t * 0.2);
        }
        // Fire at its foot, which goes out sooner.
        const FOOT: usize = 12;
        let burns = (1.0 - t / 7.0).max(0.0);
        for i in 0..FOOT {
            let k = i as f32;
            let away =
                Vec2::from_angle(k * TAU / FOOT as f32) * wide * (0.45 + 0.12 * (k * 2.1).sin());
            let size = wide * 0.24 * (0.4 + 0.6 * burns);
            let at = self.at + vec3(away.x, size * 0.4, away.y);
            boil(at, size, heat * burns.sqrt(), k * 1.7 + t * 0.3);
        }
        // Dust runs out over the ground.
        let out = 60.0 + 230.0 * (1.0 - (-t * 0.9).exp());
        const DUST: usize = 34;
        for i in 0..DUST {
            let angle = i as f32 * TAU / DUST as f32;
            let away = vec3(angle.cos(), 0.0, angle.sin()) * out;
            let size = 26.0 + out * 0.13;
            let cover = 0.6 * left * (1.0 - t / 16.0).max(0.0);
            let at = self.at + away + Vec3::Y * size * 0.4;
            list.push(Puff::new(
                at,
                size,
                EARTH * 1.7,
                cover,
                0.0,
                i as f32 + t * 0.1,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A trail has as many clouds, equally close to each other, whether pictures come fast or slowly.
    #[test]
    fn trails_are_the_same_at_any_frame_rate() {
        for (weapon, half) in [(Weapon::Torpedo, 3.4), (Weapon::AntiShip, 3.6)] {
            let counts = [0.4, 7.0, 45.0].map(|step| {
                let mut effects = Effects::default();
                let mut last = (Vec3::ZERO, 0.0);
                while last.0.x < 900.0 {
                    let at = last.0 + Vec3::X * step;
                    last = (at, effects.trail(at, last, Vec3::X, weapon, half));
                }
                let mut all: Vec<f32> = effects.bits.iter().map(|b| b.at.x).collect();
                all.sort_by(f32::total_cmp);
                let gap = all.windows(2).map(|w| w[1] - w[0]).fold(0.0, f32::max);
                assert!(gap < half, "{gap} m without a cloud");
                all.iter().filter(|x| **x < 850.0).count() as i32
            });
            assert!(counts[0] > 300);
            assert!(
                counts.iter().all(|c| (c - counts[0]).abs() < 4),
                "{counts:?}"
            );
        }
    }
}
