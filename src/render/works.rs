//! Roads over water, moving parts of gates, trenches, and whose land it is.

use super::ground::building_mesh_of;
use super::models::Model;
use super::units::COLORS;
use super::veil::{Veil, VeilExtension, VeiledMaterial};
use crate::game::camera::ON_LAND;
use crate::game::{Battle, PLAYER};
use crate::sim::Building;
use crate::sim::buildings::BuildingKind;
use crate::sim::terrain::{STEP, Terrain};
use crate::sim::vision;
use crate::sim::works::roads::{DECK, HALF, Road};
use crate::sim::works::territory::{CELL, NOBODY};
use crate::sim::works::trench::Trench;
use bevy::asset::RenderAssetUsages;
use bevy::gizmos::GizmoAsset;
use bevy::gizmos::config::GizmoLineConfig;
use bevy::gizmos::retained::Gizmo;
use bevy::math::{IVec2, Vec3Swizzles, ivec2, vec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::sync::Arc;

/// Boxes and strips of one colour each.
#[derive(Default)]
struct Solid {
    positions: Vec<Vec3>,
    normals: Vec<Vec3>,
    colors: Vec<[f32; 4]>,
    indices: Vec<u32>,
}

impl Solid {
    fn face(&mut self, corners: [Vec3; 4], color: Vec3) {
        let first = self.positions.len() as u32;
        let normal = (corners[1] - corners[0]).cross(corners[2] - corners[0]);
        self.positions.extend(corners);
        self.normals.extend([normal.normalize_or(Vec3::Y); 4]);
        self.colors.extend([color.extend(1.0).to_array(); 4]);
        let faces = [0, 1, 2, 0, 2, 3];
        self.indices.extend(faces.map(|i| first + i));
    }

    /// A beam from `a` to `b`, this wide and high; `a` and `b` are in the middle of its upper side.
    fn beam(&mut self, a: Vec3, b: Vec3, half: f32, high: f32, color: Vec3) {
        let way = b - a;
        let side = vec3(-way.z, 0.0, way.x).normalize_or(Vec3::X) * half;
        let down = Vec3::NEG_Y * high;
        let [p, q, r, s] = [a - side, b - side, b + side, a + side];
        self.face([p, s, r, q], color);
        for (u, v) in [(p, q), (q, r), (r, s), (s, p)] {
            self.face([u, v, v + down, u + down], color);
        }
    }

    fn mesh(self) -> Mesh {
        Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::default(),
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.positions)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, self.normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, self.colors)
        .with_inserted_indices(Indices::U32(self.indices))
    }
}

const CONCRETE: Vec3 = Vec3::new(0.30, 0.30, 0.29);
const TAR: Vec3 = Vec3::new(0.055, 0.056, 0.06);
const PAINT: Vec3 = Vec3::new(0.55, 0.54, 0.48);
const EARTH: Vec3 = Vec3::new(0.10, 0.07, 0.045);

/// Decks where a road leads over water or a hollow, and the dashes in the middle of all roads.
fn decks(roads: &[Road], terrain: &Terrain) -> Solid {
    const PIECE: f32 = 4.0;
    let mut solid = Solid::default();
    for road in roads {
        let way = road.b - road.a;
        let along = way.normalize_or(Vec2::X);
        let across = along.perp();
        let count = (way.length() / PIECE).ceil().max(1.0) as i32;
        let place = |i: i32| road.a.lerp(road.b, i as f32 / count as f32);
        let low = |i: i32| {
            let p = place(i);
            [-1.0, 0.0, 1.0]
                .iter()
                .any(|s| terrain.height(p + across * HALF * *s) < DECK)
        };
        for i in 0..count {
            let (a, b) = (place(i), place(i + 1));
            let bridge = low(i) || low(i + 1);
            let height = |p: Vec2| {
                if bridge { DECK } else { terrain.height(p) }
            };
            if bridge {
                let at = |p: Vec2, h: f32| vec3(p.x, h, p.y);
                solid.beam(at(a, DECK - 0.02), at(b, DECK - 0.02), HALF, 0.8, TAR);
                for side in [-1.0, 1.0] {
                    let aside = across * side * (HALF + 0.3);
                    let (a, b) = (a + aside, b + aside);
                    solid.beam(at(a, DECK + 0.7), at(b, DECK + 0.7), 0.3, 1.8, CONCRETE);
                    if i % 5 == 0 {
                        let foot = a - across * side * 1.5;
                        solid.beam(
                            at(foot, DECK),
                            at(foot + along * 1.4, DECK),
                            1.2,
                            8.0,
                            CONCRETE,
                        );
                    }
                }
            }
            if i % 3 == 0 {
                let (a, b) = (a, a.lerp(b, 0.9));
                let up = |p: Vec2| vec3(p.x, height(p) + 0.09, p.y);
                let side = across * 0.16;
                solid.face(
                    [up(a - side), up(a + side), up(b + side), up(b - side)],
                    PAINT,
                );
            }
        }
    }
    solid
}

