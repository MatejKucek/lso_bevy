//! The shape of the land and the water on it. Near the camera there is a corner every 4 m, farther away the pieces
//! get larger and coarser, so the largest map costs about as much as a small one (`TerrainClipmap`).

use super::ground::GroundMaterial;
use crate::game::{Battle, Stage, camera::Rig};
use crate::sim::terrain::{STEP, TILE, Terrain};
use crate::sim::works::roads::Road;
use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Aabb;
use bevy::camera::visibility::NoAutoAabb;
use bevy::math::{Vec3Swizzles, ivec2, vec2, vec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::tasks::ComputeTaskPool;

/// Squares along the side of a piece, however large it is.
const PIECE: i32 = 64;
/// A piece is taken apart when it is closer than so many times its size. More than 1.5, so that pieces side by
/// side never differ by more than one level.
const SHARP: f32 = 2.0;
/// Farther away than this a road does not show in the ground.
const FAR: f32 = 40.0;
/// Up to this distance the land under roads and pits is drawn as if one stood closer.
const BUSY: f32 = 6000.0;

/// Place of a piece: level, then column and row among those of its level. A square of level 0 is one step.
type Key = (u8, i32, i32);

struct Piece {
    entity: Entity,
    mesh: Handle<Mesh>,
    /// Sides at which the neighbour is coarser: left, right, upper, lower.
    joints: u8,
}

/// The pieces that make up the land at the moment.
#[derive(Resource)]
pub struct Pieces {
    shown: HashMap<Key, Piece>,
    material: Handle<GroundMaterial>,
    /// Where the eye was when they were chosen.
    eye: Vec3,
    /// Places whose ground must not get coarse although the eye is far away.
    busy: Vec<Vec2>,
}

impl Pieces {
    pub fn new(material: Handle<GroundMaterial>) -> Self {
        Self {
            shown: HashMap::default(),
            material,
            eye: Vec3::MAX,
            busy: Vec::new(),
        }
    }
}

/// Runs `job` for all numbers below `count` on Bevy's threads.
pub fn spread<T: Send + 'static>(count: usize, job: impl Fn(usize) -> T + Sync) -> Vec<T> {
    let job = &job;
    ComputeTaskPool::get().scope(|scope| {
        for i in 0..count {
            scope.spawn(async move { job(i) });
        }
    })
}

/// Chooses the pieces for where the camera is now, and makes those that are new or in which somebody has dug.
pub fn shape(
    mut commands: Commands,
    mut battle: ResMut<Battle>,
    mut pieces: ResMut<Pieces>,
    mut meshes: ResMut<Assets<Mesh>>,
    camera: Single<&Transform, With<Rig>>,
) {
    let pieces = &mut *pieces;
    let eye = camera.translation;
    let dug = if battle.happened.dug.is_empty() {
        Vec::new()
    } else {
        std::mem::take(&mut battle.happened.dug)
    };
    let near = (eye.y * 0.04).max(12.0);
    if dug.is_empty() && eye.distance_squared(pieces.eye) < near * near {
        return;
    }
    let (terrain, state) = (&*battle.terrain, &battle.snapshot);
    if !dug.is_empty() || pieces.shown.is_empty() {
        pieces.busy.clear();
        pieces.busy.extend(state.pits.iter().map(|p| p.at));
        for road in state.works.roads.iter() {
            let parts = (road.a.distance(road.b) / 250.0).ceil().max(1.0);
            let places = (0..=parts as i32).map(|i| road.a.lerp(road.b, i as f32 / parts));
            pieces.busy.extend(places);
        }
    }
    pieces.eye = eye;
    let chosen = choose(terrain, eye, &pieces.busy);

    pieces.shown.retain(|key, piece| {
        let stays = chosen.contains_key(key);
        if !stays {
            commands.entity(piece.entity).despawn();
        }
        stays
    });
    let changed = |key: &Key| {
        let (lo, hi) = bounds(*key);
        let edge = (STEP << key.0) as f32;
        dug.iter()
            .any(|(min, max)| (*min - edge).cmplt(hi).all() && (*max + edge).cmpgt(lo).all())
    };
    let old = |key: &Key| pieces.shown.get(key).map(|p| p.joints);
    let list: Vec<(Key, u8)> = chosen
        .into_iter()
        .filter(|(key, joints)| old(key) != Some(*joints) || changed(key))
        .collect();
    let roads = &state.works.roads;
    let made = spread(list.len(), |i| mesh(terrain, roads, list[i].0, list[i].1));
    for ((key, joints), (mesh, around)) in list.into_iter().zip(made) {
        if let Some(piece) = pieces.shown.get_mut(&key) {
            piece.joints = joints;
            meshes.insert(&piece.mesh, mesh).ok();
            commands.entity(piece.entity).insert(around);
            continue;
        }
        let mesh = meshes.add(mesh);
        let entity = commands
            .spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(pieces.material.clone()),
                around,
                NoAutoAabb,
                DespawnOnExit(Stage::Match),
            ))
            .id();
        pieces.shown.insert(
            key,
            Piece {
                entity,
                mesh,
                joints,
            },
        );
    }
}

