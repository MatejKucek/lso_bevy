//! The land, the water, the buildings and the light on them.

use super::models::{FOLDER, Model};
use super::units::COLORS;
use super::veil::{Veil, VeilExtension, VeiledMaterial};
use crate::game::Stage;
use crate::game::{Battle, PLAYER};
use crate::sim::Building;
use crate::sim::base::water_beside;
use crate::sim::buildings::{BuildingKind, Site};
use crate::sim::runner::Snapshot;
use crate::sim::terrain::{STEP, Terrain};
use crate::sim::works::roads::Road;
use bevy::asset::RenderAssetUsages;
use bevy::image::{
    CompressedImageFormats, ImageAddressMode, ImageFilterMode, ImageSampler,
    ImageSamplerDescriptor, ImageType,
};
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::light::{
    Atmosphere, CascadeShadowConfigBuilder, NotShadowCaster, NotShadowReceiver, SunDisk,
};
use bevy::math::{Vec3Swizzles, ivec2, vec2, vec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, TextureDimension, TextureFormat};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

pub type GroundMaterial = ExtendedMaterial<StandardMaterial, GroundExtension>;

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct GroundExtension {
    #[texture(100, dimension = "2d_array")]
    #[sampler(101)]
    textures: Handle<Image>,
    #[storage(120, read_only)]
    veil: Handle<ShaderBuffer>,
}

impl MaterialExtension for GroundExtension {
    fn fragment_shader() -> ShaderRef {
        "shaders/ground.wesl".into()
    }
}

/// How many times clearer than on earth the air is.
const CLEAR: f32 = 6.0;

/// Steps along the side of one piece of land.
const PIECE: i32 = 64;
/// Farther away than this a road does not show in the ground.
const FAR: f32 = 40.0;

/// Meshes of the land, row by row.
#[derive(Resource)]
pub struct Pieces(Vec<Handle<Mesh>>);

pub fn setup(
    mut commands: Commands,
    battle: Res<Battle>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut materials: ResMut<Assets<VeiledMaterial>>,
    veil: Res<Veil>,
    mut media: ResMut<Assets<ScatteringMedium>>,
) {
    let terrain = &*battle.terrain;
    let over = || DespawnOnExit(Stage::Match);
    let ground = grounds.add(GroundMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.95,
            reflectance: 0.2,
            ..default()
        },
        extension: GroundExtension {
            textures: images.add(textures(&["grass", "rock", "sand"])),
            veil: veil.buffer.clone(),
        },
    });
    let mut pieces = Vec::new();
    for y in 0..terrain.steps / PIECE {
        for x in 0..terrain.steps / PIECE {
            let mesh = meshes.add(piece(terrain, &[], x * PIECE, y * PIECE));
            pieces.push(mesh.clone());
            commands.spawn((Mesh3d(mesh), MeshMaterial3d(ground.clone()), over()));
        }
    }
    commands.insert_resource(Pieces(pieces));
    commands.spawn((
        Mesh3d(meshes.add(water(terrain))),
        MeshMaterial3d(materials.add(VeiledMaterial {
            base: StandardMaterial {
                base_color: Color::linear_rgba(0.012, 0.05, 0.065, 0.86),
                perceptual_roughness: 0.16,
                reflectance: 0.45,
                alpha_mode: AlphaMode::Blend,
                ..default()
            },
            extension: VeilExtension {
                veil: veil.buffer.clone(),
            },
        })),
        NotShadowCaster,
        NotShadowReceiver,
        over(),
    ));

    // A bigger planet has thinner air over the same distance: seen from high above, the land would drown in haze.
    let air = Atmosphere::earth(media.add(ScatteringMedium::earth(256, 256)));
    let middle = Vec3::NEG_Y * air.inner_radius * CLEAR;
    commands.spawn((
        over(),
        air,
        Transform::from_translation(middle).with_scale(Vec3::splat(CLEAR)),
    ));
    // The sun of the C# version stands 24° high; 38° shows more of the ground between the units.
    let sun = Quat::from_rotation_y(0.75) * Quat::from_rotation_x(-38f32.to_radians());
    commands.spawn((
        over(),
        DirectionalLight {
            illuminance: lux::RAW_SUNLIGHT,
            shadow_maps_enabled: true,
            ..default()
        },
        SunDisk::EARTH,
        Transform::from_rotation(sun),
        CascadeShadowConfigBuilder {
            num_cascades: 3,
            minimum_distance: 1.0,
            first_cascade_far_bound: 160.0,
            maximum_distance: 1800.0,
            ..default()
        }
        .build(),
    ));
}

