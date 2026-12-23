//! Runways and taxiways, laid over the land.

use crate::game::{Battle, PLAYER};
use crate::sim::buildings::BuildingKind;
use crate::sim::frame::Frame;
use crate::sim::terrain::Terrain;
use crate::sim::vision;
use bevy::asset::RenderAssetUsages;
use bevy::math::{IVec2, vec2};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

const PAVING: Vec3 = Vec3::new(0.075, 0.078, 0.082);
const LINE: Vec3 = Vec3::new(0.62, 0.42, 0.04);
const RUNWAY: Vec3 = Vec3::new(0.055, 0.057, 0.06);
const WHITE: Vec3 = Vec3::new(0.62, 0.62, 0.60);
/// Metres above the land, so that nothing of it shows through.
const LIFT: f32 = 0.14;
/// Length of the pieces that follow the land.
const PIECE: f32 = 2.0;

/// The middles of what is shown now, and the entity that shows it.
#[derive(Resource, Default)]
pub struct Paved {
    ways: Vec<Vec2>,
    entity: Option<Entity>,
}

impl Paved {
    pub fn clear(&mut self, commands: &mut Commands) {
        if let Some(old) = self.entity.take() {
            commands.entity(old).despawn();
        }
        self.ways.clear();
    }
}

pub fn pave(
    mut commands: Commands,
    battle: Res<Battle>,
    mut paved: ResMut<Paved>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let state = &battle.snapshot;
    if !battle.is_changed() {
        return;
    }
    let friends = state.relations.friends[PLAYER as usize];
    let known = |f: &&Frame| {
        let c = (f.at / vision::CELL).floor().as_ivec2();
        let c = c.clamp(IVec2::ZERO, state.cells - 1);
        let bits = state.known.get((c.y * state.cells.x + c.x) as usize);
        bits.is_none_or(|b| b & friends != 0)
    };
    let runways = state
        .buildings
        .iter()
        .filter(|(_, b, _)| b.kind == BuildingKind::Runway && b.done && b.noticed & friends != 0);
    let runways = || runways.clone().map(|b| b.1.frame());
    let ways = || state.ways.iter().filter(known);
    let middles = || runways().map(|f| f.at).chain(ways().map(|f| f.at));
    if middles().eq(paved.ways.iter().copied()) {
        return;
    }
    paved.ways = middles().collect();
    if let Some(old) = paved.entity.take() {
        commands.entity(old).despawn();
    }
    if paved.ways.is_empty() {
        return;
    }
    let mut parts = Parts::default();
    let land = &*battle.terrain;
    for (i, way) in ways().enumerate() {
        // Where two of them cross, they must not lie at the same height.
        let lift = LIFT + (i % 8) as f32 * 0.006;
        parts.lay(land, way, lift, PAVING);
        parts.paint(land, way, Vec2::ZERO, vec2(way.half.x, 0.22), LINE);
    }
    for runway in runways() {
        parts.lay(land, &runway, LIFT + 0.05, RUNWAY);
        let half = runway.half;
        for side in [-1.0, 1.0] {
            let edge = vec2(0.0, side * (half.y - 1.5));
            parts.paint(land, &runway, edge, vec2(half.x - 2.0, 0.3), WHITE);
            for i in 0..6 {
                let bar = vec2(side * (half.x - 10.0), (i as f32 - 2.5) * 4.0);
                parts.paint(land, &runway, bar, vec2(6.0, 0.9), WHITE);
            }
        }
        let dashes = ((half.x - 26.0) / 12.0) as i32;
        for i in -dashes..=dashes {
            let dash = vec2(i as f32 * 24.0 * 0.5, 0.0);
            if i % 2 == 0 {
                parts.paint(land, &runway, dash, vec2(7.0, 0.5), WHITE);
            }
        }
    }
    let material = StandardMaterial {
        perceptual_roughness: 0.95,
        reflectance: 0.2,
        ..default()
    };
    let shows = (
        Mesh3d(meshes.add(parts.mesh())),
        MeshMaterial3d(materials.add(material)),
        bevy::light::NotShadowCaster,
    );
    paved.entity = Some(commands.spawn(shows).id());
}

#[derive(Default)]
struct Parts {
    places: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Parts {
    /// A line on something that is already there, seen from its middle.
    fn paint(&mut self, land: &Terrain, on: &Frame, at: Vec2, half: Vec2, color: Vec3) {
        let line = Frame {
            at: on.outer(at),
            half,
            ..*on
        };
        self.lay(land, &line, LIFT + 0.12, color);
    }

    fn lay(&mut self, land: &Terrain, way: &Frame, lift: f32, color: Vec3) {
        let pieces = (way.half * 2.0 / PIECE).ceil().max(Vec2::ONE).as_uvec2();
        let (along, across) = (pieces.x, pieces.y);
        let first = self.places.len() as u32;
        for i in 0..=along {
            for j in 0..=across {
                let share = vec2(i as f32 / along as f32, j as f32 / across as f32) * 2.0 - 1.0;
                let p = way.outer(share * way.half);
                // The highest place around, or an edge of the land shows between two corners.
                let around = [Vec2::X, Vec2::NEG_X, Vec2::Y, Vec2::NEG_Y];
                let top = around.map(|d| land.top(p + d * PIECE * 0.5));
                let top = top.into_iter().fold(land.top(p), f32::max);
                self.places.push([p.x, top + lift, p.y]);
                self.normals.push(land.normal(p).to_array());
                self.colors.push(color.extend(1.0).to_array());
            }
        }
        let row = across + 1;
        for i in 0..along {
            for j in 0..across {
                let a = first + i * row + j;
                self.indices
                    .extend([a, a + 1, a + row, a + 1, a + row + 1, a + row]);
            }
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.places)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}
