//! Trees (`TerrainPropField.cs`). They are only there to look at: nothing in the simulation knows of them. Each piece of
//! 256 m is made when the camera comes near: right in front of it out of whole models, farther away as one shape in which
//! two or three pictures stand for a tree. From very far the ground itself is painted like a wood.

use super::land::spread;
use super::mass::{Copy, Tint};
use super::rays::Rays;
use super::things::{Catalog, FIRS, Group, LEAFY, Place, Placed, Scenery};
use super::veil::{Veil, VeilExtension, VeiledMaterial};
use crate::game::{Battle, camera::Rig, menu::Options};
use crate::sim::frame::Frame;
use crate::sim::runner::Snapshot;
use crate::sim::scenario::Dice;
use crate::sim::terrain::{COVER, STEP, TILE, Terrain};
use crate::sim::works::roads::Road;
use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::math::{Vec3Swizzles, ivec2, vec2, vec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// Side of a piece in metres.
const SIDE: f32 = (TILE * STEP) as f32;
/// Up to here trees are models, up to the next every tree is there, and up to the last fewer but wider ones.
const MODELS: f32 = 230.0;
const NEAR: f32 = 900.0;
const FAR: f32 = 3600.0;
/// Trees on a cell of `COVER` metres in the thickest wood.
const THICK: f32 = 11.0;
/// Pieces that are made in one frame.
const MOST: usize = 24;
/// Free ground around houses and roads.
const EDGE: f32 = 7.0;

#[derive(Clone, Copy, PartialEq)]
enum Detail {
    Models,
    Fine,
    Coarse,
}

struct Wood {
    entity: Option<Entity>,
    detail: Detail,
    /// What stood here when it was made; if it is something else now, trees have to go.
    built: u32,
    /// Rays can hit its trees.
    traced: bool,
}

#[derive(Resource, Default)]
pub struct Forest {
    woods: HashMap<IVec2, Wood>,
    material: Handle<VeiledMaterial>,
    eye: Vec3,
    houses: usize,
    roads: usize,
    busy: bool,
    rays: bool,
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
    catalog: Res<Catalog>,
    mut scenery: ResMut<Scenery>,
    camera: Single<&Transform, With<Rig>>,
    options: Res<Options>,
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
    let rays = options.rays != Rays::Off;
    let same = same && rays == forest.rays;
    if same && !dug && !forest.busy && eye.distance_squared(forest.eye) < 400.0 {
        return;
    }
    (forest.eye, forest.houses, forest.roads) = (eye, houses, roads);
    forest.rays = rays;
    if forest.material == Handle::default() {
        forest.material = materials.add(VeiledMaterial {
            base: StandardMaterial {
                base_color_texture: Some(catalog.foliage.clone()),
                alpha_mode: AlphaMode::Mask(0.5),
                double_sided: true,
                cull_mode: None,
                perceptual_roughness: 0.95,
                reflectance: 0.15,
                ..default()
            },
            extension: VeilExtension {
                veil: veil.buffer.clone(),
                lit: super::rays::LIT,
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
        if !stays {
            scenery.0.remove(&Place::Tree(*at));
            scenery.1.remove(at);
            if let Some(entity) = wood.entity {
                commands.entity(entity).despawn();
            }
        }
        stays
    });
    let lo = ((eye.xz() - FAR) / SIDE)
        .floor()
        .as_ivec2()
        .max(IVec2::ZERO);
    let hi = ((eye.xz() + FAR) / SIDE).floor().as_ivec2().min(across - 1);
    let mut list: Vec<(f32, IVec2, Detail, u32)> = Vec::new();
    let near = Works::new(state, lo.as_vec2() * SIDE, (hi + 1).as_vec2() * SIDE);
    for y in lo.y..=hi.y {
        for x in lo.x..=hi.x {
            let at = ivec2(x, y);
            let far = away(at);
            if far > FAR {
                continue;
            }
            let old = forest.woods.get(&at);
            // Neither state is left the moment it is reached, or a piece would change for ever.
            let within = |reach: f32, detail: Detail| {
                far < reach || far < reach * 1.2 && old.is_some_and(|w| w.detail == detail)
            };
            let detail = if within(MODELS, Detail::Models) {
                Detail::Models
            } else if within(NEAR, Detail::Fine) {
                Detail::Fine
            } else {
                Detail::Coarse
            };
            let built = built(&near, terrain, at);
            let traced = rays && detail == Detail::Fine;
            if old.is_none_or(|w| w.detail != detail || w.built != built || w.traced != traced) {
                list.push((far, at, detail, built));
            }
        }
    }
    list.sort_by(|a, b| a.0.total_cmp(&b.0));
    forest.busy = list.len() > MOST;
    list.truncate(MOST);
    let catalog = &*catalog;
    let made = spread(list.len(), |i| {
        let (_, at, detail, _) = list[i];
        let trees = wood(&near, terrain, at, detail == Detail::Coarse);
        if trees.is_empty() {
            (None, None)
        } else if detail == Detail::Models {
            (Some(models(&trees, at, catalog, false)), None)
        } else {
            let traced = rays && detail == Detail::Fine;
            (
                traced.then(|| models(&trees, at, catalog, true)),
                Some(cards(&trees, catalog)),
            )
        }
    });
    for ((_, at, detail, built), (group, mesh)) in list.into_iter().zip(made) {
        scenery.0.remove(&Place::Tree(at));
        scenery.1.remove(&at);
        match group {
            Some(group) if mesh.is_none() => {
                scenery.0.insert(Place::Tree(at), group);
            }
            Some(group) => {
                scenery.1.insert(at, group);
            }
            None => {}
        }
        let entity = mesh.map(|mesh| {
            let mut wood = commands.spawn((
                Mesh3d(meshes.add(mesh)),
                MeshMaterial3d(forest.material.clone()),
                Transform::from_translation((at.as_vec2() * SIDE).extend(0.0).xzy()),
            ));
            if detail == Detail::Coarse {
                wood.insert(NotShadowCaster);
            }
            wood.id()
        });
        let wood = Wood {
            entity,
            detail,
            built,
            traced: rays && detail == Detail::Fine,
        };
        if let Some(Wood {
            entity: Some(old), ..
        }) = forest.woods.insert(at, wood)
        {
            commands.entity(old).despawn();
        }
    }
}

/// What has been built around the camera, which is little of what stands on a large map.
struct Works {
    houses: Vec<Frame>,
    roads: Vec<Road>,
}

fn touches((min, max): (Vec2, Vec2), lo: Vec2, hi: Vec2) -> bool {
    min.cmplt(hi).all() && max.cmpgt(lo).all()
}

impl Works {
    fn new(state: &Snapshot, lo: Vec2, hi: Vec2) -> Self {
        let (lo, hi) = (lo - SIDE, hi + SIDE);
        let houses = state.buildings.iter().map(|b| b.1.frame());
        let roads = state.works.roads.iter().copied();
        Self {
            houses: houses.filter(|f| touches(f.bounds(), lo, hi)).collect(),
            roads: roads.filter(|r| touches(r.bounds(), lo, hi)).collect(),
        }
    }

    /// Houses that touch a piece.
    fn houses(&self, at: IVec2) -> impl Iterator<Item = Frame> {
        let lo = at.as_vec2() * SIDE - EDGE;
        let hi = lo + SIDE + 2.0 * EDGE;
        let all = self.houses.iter().copied();
        all.filter(move |f| touches(f.bounds(), lo, hi))
    }
}

/// A number that changes with what stands or has been dug on a piece.
fn built(near: &Works, terrain: &Terrain, at: IVec2) -> u32 {
    let middle = (at.as_vec2() + 0.5) * SIDE;
    let close = |r: &&Road| r.distance(middle) < SIDE;
    let mut sum = near.houses(at).fold(0u32, |sum, f| {
        sum.wrapping_mul(31)
            .wrapping_add(f.at.x.to_bits() ^ f.at.y.to_bits().rotate_left(9))
    });
    sum = sum.wrapping_mul(31) + near.roads.iter().filter(close).count() as u32;
    let lo = at * TILE;
    let dug = (0..64).filter(|i| terrain.dug(lo.x + i % 8 * 8 + 4, lo.y + i / 8 * 8 + 4) > 0.3);
    sum.wrapping_mul(97).wrapping_add(dug.count() as u32)
}

/// All trees of a piece, or fewer but wider ones.
fn wood(near: &Works, terrain: &Terrain, at: IVec2, few: bool) -> Vec<Tree> {
    let cover = &terrain.cover;
    let corner = at.as_vec2() * SIDE;
    let cells = (SIDE / COVER) as i32;
    let first = at * cells;
    let houses: Vec<Frame> = near.houses(at).collect();
    let roads: Vec<_> = near
        .roads
        .iter()
        .filter(|r| r.distance(corner + SIDE * 0.5) < SIDE)
        .collect();
    let mut trees = Vec::new();
    for i in 0..cells * cells {
        let c = first + ivec2(i % cells, i / cells);
        if c.cmpge(cover.across).any() {
            continue;
        }
        let dense = f32::from(cover.forest[(c.y * cover.across.x + c.x) as usize]) / 255.0;
        if dense < 0.02 {
            continue;
        }
        let mut dice = Dice((c.y as u64) << 32 | c.x as u64 ^ 0x5DEE_CE66);
        dice.roll();
        let (share, wide) = if few { (0.4, 1.55) } else { (1.0, 1.0) };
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
            let model = if fir { 0 } else { FIRS.len() } + (size * 977.0) as usize % 4;
            trees.push(Tree {
                at: place,
                tall: tall * (0.5 + 0.5 * wide),
                wide,
                turn: turn * std::f32::consts::TAU,
                model,
                shade: 0.6 + 0.4 * shade,
            });
        }
    }
    trees
}

struct Tree {
    /// From the corner of its piece.
    at: Vec3,
    tall: f32,
    /// How many times wider than its model.
    wide: f32,
    turn: f32,
    /// Place among the firs and the other trees after them.
    model: usize,
    shade: f32,
}

/// Trees right in front of the camera; or, as high as those of `cards`, for rays.
fn models(trees: &[Tree], at: IVec2, catalog: &Catalog, as_cards: bool) -> Group {
    let corner = (at.as_vec2() * SIDE).extend(0.0).xzy();
    let numbers: Vec<usize> = FIRS
        .iter()
        .chain(&LEAFY)
        .map(|n| catalog.number(n))
        .collect();
    let list = trees.iter().map(|tree| {
        let model = numbers[tree.model];
        let high = if as_cards {
            catalog.cards[tree.model].extent().1.y * 2.0
        } else {
            catalog.shapes[model].hi.y
        };
        let size = tree.tall / high;
        let at = corner + tree.at;
        let tint = Tint::new(Vec3::splat(tree.shade), 0.0);
        Placed {
            model,
            copy: Copy::new(at, tree.turn, size, tint),
            middle: at + Vec3::Y * tree.tall * 0.5,
            radius: tree.tall * 0.6,
        }
    });
    Group::new(list.collect())
}

/// Trees farther away: the coarsest level of their models, all in one shape.
fn cards(trees: &[Tree], catalog: &Catalog) -> Mesh {
    let (mut positions, mut normals) = (Vec::new(), Vec::new());
    let (mut uvs, mut colors, mut indices) = (Vec::new(), Vec::new(), Vec::new());
    for tree in trees {
        let card = &catalog.cards[tree.model];
        let size = tree.tall / card.extent().1.y * 0.5;
        // As in `mass.wesl` a turn leads from +x to +z.
        let turn = Quat::from_rotation_y(-tree.turn);
        let first = positions.len() as u32;
        for ((p, n), paint) in card.frames[0].iter().zip(&card.paint) {
            let p = *p * vec3(tree.wide, 1.0, tree.wide) * size;
            positions.push(tree.at + turn * p);
            normals.push(turn * *n);
            uvs.push(paint.uv);
            colors.push(Vec3::splat(tree.shade).extend(1.0));
        }
        indices.extend(card.indices.iter().map(|i| first + i));
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(indices))
}