/// Makes the pieces anew where somebody has dug.
pub fn dig(mut battle: ResMut<Battle>, pieces: Res<Pieces>, mut meshes: ResMut<Assets<Mesh>>) {
    if battle.happened.dug.is_empty() {
        return;
    }
    let battle = &mut *battle;
    let count = battle.terrain.steps / PIECE;
    let side = (PIECE * STEP) as f32;
    let mut changed: Vec<IVec2> = Vec::new();
    for (min, max) in battle.happened.dug.drain(..) {
        let lo = ((min - STEP as f32) / side).floor().as_ivec2();
        let hi = ((max + STEP as f32) / side).floor().as_ivec2();
        for y in lo.y.max(0)..=hi.y.min(count - 1) {
            for x in lo.x.max(0)..=hi.x.min(count - 1) {
                if !changed.contains(&IVec2::new(x, y)) {
                    changed.push(IVec2::new(x, y));
                }
            }
        }
    }
    for at in changed {
        let handle = &pieces.0[(at.y * count + at.x) as usize];
        let mesh = piece(
            &battle.terrain,
            &battle.snapshot.works.roads,
            at.x * PIECE,
            at.y * PIECE,
        );
        meshes.insert(handle, mesh).ok();
    }
}

/// The sea around the land, and strips of water over all places that are low by nature.
fn water(terrain: &Terrain) -> Mesh {
    const FAR: f32 = 30_000.0;
    let size = (terrain.steps * STEP) as f32;
    let mut quads = vec![
        (vec2(-FAR, -FAR), vec2(FAR, 0.0)),
        (vec2(-FAR, size), vec2(FAR, FAR)),
        (vec2(-FAR, 0.0), vec2(0.0, size)),
        (vec2(size, 0.0), vec2(FAR, size)),
    ];
    for y in 0..terrain.steps {
        let wet =
            |x: i32| (0..4).any(|i| terrain.is_wet(x + i % 2, y + i / 2)) && x < terrain.steps;
        let mut from = None;
        for x in 0..=terrain.steps {
            match (from, wet(x)) {
                (None, true) => from = Some(x),
                (Some(start), false) => {
                    let place = |x: i32, y: i32| IVec2::new(x, y).as_vec2() * STEP as f32;
                    quads.push((place(start, y), place(x, y + 1)));
                    from = None;
                }
                _ => {}
            }
        }
    }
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

fn piece(terrain: &Terrain, roads: &[Road], x0: i32, y0: i32) -> Mesh {
    let side = PIECE + 1;
    let mut positions = Vec::with_capacity((side * side) as usize);
    let mut normals = Vec::with_capacity((side * side) as usize);
    let lo = ivec2(x0, y0).as_vec2() * STEP as f32 - FAR;
    let hi = ivec2(x0 + PIECE, y0 + PIECE).as_vec2() * STEP as f32 + FAR;
    let near: Vec<&Road> = roads
        .iter()
        .filter(|r| r.a.min(r.b).cmplt(hi).all() && r.a.max(r.b).cmpgt(lo).all())
        .collect();
    // The first number tells how deep somebody has dug here, the second how far it is to the next road.
    let mut dug = Vec::with_capacity((side * side) as usize);
    for y in y0..=y0 + PIECE {
        for x in x0..=x0 + PIECE {
            positions.push([(x * STEP) as f32, terrain.at_step(x, y), (y * STEP) as f32]);
            let slope = vec3(
                terrain.at_step(x - 1, y) - terrain.at_step(x + 1, y),
                2.0 * STEP as f32,
                terrain.at_step(x, y - 1) - terrain.at_step(x, y + 1),
            );
            normals.push(slope.normalize().to_array());
            let p = ivec2(x, y).as_vec2() * STEP as f32;
            let road = near.iter().map(|r| r.distance(p)).fold(FAR, f32::min);
            dug.push([terrain.dug(x, y), road]);
        }
    }
    let mut indices = Vec::with_capacity((PIECE * PIECE * 6) as usize);
    for y in 0..PIECE {
        for x in 0..PIECE {
            let a = (y * side + x) as u32;
            let (b, c, d) = (a + 1, a + side as u32, a + side as u32 + 1);
            indices.extend([a, c, b, b, c, d]);
        }
    }
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, dug)
    .with_inserted_indices(Indices::U32(indices))
}