/// The part of a trench that is dug: the model of the C# version, lifted so far that its parapets stand above the
/// ground, because the land itself is not cut open.
fn ditch(trench: &Trench, model: &Model, terrain: &Terrain) -> Solid {
    const PIECE: f32 = 2.0;
    const LIFT: f32 = 0.55;
    let mut solid = Solid::default();
    let count = (trench.length() / PIECE).round().max(1.0);
    let done = (count * trench.share()).floor() as i32;
    let along = (trench.b - trench.a).normalize_or(Vec2::X);
    let place = |x: f32, z: f32| {
        let p = trench.a + along * x + along.perp() * z;
        vec3(p.x, terrain.height(p), p.y)
    };
    let stretch = trench.length() / (count * PIECE);
    for i in 0..done {
        let middle = (i as f32 + 0.5) * PIECE * stretch;
        let first = solid.positions.len() as u32;
        for (p, n) in &model.frames[0] {
            let at = place(middle + p.x * stretch, p.z);
            solid.positions.push(at + Vec3::Y * (p.y + LIFT));
            let flat = along * n.x + along.perp() * n.z;
            solid.normals.push(vec3(flat.x, n.y, flat.y));
        }
        let colors = model.paint.iter().map(|p| p.color.extend(1.0).to_array());
        solid.colors.extend(colors);
        solid
            .indices
            .extend(model.indices.iter().map(|i| first + i));
        let (a, b) = (
            middle - PIECE * 0.5 * stretch,
            middle + PIECE * 0.5 * stretch,
        );
        let up = Vec3::Y * 0.08;
        let floor = [(a, -1.9), (a, 1.9), (b, 1.9), (b, -1.9)].map(|(x, z)| place(x, z) + up);
        solid.face(floor, EARTH);
    }
    solid
}

#[derive(Resource, Default)]
pub struct Shown {
    material: Handle<VeiledMaterial>,
    roads: Arc<Vec<Road>>,
    decks: Option<Entity>,
    trenches: Vec<(Trench, Entity)>,
    run: Option<Model>,
    /// Arms and leaves of each gate.
    gates: HashMap<Entity, Vec<Entity>>,
    parts: HashMap<(BuildingKind, u8), Handle<Mesh>>,
    borders: Option<(Entity, Handle<GizmoAsset>)>,
    drawn: (u32, usize),
    since: f32,
}

impl Shown {
    /// Nothing of an old match stays; gates go with their buildings.
    pub fn clear(&mut self, commands: &mut Commands) {
        let trenches = self.trenches.drain(..).map(|t| t.1);
        let borders = self.borders.take().map(|b| b.0);
        for entity in trenches.chain(self.decks.take()).chain(borders) {
            commands.entity(entity).despawn();
        }
        self.gates.clear();
        self.roads = Arc::default();
        self.drawn = (0, 0);
    }
}

/// Roads and trenches.
pub fn earthworks(
    mut commands: Commands,
    battle: Res<Battle>,
    mut shown: ResMut<Shown>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<VeiledMaterial>>,
    veil: Res<Veil>,
) {
    let works = &battle.snapshot.works;
    let shown = &mut *shown;
    if works.roads.is_empty() && works.trenches.is_empty() && shown.trenches.is_empty() {
        return;
    }
    if shown.material == Handle::default() {
        shown.material = materials.add(VeiledMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.9,
                reflectance: 0.2,
                // Marks on the road lie close above it.
                depth_bias: 1.0,
                ..default()
            },
            extension: VeilExtension {
                veil: veil.buffer.clone(),
            },
        });
    }
    if !Arc::ptr_eq(&shown.roads, &works.roads) {
        shown.roads = works.roads.clone();
        if let Some(old) = shown.decks.take() {
            commands.entity(old).despawn();
        }
        let mesh = decks(&works.roads, &battle.terrain).mesh();
        let decks = (
            Mesh3d(meshes.add(mesh)),
            MeshMaterial3d(shown.material.clone()),
        );
        shown.decks = Some(commands.spawn(decks).id());
    }
    // A trench changes only by whole pieces.
    let pieces = |t: &Trench| (t.share() * (t.length() / 2.0).round()) as i32;
    let same = |a: &Trench, b: &Trench| (a.a, a.b, pieces(a)) == (b.a, b.b, pieces(b));
    shown.trenches.retain(|(old, entity)| {
        let stays = works.trenches.iter().any(|t| same(t, old));
        if !stays {
            commands.entity(*entity).despawn();
        }
        stays
    });
    for trench in &works.trenches {
        if pieces(trench) == 0 || shown.trenches.iter().any(|(t, _)| same(t, trench)) {
            continue;
        }
        let model = shown.run.get_or_insert_with(|| Model::load("TrenchRun"));
        let mesh = ditch(trench, model, &battle.terrain).mesh();
        let entity = commands
            .spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(shown.material.clone()),
            ))
            .id();
        shown.trenches.push((*trench, entity));
    }
}

