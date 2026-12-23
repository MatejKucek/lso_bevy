//! Explosions, clouds of smoke, trails, flares and burnt ground. They only follow from what has happened; the
//! simulation knows nothing of them.

use super::puffs::Puff;
use super::units::Eye;
use crate::game::PLAYER;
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
const SPARK: Vec3 = Vec3::new(0.25, 0.55, 1.0);

/// Something that moves, grows and fades.
struct Bit {
    at: Vec3,
    velocity: Vec3,
    age: f32,
    lasts: f32,
    /// Radius at the beginning and at the end.
    size: (f32, f32),
    color: Vec3,
    cover: f32,
    light: f32,
    turn: f32,
}

struct Mark {
    at: Vec3,
    normal: Vec3,
    size: f32,
    age: f32,
    turn: f32,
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
const MUSHROOM: f32 = 24.0;

impl Effects {
    fn roll(&mut self) -> f32 {
        self.dice = self.dice.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.dice >> 8) as f32 / (1 << 24) as f32
    }

    /// From -1 to 1 in each direction.
    fn any_way(&mut self) -> Vec3 {
        vec3(self.roll(), self.roll(), self.roll()) * 2.0 - 1.0
    }

    fn add(&mut self, bit: Bit) {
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
        });
    }

    /// An explosion of this radius. Small ones and those far away are simple.
    pub fn explode(&mut self, at: Vec3, size: f32, near: bool, ground: bool) {
        self.fire(at, 0.12, size * 1.1, 26.0);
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
            self.smoke(at + way, lasts, size * 1.15, SOOT * 1.6, 0.7);
        }
        if ground && near {
            // Earth is thrown up and out.
            for i in 0..6 {
                let away = Vec2::from_angle(i as f32 * TAU / 6.0 + self.roll());
                let turn = self.roll() * TAU;
                let lasts = 0.9 + self.roll() * 0.5;
                self.add(Bit {
                    at,
                    velocity: vec3(away.x, 0.35, away.y) * size * 1.6,
                    age: 0.0,
                    lasts,
                    size: (size * 0.3, size * 0.9),
                    color: EARTH,
                    cover: 0.55,
                    light: 0.0,
                    turn,
                });
            }
        }
    }

    /// What an explosion in the water throws up.
    fn splash(&mut self, at: Vec3, size: f32) {
        for i in 0..10 {
            let (turn, up) = (self.roll() * TAU, 1.0 + self.roll() * 2.2);
            let away = Vec2::from_angle(i as f32 * TAU / 10.0) * (0.15 + self.roll() * 0.4);
            self.add(Bit {
                at,
                velocity: vec3(away.x, up, away.y) * size * 1.7,
                age: 0.0,
                lasts: 1.1 + up * 0.35,
                size: (size * 0.3, size * 0.8),
                color: SPRAY,
                cover: 0.7,
                light: 0.0,
                turn,
            });
        }
    }

    /// Clouds that the exhaust of a rocket drives over the ground.
    pub fn blow_off(&mut self, at: Vec3, step: f32) {
        let count = (step * 0.8).ceil().min(6.0) as usize;
        for _ in 0..count {
            let away = Vec2::from_angle(self.roll() * TAU);
            let (turn, lasts) = (self.roll() * TAU, 3.5 + self.roll() * 3.0);
            let speed = 25.0 + self.roll() * 45.0;
            self.add(Bit {
                at,
                velocity: vec3(away.x, 0.12, away.y) * speed,
                age: 0.0,
                lasts,
                size: (6.0, 24.0),
                color: VAPOUR,
                cover: 0.6,
                light: 0.0,
                turn,
            });
        }
    }

    fn mark(&mut self, terrain: &Terrain, at: Vec2, size: f32) {
        if self.marks.len() >= MOST_MARKS {
            self.marks.swap_remove(0);
        }
        let turn = self.roll() * TAU;
        self.marks.push(Mark {
            at: vec3(at.x, terrain.height(at), at.y),
            normal: terrain.normal(at),
            size,
            age: 0.0,
            turn,
        });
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
        let friends = state.relations.friends[PLAYER as usize];
        for burst in happened.bursts.drain(..) {
            let high = matches!(burst.weapon, Weapon::Icbm) || burst.at.y > 5000.0;
            if high || state.visible_to(friends, burst.at.xz()) {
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
                });
            }
        }
        for b in happened.collapses.drain(..) {
            if !state.visible_to(friends, b.at) {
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

    /// The trail behind a rocket or missile. `step` is how far it has come since the last frame.
    pub fn trail(&mut self, at: Vec3, way: Vec3, weapon: Weapon, half: f32, step: f32) {
        let flight = weapon.def().flight;
        if matches!(flight, Flight::Torpedo | Flight::DepthCharge) {
            if at.y > 1.0 {
                return;
            }
            // Bubbles where it passes below.
            let count = (step / (half * 1.5)).ceil().min(8.0) as usize;
            for i in 0..count {
                let back = half + step * i as f32 / count as f32;
                let turn = self.roll() * TAU;
                self.add(Bit {
                    at: (at - way * back).with_y(at.y.max(0.15)),
                    velocity: Vec3::ZERO,
                    age: 0.0,
                    lasts: 3.0,
                    size: (half * 0.3, half * 0.9),
                    color: SPRAY,
                    cover: 0.35,
                    light: 0.0,
                    turn,
                });
            }
            return;
        }
        let icbm = flight == Flight::Ballistic;
        let (lasts, wide) = if icbm {
            (7.0, half * 1.3)
        } else {
            (1.3, half * 0.75)
        };
        let light = if icbm { 30.0 } else { 14.0 };
        let turn = self.roll() * TAU;
        let flame = Puff::new(at - way * half, half * 0.6, FIRE, 1.0, light, turn);
        self.list.push(flame);
        // One cloud for so many metres, whatever the frame rate is.
        let count = (step / (wide * 1.2)).ceil().min(16.0) as usize;
        for i in 0..count {
            let back = half + step * i as f32 / count as f32;
            self.add(Bit {
                at: at - way * back,
                velocity: Vec3::ZERO,
                age: 0.0,
                lasts,
                size: (wide * 0.45, wide * 1.5),
                color: VAPOUR,
                cover: 0.5,
                light: 0.0,
                turn: turn + i as f32,
            });
        }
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
            b.at += b.velocity * dt;
            // The air stops everything soon, except what falls.
            if b.velocity.y >= 0.0 {
                b.velocity *= 1.0 - (2.2 * dt).min(0.5);
            }
            let size = b.size.0 + (b.size.1 - b.size.0) * part.sqrt();
            if eye.pixels(b.at, size).is_some_and(|p| p > 0.7) {
                let left = 1.0 - part;
                let light = b.light * left * left;
                let cover = b.cover * left.powf(0.8) * (part * 12.0 + 0.3).min(1.0);
                let turn = b.turn + part * 0.5;
                list.push(Puff::new(b.at, size, b.color, cover, light, turn));
            }
            true
        });
        self.marks.retain_mut(|m| {
            m.age += dt;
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
        let heat = (1.0 - t / 7.0).max(0.0);
        let rise = 330.0 * (1.0 - (-t * 0.22).exp());
        let wide = 60.0 + 130.0 * (1.0 - (-t * 0.35).exp());
        let top = self.at + Vec3::Y * if self.high { rise * 0.2 } else { rise + 40.0 };
        let smoke = Vec3::new(0.19, 0.16, 0.14);
        let color = smoke.lerp(FIRE, heat * 0.8);
        const RING: usize = 22;
        for i in 0..RING * 2 {
            let k = i as f32;
            let inner = i >= RING;
            let angle = k * TAU / RING as f32 + if inner { 0.14 } else { 0.0 };
            let far = wide * if inner { 0.42 } else { 0.86 };
            let lift = wide * if inner { 0.34 } else { 0.05 } * (1.0 + 0.3 * (k * 2.1).sin());
            let at = top + vec3(angle.cos() * far, lift, angle.sin() * far);
            let light = heat * heat * if inner { 7.0 } else { 4.0 };
            let size = wide * (0.46 + 0.07 * (k * 1.3).sin());
            list.push(Puff::new(at, size, color, 0.8 * left, light, k + t * 0.12));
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
            let light = heat * heat * 5.0 * share;
            list.push(Puff::new(at, size, color, 0.8 * left, light, k + t * 0.2));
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
