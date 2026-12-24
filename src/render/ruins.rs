//! Buildings that collapse and the heaps of rubble they leave for a while (`Destruction.cs`).

use super::ground::Shown;
use super::units::Traces;
use crate::game::{Battle, Stage};
use bevy::asset::RenderAssetUsages;
use bevy::math::{Vec3Swizzles, vec3};
use bevy::mesh::PrimitiveTopology;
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
    shown: Res<Shown>,
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut heap: Local<Option<Handle<Mesh>>>,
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
                let mesh = heap.get_or_insert_with(|| meshes.add(rubble()));
                let low = place.translation.y;
                commands.spawn((
                    Rubble {
                        age: 0.0,
                        half: stands.half,
                        low,
                        high: (stands.high * 0.22).clamp(1.5, 7.0),
                        smoked: 0.0,
                    },
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(shown.material.clone()),
                    Transform {
                        scale: vec3(stands.half.x, 0.01, stands.half.y),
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
            let p = vec3(spin.sin() * 0.6, 0.6, (spin * 1.7).cos() * 0.6);
            let left = 1.0 - rubble.age / SMOKES;
            let size = rubble.half.min_element().min(9.0);
            traces.smoke(place.transform_point(p), 4.5, size, 0.5 * left);
        }
    }
}

/// A heap of broken slabs in a square from -1 to 1, not higher than 1.
fn rubble() -> Mesh {
    let mut dice = 77u32;
    let mut roll = || {
        dice = dice.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (dice >> 8) as f32 / (1 << 24) as f32
    };
    // Steep at the edge, flat in the middle.
    let height = |p: Vec2| (1.0 - p.abs().powf(3.0).max_element()).max(0.0);
    let (mut positions, mut normals, mut colors) = (Vec::new(), Vec::new(), Vec::new());
    let mut face = |corners: [Vec3; 4], color: Vec3| {
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        let normal = normal.normalize_or(Vec3::Y);
        for i in [0, 1, 2, 0, 2, 3] {
            positions.push(corners[i]);
            normals.push(normal);
            colors.push(color.extend(1.0).to_array());
        }
    };
    const SIDE: usize = 11;
    let lumps: [f32; SIDE * SIDE] = std::array::from_fn(|_| roll());
    let lump = |i: usize, j: usize| lumps[i * SIDE + j];
    let corner = |i: usize, j: usize| {
        let p = Vec2::new(i as f32, j as f32) / (SIDE - 1) as f32 * 2.0 - 1.0;
        vec3(p.x, height(p) * (0.25 + 0.4 * lump(i, j)), p.y)
    };
    for i in 0..SIDE - 1 {
        for j in 0..SIDE - 1 {
            let color = vec3(0.13, 0.115, 0.10) * (0.7 + 0.6 * lump(i, j));
            let (a, b) = (corner(i, j), corner(i, j + 1));
            let (c, d) = (corner(i + 1, j + 1), corner(i + 1, j));
            face([a, b, c, d], color);
        }
    }
    for i in 0..150 {
        let p = Vec2::new(roll(), roll()) * 1.9 - 0.95;
        let half = vec3(
            0.03 + roll() * 0.11,
            0.02 + roll() * 0.05,
            0.02 + roll() * 0.07,
        );
        let middle = vec3(p.x, height(p) * (0.2 + 0.65 * roll()), p.y);
        let tilt = |v: f32| (v - 0.5) * 1.5;
        let turn = Quat::from_euler(EulerRot::YXZ, roll() * 6.3, tilt(roll()), tilt(roll()));
        let light = 0.12 + roll() * 0.2;
        let color = match i % 6 {
            0 => vec3(0.05, 0.05, 0.055),
            1 => vec3(0.16, 0.075, 0.045),
            _ => vec3(light, light * 0.97, light * 0.92),
        };
        for axis in 0..3 {
            for side in [-1.0, 1.0] {
                let [mut u, mut v, mut w] = [Vec3::ZERO; 3];
                w[axis] = side;
                u[(axis + 1) % 3] = side;
                v[(axis + 2) % 3] = 1.0;
                let corner = |x: f32, y: f32| middle + turn * ((w + u * x + v * y) * half);
                let square = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
                face(square.map(|(x, y)| corner(x, y)), color);
            }
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heap_stays_where_the_building_stood() {
        let heap = rubble();
        let places = heap.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
        let places = places.as_float3().unwrap();
        let high = places.iter().map(|p| p[1]).fold(0.0, f32::max);
        assert!((0.5..1.2).contains(&high), "{high}");
        assert!(places.iter().all(|p| p[0].abs().max(p[2].abs()) < 1.2));
    }
}