/// Where the moving parts of a gate are fixed, and how they stand when it is open so far.
fn hinges(kind: BuildingKind, open: f32) -> Vec<Transform> {
    if kind == BuildingKind::BoomBarrier {
        let lift = Quat::from_rotation_z(open * 85f32.to_radians());
        return vec![Transform::from_xyz(-10.0, 1.1, 0.0).with_rotation(lift)];
    }
    const HINGE: f32 = 12.4;
    let swing = open * 95f32.to_radians();
    vec![
        Transform::from_xyz(-HINGE, 0.0, 0.0).with_rotation(Quat::from_rotation_y(swing)),
        Transform::from_xyz(HINGE, 0.0, 0.0)
            .with_rotation(Quat::from_rotation_y(std::f32::consts::PI - swing)),
    ]
}

/// Lifts the arms of barriers and swings the leaves of iron gates.
pub fn gates(
    mut commands: Commands,
    battle: Res<Battle>,
    houses: Res<super::ground::Shown>,
    mut shown: ResMut<Shown>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut places: Query<&mut Transform>,
) {
    let shown = &mut *shown;
    let gate = |b: &Building| b.kind.is_gate();
    let list = &battle.snapshot.buildings;
    if shown.gates.is_empty() && !list.iter().any(|b| gate(&b.1)) {
        return;
    }
    shown
        .gates
        .retain(|id, _| houses.entity(*id).is_some() && list.iter().any(|b| b.0 == *id));
    for (id, b, _) in list.iter().filter(|b| gate(&b.1)) {
        let Some(house) = houses.entity(*id) else {
            continue;
        };
        let stands = hinges(b.kind, b.care.open);
        if let Some(parts) = shown.gates.get(id) {
            for (part, stand) in parts.iter().zip(stands) {
                if let Ok(mut place) = places.get_mut(*part) {
                    place.set_if_neq(stand);
                }
            }
            continue;
        }
        let mesh = shown.parts.entry((b.kind, b.owner)).or_insert_with(|| {
            let barrier = b.kind == BuildingKind::BoomBarrier;
            let name = if barrier {
                "WallBoomBarrierArm"
            } else {
                "WallIronGateLeaf"
            };
            meshes.add(building_mesh_of(name, b.owner))
        });
        // They go with the building they hang on.
        let parts = stands
            .into_iter()
            .map(|stand| {
                let look = (
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(houses.material()),
                    stand,
                );
                commands.spawn((look, ChildOf(house))).id()
            })
            .collect();
        shown.gates.insert(*id, parts);
    }
}

/// Closed lines around the land of each owner, on the corners of the cells, with the land on the left.
fn outlines(size: IVec2, owners: &[u8], owner: u8) -> Vec<Vec<IVec2>> {
    let own = |x: i32, y: i32| {
        ivec2(x, y).cmpge(IVec2::ZERO).all()
            && ivec2(x, y).cmplt(size).all()
            && owners[(y * size.x + x) as usize] == owner
    };
    // Where each edge that begins at a corner leads; there can be two of them.
    let mut next: Vec<(IVec2, IVec2)> = Vec::new();
    for y in 0..size.y {
        for x in 0..size.x {
            if !own(x, y) {
                continue;
            }
            let sides = [
                (own(x, y - 1), ivec2(x, y), ivec2(x + 1, y)),
                (own(x + 1, y), ivec2(x + 1, y), ivec2(x + 1, y + 1)),
                (own(x, y + 1), ivec2(x + 1, y + 1), ivec2(x, y + 1)),
                (own(x - 1, y), ivec2(x, y + 1), ivec2(x, y)),
            ];
            next.extend(sides.iter().filter(|s| !s.0).map(|s| (s.1, s.2)));
        }
    }
    let mut from: HashMap<IVec2, Vec<IVec2>> = HashMap::default();
    for (a, b) in &next {
        from.entry(*a).or_default().push(*b);
    }
    let mut lines = Vec::new();
    for (start, _) in next {
        let mut line = Vec::new();
        let (mut at, mut way) = (start, IVec2::ZERO);
        while let Some(ends) = from.get_mut(&at).filter(|e| !e.is_empty()) {
            // Where two corners touch, the line stays with the cell it goes around.
            let turn = |b: &IVec2| way.perp_dot(*b - at);
            let i = (0..ends.len()).max_by_key(|i| turn(&ends[*i])).unwrap();
            let end = ends.swap_remove(i);
            line.push(at);
            (way, at) = (end - at, end);
        }
        if line.len() > 2 {
            lines.push(line);
        }
    }
    lines
}

