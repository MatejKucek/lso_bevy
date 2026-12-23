//! Trees (`TerrainPropField.cs`). They are only there to look at: nothing in the simulation knows of them. Each piece of
//! 256 m is one shape with all its trees, made when the camera comes near; from far away the ground itself is painted like
//! a wood.

use super::land::spread;
use super::veil::{Veil, VeilExtension, VeiledMaterial};
use crate::game::{Battle, camera::Rig};
use crate::sim::frame::Frame;
use crate::sim::runner::Snapshot;
use crate::sim::scenario::Dice;
use crate::sim::terrain::{COVER, STEP, TILE, Terrain};
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::math::{Vec3Swizzles, ivec2, vec2, vec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// Side of a piece in metres.
const SIDE: f32 = (TILE * STEP) as f32;
/// Up to here every tree is there, and up to there fewer but wider ones.
const NEAR: f32 = 900.0;
const FAR: f32 = 3600.0;
/// Trees on a cell of `COVER` metres in the thickest wood.
const THICK: f32 = 11.0;
/// Pieces that are made in one frame.
const MOST: usize = 24;
/// Free ground around houses and roads.
const EDGE: f32 = 7.0;

struct Wood {
    entity: Option<Entity>,
    fine: bool,
    /// What stood here when it was made; if it is something else now, trees have to go.
    built: u32,
}

#[derive(Resource, Default)]
pub struct Forest {
    woods: HashMap<IVec2, Wood>,
    material: Handle<VeiledMaterial>,
    eye: Vec3,
    houses: usize,
    roads: usize,
    busy: bool,
}

impl Forest {
    pub fn clear(&mut self, commands: &mut Commands) {
        for (_, wood) in self.woods.drain() {
            if let Some(entity) = wood.entity {
                commands.entity(entity).despawn();
            }
        }
        (self.eye, self.houses, self.roads) = (Vec3::ZERO, 0, 0);
    }
}

/// Makes the trees near the camera and takes away those far behind.
pub fn grow(
    mut commands: Commands,
    battle: Res<Battle>,
    mut forest: ResMut<Forest>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<VeiledMaterial>>,
    veil: Res<Veil>,
    camera: Single<&Transform, With<Rig>>,
) {
    let terrain = &*battle.terrain;
    if terrain.cover.forest.is_empty() {
        return;
    }
    let forest = &mut *forest;
    let state = &battle.snapshot;
    let eye = camera.translation;
    let (houses, roads) = (state.buildings.len(), state.works.roads.len());
    let same = houses == forest.houses && roads == forest.roads;
    let dug = !battle.happened.dug.is_empty();
    if same && !dug && !forest.busy && eye.distance_squared(forest.eye) < 400.0 {
        return;
    }
    (forest.eye, forest.houses, forest.roads) = (eye, houses, roads);
    if forest.material == Handle::default() {
        forest.material = materials.add(VeiledMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.95,
                reflectance: 0.15,
                ..default()
            },
            extension: VeilExtension {
                veil: veil.buffer.clone(),
            },
        });
    }
    let across = (terrain.steps + TILE - 1) / TILE;
    let away = |at: IVec2| {
        let lo = at.as_vec2() * SIDE;
        let p = eye.xz();
        let side = p.distance(p.clamp(lo, lo + SIDE));
        side.hypot((eye.y - terrain.top(lo + SIDE * 0.5)).max(0.0))
    };
    forest.woods.retain(|at, wood| {
        let stays = away(*at) < FAR * 1.1;
        if let (false, Some(entity)) = (stays, wood.entity) {
            commands.entity(entity).despawn();
        }
        stays
    });
    let lo = ((eye.xz() - FAR) / SIDE)
        .floor()
        .as_ivec2()
        .max(IVec2::ZERO);
    let hi = ((eye.xz() + FAR) / SIDE)
        .floor()
        .as_ivec2()
        .min(IVec2::splat(across - 1));
    let mut list: Vec<(f32, IVec2, bool, u32)> = Vec::new();
    for y in lo.y..=hi.y {
        for x in lo.x..=hi.x {
            let at = ivec2(x, y);
            let far = away(at);
            if far > FAR {
                continue;
            }
            let old = forest.woods.get(&at);
            // Neither state is left the moment it is reached, or a piece would change for ever.
            let fine = far < NEAR || old.is_some_and(|w| w.fine && far < NEAR * 1.2);
            let built = built(state, terrain, at);
            if old.is_none_or(|w| w.fine != fine || w.built != built) {
                list.push((far, at, fine, built));
            }
        }
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    forest.busy = list.len() > MOST;
    list.truncate(MOST);
    let made = spread(list.len(), |i| wood(state, terrain, list[i].1, list[i].2));
    for ((_, at, fine, built), mesh) in list.into_iter().zip(made) {
        let entity = mesh.map(|mesh| {
            let mut wood = commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(forest.material.clone()),
                Transform::from_translation((at.as_vec2() * SIDE).extend(0.0).xzy()),
            ));
            if !fine {
                wood.insert(NotShadowCaster);
            }
            wood.id()
        });
        let wood = Wood {
            entity,
            fine,
            built,
        };
        if let Some(Wood {
            entity: Some(old), ..
        }) = forest.woods.insert(at, wood)
        {
            commands.entity(old).despawn();
        }
    }
}