/// Corners of a piece in metres.
fn bounds((level, x, y): Key) -> (Vec2, Vec2) {
    let side = ((PIECE * STEP) << level) as f32;
    let lo = ivec2(x, y).as_vec2() * side;
    (lo, lo + side)
}

/// The pieces that cover the map, small ones near the eye, and at which sides each meets a coarser one.
fn choose(terrain: &Terrain, eye: Vec3, busy: &[Vec2]) -> HashMap<Key, u8> {
    let count = (terrain.steps + PIECE - 1) / PIECE;
    let top = (count as u32).next_power_of_two().trailing_zeros() as u8;
    let above = eye.y - terrain.top(eye.xz());
    // Something looks at a busy place from so high that its pieces are of level 1.
    let watch = SHARP * ((PIECE * STEP) << 1) as f32 * 1.01;
    let mut eyes = vec![(eye.xz(), above.max(0.0))];
    let seen = busy
        .iter()
        .filter(|p| eye.distance(p.extend(0.0).xzy()) < BUSY);
    eyes.extend(seen.map(|p| (*p, watch)));

    let mut leaves: HashMap<Key, u8> = HashMap::default();
    let mut open: Vec<Key> = vec![(top, 0, 0)];
    while let Some(key) = open.pop() {
        let (level, x, y) = key;
        if (x.max(y) << level) >= count {
            continue;
        }
        let (lo, hi) = bounds(key);
        let limit = (SHARP * (hi.x - lo.x)).powi(2);
        let close = |(at, height): &(Vec2, f32)| {
            at.clamp(lo, hi).distance_squared(*at) + height * height < limit
        };
        if level > 0 && eyes.iter().any(close) {
            for i in 0..4 {
                open.push((level - 1, x * 2 + i % 2, y * 2 + i / 2));
            }
        } else {
            leaves.insert(key, 0);
        }
    }
    let joints: Vec<(Key, u8)> = leaves
        .keys()
        .map(|key| {
            let (level, x, y) = *key;
            let coarser =
                |dx: i32, dy: i32| leaves.contains_key(&(level + 1, (x + dx) >> 1, (y + dy) >> 1));
            let sides = [(-1, 0), (1, 0), (0, -1), (0, 1)];
            let bits = sides.iter().enumerate();
            (
                *key,
                bits.map(|(i, (dx, dy))| u8::from(coarser(*dx, *dy)) << i)
                    .sum(),
            )
        })
        .collect();
    leaves.extend(joints);
    leaves
}