/// Pictures of the same size as layers of one texture, with all smaller sizes.
fn textures(names: &[&str]) -> Image {
    let linear: Vec<f32> = (0..256)
        .map(|i| Color::srgb_u8(i as u8, 0, 0).to_linear().red)
        .collect();
    let mut data = Vec::new();
    let mut side = 0;
    for name in names {
        let path = format!("{FOLDER}/textures/{name}.jpg");
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{path}: {e}; tools/import_assets.sh copies the textures"));
        let image = Image::from_buffer(
            &bytes,
            ImageType::Extension("jpg"),
            CompressedImageFormats::NONE,
            true,
            ImageSampler::Default,
            RenderAssetUsages::default(),
        )
        .expect("a picture");
        side = image.width() as usize;
        let mut level = image.data.expect("texels");
        let mut size = side;
        loop {
            data.extend_from_slice(&level);
            if size == 1 {
                break;
            }
            let half = size / 2;
            let mut next = Vec::with_capacity(half * half * 4);
            for y in 0..half {
                for x in 0..half {
                    for c in 0..3 {
                        let at = |dx: usize, dy: usize| {
                            linear[level[((y * 2 + dy) * size + x * 2 + dx) * 4 + c] as usize]
                        };
                        let sum = (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25;
                        let shown = Color::linear_rgb(sum, 0.0, 0.0).to_srgba().red;
                        next.push((shown * 255.0 + 0.5) as u8);
                    }
                    next.push(255);
                }
            }
            (level, size) = (next, half);
        }
    }
    let mut image = Image::new_uninit(
        Extent3d {
            width: side as u32,
            height: side as u32,
            depth_or_array_layers: names.len() as u32,
        },
        TextureDimension::D2,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = side.ilog2() + 1;
    image.data = Some(data);
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    });
    image
}

/// Entities that show buildings, and what they are made of.
#[derive(Resource, Default)]
pub struct Shown {
    entities: HashMap<Entity, Entity>,
    meshes: HashMap<(BuildingKind, u8), (Handle<Mesh>, f32)>,
    /// Buildings under construction, how high they are, and their height on the ground when done.
    rising: HashMap<Entity, (f32, f32)>,
    material: Handle<VeiledMaterial>,
}

impl Shown {
    /// Removes the pictures of all buildings; their shapes are kept for the next match.
    pub fn clear(&mut self, commands: &mut Commands) {
        for (_, entity) in self.entities.drain() {
            commands.entity(entity).despawn();
        }
        self.rising.clear();
    }
}

impl Shown {
    /// What shows this building.
    pub fn entity(&self, building: Entity) -> Option<Entity> {
        self.entities.get(&building).copied()
    }

    pub fn material(&self) -> Handle<VeiledMaterial> {
        self.material.clone()
    }
}

fn building_model(kind: BuildingKind) -> &'static str {
    use BuildingKind::*;
    match kind {
        // The C# version has no headquarters.
        Headquarters => "SpecialFactory",
        Barracks => "Barracks",
        VehicleFactory => "VehicleFactory",
        Bunker => "Bunker",
        Storage => "Storage",
        SteelMill => "SteelMill",
        Refinery => "Refinery",
        ChipFactory => "SemiconductorFactory",
        Fundraising => "FundraisingCenter",
        Enlistment => "HrOffice",
        ResearchLab => "ResearchLab",
        AerialFactory => "AirFactory",
        SpecialFactory => "SpecialFactory",
        Shipyard => "Shipyard",
        Runway => "Runway",
        Parking => "ParkingSpot",
        Hangar => "Hangar",
        AntiAir => "SamSite",
        SentryGun => "SentryGun",
        Radar => "Radar",
        TradeDepot => "TradeDepot",
        MissileSilo => "MissileSilo",
        OilRig => "OilRig",
        Sonar => "Sonar",
        Jammer => "Jammer",
        Sandbags => "WallSandbag",
        ConcreteWall => "WallConcrete",
        BoomBarrier => "WallBoomBarrierBase",
        IronGate => "WallIronGateFrame",
        LaunchPad => "SpaceLaunchFacility",
    }
}

pub fn building_mesh(kind: BuildingKind, owner: u8) -> Mesh {
    building_mesh_of(building_model(kind), owner)
}

pub fn building_mesh_of(name: &str, owner: u8) -> Mesh {
    let model = Model::load(name);
    let (positions, normals): (Vec<Vec3>, Vec<Vec3>) = model.frames[0].iter().copied().unzip();
    let color = COLORS[owner as usize];
    let colors: Vec<[f32; 4]> = model
        .paint
        .iter()
        .map(|p| if p.team { color } else { p.color }.extend(1.0).to_array())
        .collect();
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, colors)
    .with_inserted_indices(Indices::U32(model.indices))
}