/// Houses that touch a piece.
fn houses(state: &Snapshot, at: IVec2) -> impl Iterator<Item = Frame> {
    let lo = at.as_vec2() * SIDE - EDGE;
    let hi = lo + SIDE + 2.0 * EDGE;
    state
        .buildings
        .iter()
        .map(|b| b.1.frame())
        .filter(move |f| {
            let (min, max) = f.bounds();
            min.cmplt(hi).all() && max.cmpgt(lo).all()
        })
}

/// A number that changes with what stands or has been dug on a piece.
fn built(state: &Snapshot, terrain: &Terrain, at: IVec2) -> u32 {
    let middle = (at.as_vec2() + 0.5) * SIDE;
    let near = |r: &&crate::sim::works::roads::Road| r.distance(middle) < SIDE;
    let mut sum = houses(state, at).fold(0u32, |sum, f| {
        sum.wrapping_mul(31)
            .wrapping_add(f.at.x.to_bits() ^ f.at.y.to_bits().rotate_left(9))
    });
    sum = sum.wrapping_mul(31) + state.works.roads.iter().filter(near).count() as u32;
    let lo = at * TILE;
    let dug = (0..64).filter(|i| terrain.dug(lo.x + i % 8 * 8 + 4, lo.y + i / 8 * 8 + 4) > 0.3);
    sum.wrapping_mul(97).wrapping_add(dug.count() as u32)
}

/// All trees of a piece as one shape, or nothing if there are none.
fn wood(state: &Snapshot, terrain: &Terrain, at: IVec2, fine: bool) -> Option<Mesh> {
    let cover = &terrain.cover;
    let corner = at.as_vec2() * SIDE;
    let cells = (SIDE / COVER) as i32;
    let first = at * cells;
    let houses: Vec<Frame> = houses(state, at).collect();
    let roads: Vec<_> = state
        .works
        .roads
        .iter()
        .filter(|r| r.distance(corner + SIDE * 0.5) < SIDE)
        .collect();
    let mut shape = Shape::default();
    for i in 0..cells * cells {
        let c = first + ivec2(i % cells, i / cells);
        if c.max_element() >= cover.across {
            continue;
        }
        let dense = f32::from(cover.forest[(c.y * cover.across + c.x) as usize]) / 255.0;
        if dense < 0.02 {
            continue;
        }
        let mut dice = Dice((c.y as u64) << 32 | c.x as u64 ^ 0x5DEE_CE66);
        dice.roll();
        let (share, wide) = if fine { (1.0, 1.0) } else { (0.4, 1.55) };
        let count = (dense * THICK * share + dice.roll()) as i32;
        for _ in 0..count {
            let p = (c.as_vec2() + vec2(dice.roll(), dice.roll())) * COVER;
            let (size, kind, turn, shade) = (dice.roll(), dice.roll(), dice.roll(), dice.roll());
            let step = (p / STEP as f32).round().as_ivec2();
            let height = terrain.height(p);
            if height < 1.5
                || terrain.dug(step.x, step.y) > 0.1
                || houses
                    .iter()
                    .any(|h| h.near(p).distance_squared(p) < EDGE * EDGE)
                || roads.iter().any(|r| r.distance(p) < 10.0 + EDGE)
            {
                continue;
            }
            let place = (p - corner).extend(height - 0.3).xzy();
            // Firs higher up, other trees below.
            let fir = kind < 0.25 + height / 90.0;
            let tall = if fir {
                11.0 + 9.0 * size
            } else {
                8.0 + 6.0 * size
            };
            let tree = Tree {
                at: place,
                tall: tall * (0.5 + 0.5 * wide),
                wide: tall * wide * if fir { 0.24 } else { 0.40 },
                turn: turn * std::f32::consts::TAU,
                fir,
                shade: 0.7 + 0.6 * shade,
            };
            shape.add(&tree, fine);
        }
    }
    (!shape.indices.is_empty()).then(|| shape.mesh())
}