/// The land of one piece. Where its neighbour is coarser, every other corner of that side lies on the one before it,
/// so that both have the same edge and nothing shines through.
fn mesh(terrain: &Terrain, roads: &[Road], key: Key, joints: u8) -> (Mesh, Aabb) {
    let (level, column, row) = key;
    let step = 1 << level;
    let first = ivec2(column, row) * (PIECE << level);
    let side = PIECE + 1;
    let (lo, hi) = bounds(key);
    let near: Vec<&Road> = roads
        .iter()
        .filter(|r| {
            level < 3 && r.a.min(r.b).cmplt(hi + FAR).all() && r.a.max(r.b).cmpgt(lo - FAR).all()
        })
        .collect();
    let count = (side * side) as usize;
    let mut positions = Vec::with_capacity(count);
    let mut normals = Vec::with_capacity(count);
    // The first number tells how deep somebody has dug here, the second how far it is to the next road.
    let mut dug = Vec::with_capacity(count);
    let (mut low, mut high) = (f32::MAX, f32::MIN);
    for y in 0..side {
        for x in 0..side {
            // Beyond the end of the map everything lies on its edge.
            let c = (first + ivec2(x, y) * step).min(IVec2::splat(terrain.steps));
            let at = |dx: i32, dy: i32| terrain.at_step(c.x + dx * step, c.y + dy * step);
            let height = at(0, 0);
            (low, high) = (low.min(height), high.max(height));
            let p = c.as_vec2() * STEP as f32;
            positions.push([p.x, height, p.y]);
            let slope = vec3(
                at(-1, 0) - at(1, 0),
                (2 * STEP * step) as f32,
                at(0, -1) - at(0, 1),
            );
            normals.push(slope.normalize().to_array());
            let road = near.iter().map(|r| r.distance(p)).fold(FAR, f32::min);
            let deep = terrain.dug(c.x, c.y);
            // Where nobody has dug it is how thick the wood is there, below 0.
            let first = if deep > 0.0 { deep } else { -terrain.wood(p) };
            dug.push([first, road]);
        }
    }
    let corner = |mut x: i32, mut y: i32| {
        let joint = |bit: u8, on: bool| on && joints >> bit & 1 != 0;
        if joint(0, x == 0) || joint(1, x == PIECE) {
            y &= !1;
        }
        if joint(2, y == 0) || joint(3, y == PIECE) {
            x &= !1;
        }
        (y * side + x) as u16
    };
    let mut indices = Vec::with_capacity((PIECE * PIECE * 6) as usize);
    for y in 0..PIECE {
        for x in 0..PIECE {
            let (a, b) = (corner(x, y), corner(x + 1, y));
            let (c, d) = (corner(x, y + 1), corner(x + 1, y + 1));
            for triangle in [[a, c, b], [b, c, d]] {
                let [p, q, r] = triangle;
                if p != q && q != r && r != p {
                    indices.extend(triangle);
                }
            }
        }
    }
    let mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, dug)
    .with_inserted_indices(Indices::U16(indices));
    let around = Aabb::from_min_max(vec3(lo.x, low, lo.y), vec3(hi.x, high, hi.y));
    (mesh, around)
}