/// Evens out the steps of a closed line, cuts its corners, and moves it a little inwards, so that two owners have
/// their lines side by side.
fn smooth(line: &[IVec2]) -> Vec<Vec2> {
    let mut line: Vec<Vec2> = line.iter().map(|p| p.as_vec2() * CELL).collect();
    let count = line.len();
    // A small piece of land would shrink to nothing.
    for _ in 0..(count / 6).min(8) {
        line = (0..count)
            .map(|i| (line[(i + count - 1) % count] + line[i] * 2.0 + line[(i + 1) % count]) / 4.0)
            .collect();
    }
    for _ in 0..2 {
        line = (0..line.len())
            .flat_map(|i| {
                let (a, b) = (line[i], line[(i + 1) % line.len()]);
                [a.lerp(b, 0.25), a.lerp(b, 0.75)]
            })
            .collect();
    }
    let count = line.len();
    (0..count)
        .map(|i| {
            let way = line[(i + 1) % count] - line[(i + count - 1) % count];
            line[i] + way.normalize_or_zero().perp() * 1.6
        })
        .collect()
}

/// Lines on the ground around everybody's land, as far as the player knows it.
pub fn borders(
    mut commands: Commands,
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    mut shown: ResMut<Shown>,
    mut assets: ResMut<Assets<GizmoAsset>>,
) {
    let state = &battle.snapshot;
    let works = &state.works;
    shown.since += time.delta_secs();
    if works.changes == 0 || shown.since < 0.5 {
        return;
    }
    shown.since = 0.0;
    let friends = state.relations.friends[PLAYER as usize];
    let known = state.known.iter().filter(|k| **k & friends != 0).count();
    if shown.drawn == (works.changes, known) {
        return;
    }
    shown.drawn = (works.changes, known);
    let is_known = |p: Vec2| {
        let c = (p / vision::CELL).floor().as_ivec2();
        let c = c.clamp(IVec2::ZERO, state.cells - 1);
        let i = (c.y * state.cells.x + c.x) as usize;
        state.known.get(i).is_none_or(|k| k & friends != 0)
    };
    let mut lines = GizmoAsset::default();
    let size = Vec2::splat((battle.terrain.steps * STEP) as f32) - 2.0;
    let mut owners: Vec<u8> = works.claims.clone();
    owners.sort_unstable();
    owners.dedup();
    for owner in owners.into_iter().filter(|o| *o != NOBODY) {
        // Everybody knows how far the land of his own side goes.
        let own = friends >> owner & 1 != 0;
        let color = COLORS[owner as usize] * 2.6 + 0.12;
        let color = Color::linear_rgb(color.x, color.y, color.z);
        for line in outlines(works.claimed, &works.claims, owner) {
            let mut line = smooth(&line);
            line.push(line[0]);
            for p in &mut line {
                *p = p.clamp(Vec2::splat(2.0), size);
            }
            for part in line
                .split(|p| !own && !is_known(*p))
                .filter(|p| p.len() > 1)
            {
                let places = part
                    .iter()
                    .map(|p| p.extend(battle.terrain.top(*p) + 0.9).xzy());
                lines.linestrip(places, color);
            }
        }
    }
    let handle = assets.add(lines);
    if let Some((entity, old)) = shown.borders.take() {
        commands.entity(entity).despawn();
        assets.remove(&old);
    }
    let entity = commands
        .spawn(Gizmo {
            handle: handle.clone(),
            line_config: GizmoLineConfig {
                width: 3.0,
                ..default()
            },
            depth_bias: -0.0005,
        })
        .insert(ON_LAND)
        .id();
    shown.borders = Some((entity, handle));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borders_are_closed_lines_around_the_land() {
        // A block with a hole in it, and a cell that touches it at a corner.
        #[rustfmt::skip]
        let owners = [
            1, 1, 1, 9,
            1, 9, 1, 9,
            1, 1, 1, 9,
            9, 9, 9, 1,
        ];
        let lines = outlines(ivec2(4, 4), &owners, 1);
        let mut lengths: Vec<usize> = lines.iter().map(Vec::len).collect();
        lengths.sort_unstable();
        assert_eq!(lengths, [4, 4, 12]);
        for line in lines {
            for i in 0..line.len() {
                let step = line[(i + 1) % line.len()] - line[i];
                assert_eq!(step.abs().element_sum(), 1);
            }
        }
    }
}
