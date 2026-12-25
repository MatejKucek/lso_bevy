//! Buildings that collapse and the heaps of rubble they leave for a while (`Destruction.cs`).

use super::things::{Catalog, Thing};
use super::units::Traces;
use crate::game::{Battle, Stage};
use bevy::math::{Vec3Swizzles, vec3};
use bevy::prelude::*;

/// How large the building is that an entity shows: half its sides, and its height.
#[derive(Component, Clone, Copy)]
pub struct Stands {
    pub half: Vec2,
    pub high: f32,
}

#[derive(Component)]
pub struct Falls {
    age: f32,
    from: Transform,
}

#[derive(Component)]
pub struct Rubble {
    age: f32,
    half: Vec2,
    /// Height of the ground, and of the heap.
    low: f32,
    high: f32,
    smoked: f32,
}

/// Seconds a heap stays, for which it smokes, and which it needs to sink.
const STAYS: f32 = 100.0;
const SMOKES: f32 = 35.0;
const SINKS: f32 = 8.0;
/// Smaller things only sink.
const LEAVES_RUBBLE: Vec2 = Vec2::new(3.0, 3.5);

/// A building is gone from the battle, and what shows it goes down.
pub fn collapse(commands: &mut Commands, entity: Entity) {
    commands.entity(entity).insert((
        Falls {
            age: 0.0,
            from: Transform::IDENTITY,
        },
        DespawnOnExit(Stage::Match),
    ));
}

pub fn fall(
    time: Res<Time>,
    battle: Res<Battle>,
    catalog: Res<Catalog>,
    mut commands: Commands,
    mut tick: Local<u32>,
    mut traces: ResMut<Traces>,
    mut falling: Query<(Entity, &Stands, &mut Falls, &mut Transform), Without<Rubble>>,
    mut heaps: Query<(Entity, &mut Rubble, &mut Transform), Without<Falls>>,
) {
    let dt = time.delta_secs().min(0.1);
    let newer = *tick != battle.snapshot.tick;
    *tick = battle.snapshot.tick;
    for (entity, stands, mut falls, mut place) in &mut falling {
        if falls.age == 0.0 {
            falls.from = *place;
            if stands.half.min_element() > LEAVES_RUBBLE.x && stands.high > LEAVES_RUBBLE.y {
                let low = place.translation.y;
                commands.spawn((
                    Rubble {
                        age: 0.0,
                        half: stands.half,
                        low,
                        high: (stands.high * 0.22).clamp(1.5, 7.0),
                        smoked: 0.0,
                    },
                    Thing {
                        model: catalog.number("Rubble"),
                        owner: 0,
                    },
                    Transform {
                        scale: vec3(stands.half.x * 2.0, 0.01, stands.half.y * 2.0),
                        ..*place
                    },
                    DespawnOnExit(Stage::Match),
                ));
            }
        }
        falls.age += dt;
        let lasts = (1.0 + stands.high * 0.07).min(4.0);
        let part = falls.age / lasts;
        if part >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        let from = falls.from.translation;
        // To which side it leans is written in the place where it stands.
        let side = Vec2::from_angle(from.x * 0.7 + from.z);
        let shake = vec3((falls.age * 57.0).sin(), 0.0, (falls.age * 43.0).cos()) * 0.22;
        place.translation = from + shake - Vec3::Y * stands.high * 1.03 * part * part;
        let axis = vec3(side.x, 0.0, side.y);
        place.rotation = Quat::from_axis_angle(axis, part * 0.13) * falls.from.rotation;
    }
    for (entity, mut rubble, mut place) in &mut heaps {
        rubble.age += dt;
        let at = place.translation.xz();
        // New buildings push old rubble away.
        if newer && rubble.age < STAYS {
            let mut others = battle.snapshot.buildings.iter();
            let close = rubble.half.min_element() * 0.8;
            if others.any(|(_, b, _)| b.nearest(at).distance(at) < close) {
                rubble.age = STAYS;
            }
        }
        let grown = (rubble.age / 3.0).min(1.0);
        let sunk = ((rubble.age - STAYS) / SINKS).max(0.0);
        if sunk >= 1.0 {
            commands.entity(entity).despawn();
            continue;
        }
        place.scale.y = rubble.high * (grown * (2.0 - grown)).max(0.01);
        place.translation.y = rubble.low - 0.1 - sunk * rubble.high;
        if rubble.age < SMOKES && rubble.age - rubble.smoked > 0.35 {
            rubble.smoked = rubble.age;
            let spin = rubble.age * 7.1 + at.x;
            let p = vec3(spin.sin() * 0.3, 0.6, (spin * 1.7).cos() * 0.3);
            let left = 1.0 - rubble.age / SMOKES;
            let size = rubble.half.min_element().min(9.0);
            traces.smoke(place.transform_point(p), 4.5, size, 0.5 * left);
        }
    }
}