/// The sea around the land, and sheets of water over all places that are low by nature.
pub fn water(terrain: &Terrain) -> Mesh {
    // So far that the end of the sea cannot be told from the horizon.
    const FAR: f32 = 200_000.0;
    let size = (terrain.steps * STEP) as f32;
    let mut quads = vec![
        (vec2(-FAR, -FAR), vec2(size + FAR, 0.0)),
        (vec2(-FAR, size), vec2(size + FAR, size + FAR)),
        (vec2(-FAR, 0.0), vec2(0.0, size)),
        (vec2(size, 0.0), vec2(size + FAR, size)),
    ];
    let across = (terrain.steps + TILE - 1) / TILE;
    let tiles = spread((across * across) as usize, |i| {
        let corner = ivec2(i as i32 % across, i as i32 / across) * TILE;
        let end = (corner + TILE).min(IVec2::splat(terrain.steps));
        let mut quads: Vec<(IVec2, IVec2)> = Vec::new();
        for y in corner.y..end.y {
            let wet = |x: i32| x < end.x && (0..4).any(|i| terrain.is_wet(x + i % 2, y + i / 2));
            let mut from = None;
            for x in corner.x..=end.x {
                match (from, wet(x)) {
                    (None, true) => from = Some(x),
                    (Some(start), false) => {
                        // The same strip as in the row above only gets wider.
                        let above = quads.iter_mut().rev().take(8);
                        let same = |q: &&mut (IVec2, IVec2)| q.0.x == start && q.1 == ivec2(x, y);
                        match above.into_iter().find(same) {
                            Some(quad) => quad.1.y = y + 1,
                            None => quads.push((ivec2(start, y), ivec2(x, y + 1))),
                        }
                        from = None;
                    }
                    _ => {}
                }
            }
        }
        quads
    });
    let place = |c: IVec2| c.as_vec2() * STEP as f32;
    let all = tiles.into_iter().flatten();
    quads.extend(all.map(|(lo, hi)| (place(lo), place(hi))));
    let mut positions = Vec::with_capacity(quads.len() * 4);
    let mut indices = Vec::with_capacity(quads.len() * 6);
    for (lo, hi) in quads {
        let a = positions.len() as u32;
        positions.extend([
            [lo.x, 0.0, lo.y],
            [lo.x, 0.0, hi.y],
            [hi.x, 0.0, lo.y],
            [hi.x, 0.0, hi.y],
        ]);
        indices.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
    }
    let normals = vec![[0.0f32, 1.0, 0.0]; positions.len()];
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All pieces together cover the map once, and none lies beside one that is more than a level coarser.
    #[test]
    fn pieces_fit_together() {
        let terrain = Terrain::plain(IVec2::splat(64), 0.0);
        let busy = [vec2(6000.0, 7000.0), vec2(300.0, 300.0)];
        for eye in [
            vec3(100.0, 30.0, 50.0),
            vec3(4100.0, 700.0, 3000.0),
            vec3(8000.0, 9000.0, 100.0),
        ] {
            let all = choose(&terrain, eye, &busy);
            let area: i64 = all.keys().map(|k| 1i64 << (2 * k.0)).sum();
            assert_eq!(area, 32 * 32);
            for (level, x, y) in all.keys() {
                for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
                    let (nx, ny) = (x + dx, y + dy);
                    let coarser = (2..6).any(|up| {
                        nx >= 0 && ny >= 0 && all.contains_key(&(level + up, nx >> up, ny >> up))
                    });
                    assert!(!coarser, "beside {level} {x} {y}");
                }
            }
            assert!(all.len() < 400, "{} pieces", all.len());
        }
        let near = choose(&terrain, vec3(4100.0, 30.0, 3000.0), &[]);
        assert!(near.contains_key(&(0, 16, 11)));
    }

    /// Corners that the triangles of a piece really use on the line x = `at`, as bits, so that they are compared
    /// exactly.
    fn edge(terrain: &Terrain, key: Key, joints: u8, at: f32) -> Vec<(u32, u32)> {
        let (mesh, _) = mesh(terrain, &[], key, joints);
        let places = mesh.attribute(Mesh::ATTRIBUTE_POSITION).unwrap();
        let places = places.as_float3().unwrap();
        let used = mesh.indices().unwrap().iter().map(|i| places[i]);
        let mut line: Vec<(u32, u32)> = used
            .filter(|p| p[0] == at)
            .map(|p| (p[2].to_bits(), p[1].to_bits()))
            .collect();
        line.sort_unstable();
        line.dedup();
        line
    }

    /// A fine piece has the same edge as the coarse one beside it: no corner of one lies on a line of the other.
    #[test]
    fn a_fine_and_a_coarse_piece_have_the_same_edge() {
        let hills = |p: Vec2| (p.x / 37.0).sin() * 20.0 + (p.y / 23.0).cos() * 15.0 + 60.0;
        let terrain = Terrain::from_heights(IVec2::splat(8), hills);
        // Two pieces of 256 m on the left of x = 512, one of 512 m on the right.
        let coarse = edge(&terrain, (1, 1, 0), 0, 512.0);
        let right = 1 << 1;
        let mut fine = edge(&terrain, (0, 1, 0), right, 512.0);
        fine.extend(edge(&terrain, (0, 1, 1), right, 512.0));
        fine.sort_unstable();
        fine.dedup();
        assert_eq!(coarse.len(), PIECE as usize + 1);
        assert_eq!(fine, coarse);
        // Without the joint there are corners the coarse one does not have.
        assert_ne!(
            edge(&terrain, (0, 1, 0), 0, 512.0).len(),
            PIECE as usize / 2 + 1
        );
    }
}