struct Tree {
    at: Vec3,
    tall: f32,
    wide: f32,
    turn: f32,
    fir: bool,
    shade: f32,
}

/// Corners with their colours, and what they are joined to.
#[derive(Default)]
pub struct Shape {
    pub positions: Vec<Vec3>,
    pub normals: Vec<Vec3>,
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

impl Shape {
    /// Rings from the bottom to the top: height and radius as shares of the tree.
    fn add(&mut self, tree: &Tree, fine: bool) {
        const FIR: [(f32, f32); 4] = [(0.14, 1.0), (0.45, 0.45), (0.45, 0.72), (1.0, 0.0)];
        const LEAVES: [(f32, f32); 4] = [(0.22, 0.45), (0.45, 1.0), (0.75, 0.85), (1.0, 0.0)];
        const FEW: [(f32, f32); 2] = [(0.1, 1.0), (1.0, 0.0)];
        const DOME: [(f32, f32); 3] = [(0.2, 0.9), (0.65, 0.9), (1.0, 0.0)];
        let (rings, corners): (&[_], usize) = match (fine, tree.fir) {
            (true, true) => (&FIR, 6),
            (true, false) => (&LEAVES, 6),
            (false, true) => (&FEW, 4),
            (false, false) => (&DOME, 4),
        };
        let green = if tree.fir {
            vec3(0.022, 0.048, 0.024)
        } else {
            vec3(0.050, 0.082, 0.022)
        } * tree.shade;
        if fine {
            let trunk = [(0.0, 0.10), (0.3, 0.07)];
            self.body(tree, &trunk, 3, vec3(0.07, 0.05, 0.035));
        }
        self.body(tree, rings, corners, green);
    }

    fn body(&mut self, tree: &Tree, rings: &[(f32, f32)], corners: usize, color: Vec3) {
        let first = self.positions.len() as u32;
        for (k, (up, out)) in rings.iter().enumerate() {
            for i in 0..corners {
                // Every other ring is turned a little, so that it does not look like a tower.
                let turn = tree.turn
                    + (i as f32 + 0.5 * (k % 2) as f32) * std::f32::consts::TAU / corners as f32;
                let way = vec3(turn.cos(), 0.0, turn.sin());
                self.positions
                    .push(tree.at + way * out * tree.wide + Vec3::Y * up * tree.tall);
                self.normals
                    .push((way * 0.8 + Vec3::Y * (0.25 + up * 0.7)).normalize());
                // It is darker inside and below.
                let light = 0.55 + 0.6 * up;
                self.colors.push((color * light).extend(1.0).to_array());
            }
        }
        let corners = corners as u32;
        for k in 0..rings.len() as u32 - 1 {
            for i in 0..corners {
                let (a, b) = (
                    first + k * corners + i,
                    first + k * corners + (i + 1) % corners,
                );
                let (c, d) = (a + corners, b + corners);
                self.indices.extend([a, c, b]);
                if rings[k as usize + 1].1 > 0.0 {
                    self.indices.extend([b, c, d]);
                }
            }
        }
    }

    pub fn mesh(self) -> Mesh {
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