/// Share of the goods for a building that have been brought.
pub fn progress(b: &Building) -> f32 {
    let all: i32 = b.kind.def().cost.goods.iter().sum();
    if b.done {
        1.0
    } else {
        b.stock.iter().sum::<i32>() as f32 / all.max(1) as f32
    }
}

/// Lets buildings grow out of the ground as goods arrive.
pub fn rise(
    time: Res<Time>,
    battle: Res<Battle>,
    mut shown: ResMut<Shown>,
    mut places: Query<&mut Transform>,
) {
    let shown = &mut *shown;
    if shown.rising.is_empty() {
        return;
    }
    for (id, b, _) in &battle.snapshot.buildings {
        let Some((up, low)) = shown.rising.get_mut(id) else {
            continue;
        };
        let goal = progress(b);
        *up = (*up + time.delta_secs() * 0.25).min(goal);
        let height = shown.meshes[&(b.kind, b.owner)].1;
        if let Ok(mut place) = places.get_mut(shown.entities[id]) {
            // A little shows from the beginning, so that one sees the site.
            place.translation.y = *low - height * 0.93 * (1.0 - *up);
        }
        if *up >= 1.0 {
            shown.rising.remove(id);
        }
    }
}

/// Quarter turns that let the slipway of a shipyard, which is on its -z side, point to the water.
fn slipway(state: &Snapshot, yard: &Building) -> f32 {
    use std::f32::consts::{FRAC_PI_2, PI};
    let sea = state.sea.as_deref();
    let way = sea.and_then(|sea| water_beside(sea, yard.kind, yard.at));
    match way.unwrap_or(Vec2::Y) {
        w if w.y.abs() >= w.x.abs() => {
            if w.y > 0.0 {
                PI
            } else {
                0.0
            }
        }
        w => -FRAC_PI_2 * w.x.signum(),
    }
}

/// Puts up and removes buildings as the simulation says.
pub fn buildings(
    mut commands: Commands,
    battle: Res<Battle>,
    mut shown: ResMut<Shown>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<VeiledMaterial>>,
    veil: Res<Veil>,
) {
    let shown = &mut *shown;
    let friends = battle.snapshot.relations.friends[PLAYER as usize];
    let list: Vec<_> = battle
        .snapshot
        .buildings
        .iter()
        .filter(|(_, b, _)| b.noticed & friends != 0)
        .collect();
    if shown.entities.len() == list.len() && list.iter().all(|b| shown.entities.contains_key(&b.0))
    {
        return;
    }
    if shown.material == Handle::default() {
        shown.material = materials.add(VeiledMaterial {
            base: StandardMaterial {
                perceptual_roughness: 0.85,
                ..default()
            },
            extension: VeilExtension {
                veil: veil.buffer.clone(),
            },
        });
    }
    let rising = &mut shown.rising;
    shown.entities.retain(|id, entity| {
        let stands = list.iter().any(|b| b.0 == *id);
        if !stands {
            rising.remove(id);
            commands.entity(*entity).despawn();
        }
        stands
    });
    for (id, building, _) in list {
        shown.entities.entry(*id).or_insert_with(|| {
            let (kind, owner) = (building.kind, building.owner);
            let mesh = shown.meshes.entry((kind, owner)).or_insert_with(|| {
                let mesh = building_mesh(kind, owner);
                let top = mesh
                    .attribute(Mesh::ATTRIBUTE_POSITION)
                    .and_then(|p| p.as_float3())
                    .map_or(0.0, |p| p.iter().fold(0.0, |top, p| p[1].max(top)));
                (meshes.add(mesh), top)
            });
            // It stands on the lowest corner, so that no side hangs in the air.
            let corners = building.frame().corners();
            let low = corners
                .map(|c| battle.terrain.height(c))
                .into_iter()
                .fold(f32::MAX, f32::min);
            let low = match kind.def().site {
                Site::Land => low,
                // On the shore it stands above the water, wherever its corners are.
                Site::Coast => low.max(0.6),
                Site::Water => 0.0,
            };
            let angle = if kind == BuildingKind::Shipyard {
                slipway(&battle.snapshot, building)
            } else {
                -building.angle
            };
            if !building.done {
                shown.rising.insert(*id, (0.0, low));
            }
            commands
                .spawn((
                    Mesh3d(mesh.0.clone()),
                    MeshMaterial3d(shown.material.clone()),
                    // `airfield::pave` paints runways.
                    if kind == BuildingKind::Runway {
                        Visibility::Hidden
                    } else {
                        Visibility::Inherited
                    },
                    Transform::from_translation(building.at.extend(low).xzy())
                        .with_rotation(Quat::from_rotation_y(angle)),
                ))
                .id()
        });
    }
}
