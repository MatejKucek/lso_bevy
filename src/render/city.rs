//! The houses of the towns, and the rubble of those that have fallen. All houses of one piece of land are one shape.

use super::forest::Shape;
use super::veil::{Veil, VeilExtension, VeiledMaterial};
use crate::game::Battle;
use crate::sim::city::House;
use crate::sim::frame::Frame;
use crate::sim::scenario::Dice;
use crate::sim::terrain::Terrain;
use bevy::math::{Vec3Swizzles, vec2, vec3};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// Side of a piece in metres.
const SIDE: f32 = 256.0;
const FLOOR: f32 = 3.2;

#[derive(Resource, Default)]
pub struct Town {
    /// What shows the houses of each piece, and how many of them have fallen.
    pieces: HashMap<IVec2, (Entity, u32)>,
    fallen: Option<u32>,
}

impl Town {
    pub fn clear(&mut self, commands: &mut Commands) {
        for (_, (entity, _)) in self.pieces.drain() {
            commands.entity(entity).despawn();
        }
        self.fallen = None;
    }
}

/// Puts up the houses, and again those of a piece in which one has fallen.
pub fn build(
    mut commands: Commands,
    battle: Res<Battle>,
    mut town: ResMut<Town>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<VeiledMaterial>>,
    mut material: Local<Handle<VeiledMaterial>>,
    veil: Res<Veil>,
) {
    let state = &battle.snapshot;
    if state.houses.is_empty() || town.fallen == Some(state.fallen) {
        return;
    }
    town.fallen = Some(state.fallen);
    if *material == Handle::default() {
        *material = materials.add(VeiledMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.8,
                ..default()
            },
            extension: VeilExtension {
                veil: veil.buffer.clone(),
            },
        });
    }
    let mut pieces: HashMap<IVec2, Vec<usize>> = HashMap::default();
    for (i, house) in state.houses.iter().enumerate() {
        let at = (house.frame.at / SIDE).floor().as_ivec2();
        pieces.entry(at).or_default().push(i);
    }
    for (at, houses) in pieces {
        let ruins = houses
            .iter()
            .filter(|i| state.houses[**i].health <= 0.0)
            .count() as u32;
        if town.pieces.get(&at).is_some_and(|p| p.1 == ruins) {
            continue;
        }
        let corner = at.as_vec2() * SIDE;
        let mut shape = Shape::default();
        for i in houses {
            add(&mut shape, &battle.terrain, &state.houses[i], i, corner);
        }
        let entity = commands
            .spawn((
                Mesh3d(meshes.add(shape.mesh())),
                MeshMaterial3d(material.clone()),
                Transform::from_translation(corner.extend(0.0).xzy()),
            ))
            .id();
        if let Some((old, _)) = town.pieces.insert(at, (entity, ruins)) {
            commands.entity(old).despawn();
        }
    }
}

fn add(shape: &mut Shape, terrain: &Terrain, house: &House, number: usize, corner: Vec2) {
    let mut dice = Dice(number as u64 * 7919 + 3);
    dice.roll();
    let frame = Frame {
        at: house.frame.at - corner,
        ..house.frame
    };
    let corners = house.frame.corners().map(|c| terrain.height(c));
    let low = corners.into_iter().fold(f32::MAX, f32::min) - 0.3;
    if house.health <= 0.0 {
        for _ in 0..14 {
            let half = vec2(1.5 + 4.0 * dice.roll(), 1.0 + 3.0 * dice.roll());
            let inner =
                (vec2(dice.roll(), dice.roll()) * 2.0 - 1.0) * (frame.half - half).max(Vec2::ZERO);
            let part = Frame {
                at: frame.outer(inner),
                half,
                angle: dice.roll() * 3.0,
            };
            let gray = 0.05 + 0.10 * dice.roll();
            slab(
                shape,
                &part,
                low,
                low + 0.8 + 2.4 * dice.roll(),
                vec3(gray, gray * 0.93, gray * 0.85),
                true,
            );
        }
        return;
    }
    // Plaster, concrete, brick and stone.
    let walls = [
        vec3(0.42, 0.37, 0.29),
        vec3(0.30, 0.30, 0.29),
        vec3(0.26, 0.13, 0.09),
        vec3(0.48, 0.45, 0.40),
        vec3(0.24, 0.27, 0.30),
    ];
    let wall = walls[(dice.roll() * 4.99) as usize] * (0.75 + 0.4 * dice.roll());
    let glass = vec3(0.030, 0.040, 0.055);
    let top = low + house.height;
    let floors = ((house.height - 1.0) / FLOOR) as i32;
    let mut up = low;
    for _ in 0..floors {
        slab(shape, &frame, up, up + 1.3, wall, false);
        slab(shape, &frame.grown(-0.25), up + 1.3, up + 2.7, glass, false);
        slab(shape, &frame, up + 2.7, up + FLOOR, wall, false);
        up += FLOOR;
    }
    slab(shape, &frame, up, top, wall * 0.9, false);
    slab(
        shape,
        &frame.grown(-0.6),
        top - 0.5,
        top - 0.45,
        vec3(0.10, 0.10, 0.10),
        true,
    );
    // Something always stands on a roof.
    let lift = Frame {
        at: frame.outer(frame.half * (vec2(dice.roll(), dice.roll()) - 0.5)),
        half: vec2(2.4, 1.8),
        angle: frame.angle,
    };
    slab(shape, &lift, top - 0.5, top + 2.2, wall * 0.7, true);
}

/// Four walls between two heights, with a lid if wanted.
fn slab(shape: &mut Shape, frame: &Frame, low: f32, high: f32, color: Vec3, lid: bool) {
    let corners = frame.corners();
    let color = color.extend(1.0).to_array();
    let mut face = |points: [Vec3; 4], normal: Vec3| {
        let first = shape.positions.len() as u32;
        shape.positions.extend(points);
        shape.normals.extend([normal; 4]);
        shape.colors.extend([color; 4]);
        shape.indices.extend([0, 1, 2, 2, 1, 3].map(|i| first + i));
    };
    for i in 0..4 {
        let (a, b) = (corners[i], corners[(i + 1) % 4]);
        let at = |p: Vec2, y: f32| vec3(p.x, y, p.y);
        let out = (b - a).normalize_or_zero();
        // Seen from outside the corners go round to the left.
        face(
            [at(a, high), at(b, high), at(a, low), at(b, low)],
            vec3(out.y, 0.0, -out.x),
        );
    }
    if lid {
        let [a, b, c, d] = corners.map(|p| vec3(p.x, high, p.y));
        face([a, d, b, c], Vec3::Y);
    }
}
