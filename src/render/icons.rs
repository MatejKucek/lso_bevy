//! Signs in the place of units and buildings too far away to be seen (`Render/Strategic`): the colour is the
//! owner's, the plate says land, air or sea, the picture says what it is. Many alike in one place become a pile
//! with a number. They are drawn by a second camera over the finished picture, so that light and haze do not
//! change them.

use super::models::folder;
use super::signs;
use super::upload::Uploads;
use crate::sim::buildings::BuildingKind;
use crate::sim::orbital::SatKind;
use crate::sim::units::{Chassis, Class, Domain, UnitKind};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageSamplerDescriptor, ImageType};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor,
    TextureViewDimension,
};
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d};
use bytemuck::{Pod, Zeroable};

/// Squares in one mesh, and most of them in a picture.
const CHUNK: usize = 4096;
const MOST: usize = CHUNK * 32;
/// Texels along the side of a glyph.
const SIDE: usize = 64;
/// From so many metres per pixel on, alike units are piled up.
const PILE_FROM: f32 = 1.0;
/// Side of the place that makes one pile, in pixels, and the fewest units in it.
const PILE_PIXELS: f32 = 40.0;
const PILE: usize = 4;

pub const UNIT_PIXELS: f32 = 36.0;
pub const BUILDING_PIXELS: f32 = 50.0;

pub mod flag {
    pub const PICKED: u32 = 1;
    pub const FIRES: u32 = 2;
    pub const BLIP: u32 = 4;
    pub const UNFINISHED: u32 = 8;
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    Disc,
    Diamond,
    Shield,
    Square,
    Bar,
    /// A small one over a unit (`signs.rs`).
    Badge,
}

/// The layout is that of `icons.wesl`.
#[derive(Clone, Copy, Pod, Zeroable, Default)]
#[repr(C)]
pub struct Icon {
    /// In pixels from the upper left corner.
    pub at: Vec2,
    pub size: f32,
    look: u32,
    color: u32,
    count: u32,
}

impl Icon {
    pub fn new(at: Vec2, size: f32, glyph: u8, shape: Shape, color: Vec3, flags: u32) -> Self {
        let part = |v: f32| (v.clamp(0.0, 1.0).sqrt() * 255.0 + 0.5) as u32;
        Self {
            at,
            size,
            look: u32::from(glyph) | (shape as u32) << 8 | flags << 12,
            color: part(color.x) | part(color.y) << 8 | part(color.z) << 16,
            count: 1,
        }
    }

    /// A bar `wide` pixels long of which this share is full.
    pub fn bar(at: Vec2, wide: f32, share: f32) -> Self {
        let mut bar = Self::new(at.floor() + 0.5, wide, 0, Shape::Bar, Vec3::ZERO, 0);
        bar.look |= ((share.clamp(0.0, 1.0) * 255.0) as u32) << 24;
        bar
    }

    /// A small picture, with a number to the right of it unless that is 0.
    pub fn badge(glyph: u8, color: Vec3, number: u32) -> Self {
        let digits = number.checked_ilog10().map_or(0, |d| d + 1);
        let wide = 17.0
            + if digits > 0 {
                digits as f32 * 8.0 + 2.0
            } else {
                0.0
            };
        let mut badge = Self::new(Vec2::ZERO, wide, glyph, Shape::Badge, color, 0);
        badge.count = number;
        badge
    }
}

/// Number of the picture in `icons/units.png` and the plate for each kind of unit.
pub fn sign(kind: UnitKind) -> (u8, Shape) {
    let def = kind.def();
    let glyph = match def.chassis {
        Chassis::Worker => 0,
        Chassis::Truck => 12,
        Chassis::Drone | Chassis::CargoDrone => 5,
        Chassis::LoiterDrone => 17,
        Chassis::GlideDrone => 18,
        _ => match def.class {
            Class::LightVehicle => 2,
            Class::MediumVehicle => 3,
            Class::HeavyVehicle => 4,
            Class::Vtol => 6,
            Class::LightPlane => 15,
            Class::HeavyPlane => 8,
            Class::LightJet | Class::FighterJet => 7,
            Class::Bomber => 13,
            Class::Boat | Class::DroneShip => 10,
            Class::Corvette | Class::Destroyer | Class::Cruiser => 11,
            Class::Carrier => 14,
            Class::LightSub | Class::MediumSub | Class::HeavySub => 16,
            Class::Human => 1,
        },
    };
    let shape = match def.domain {
        Domain::Land => Shape::Disc,
        Domain::Air => Shape::Diamond,
        Domain::Water | Domain::Deep => Shape::Shield,
    };
    (glyph, shape)
}

/// Number of the picture of a building; they come after the 20 of `units.png`.
pub fn building_sign(kind: BuildingKind) -> u8 {
    use BuildingKind::*;
    20 + match kind {
        Enlistment => 0,
        Refinery | OilRig => 1,
        SteelMill => 2,
        ChipFactory => 3,
        Fundraising => 4,
        ResearchLab | Radar | Sonar | Jammer => 5,
        Storage | TradeDepot => 6,
        Barracks => 7,
        VehicleFactory => 8,
        AerialFactory => 9,
        SpecialFactory | Headquarters => 10,
        Shipyard => 11,
        Runway => 12,
        Parking => 13,
        Hangar => 14,
        Bunker | Sandbags | ConcreteWall | BoomBarrier | IronGate => 15,
        AntiAir | MissileSilo | LaunchPad => 16,
        SentryGun => 17,
    }
}

/// Number of the picture of a satellite; those are painted here and come last.
pub fn satellite_sign(kind: SatKind) -> u8 {
    38 + kind as u8
}

/// Number of the picture of a rocket, which comes after those of the satellites.
pub const ROCKET_SIGN: u8 = 42;

/// A rocket with a round nose, two fins and its fire.
fn rocket(x: f32, y: f32) -> bool {
    let x = x.abs();
    let nose = vec2(x / 0.22, ((y + 0.32) / 0.55).min(0.0)).length() < 1.0 && y < 0.32;
    let fin = (0.05..0.46).contains(&y) && x > 0.27 && x < 0.27 + (y - 0.05) * 0.8;
    let fire = (0.40..0.86).contains(&y) && x < 0.17 * (0.86 - y) / 0.46;
    nose || fin || fire
}

/// Two solar panels with a body between them, and below it what it is for. From -1 to 1 in both directions.
fn satellite(kind: usize, x: f32, y: f32) -> bool {
    let (x, down) = (x.abs(), y + 0.25);
    let panel = (0.24..0.85).contains(&x) && down.abs() < 0.2 && (x - 0.54).abs() > 0.03;
    let body = x < 0.15 && down.abs() < 0.27 || x < 0.3 && down.abs() < 0.04;
    let low = y - 0.42;
    let use_ = match kind {
        // An eye, a beam, two warheads, a cross to aim with.
        0 => (vec2(x, low).length() - 0.22).abs() < 0.07 || vec2(x, low).length() < 0.07,
        1 => x < 0.05 && low.abs() < 0.38 || x < 0.24 && (low - 0.34).abs() < 0.05,
        2 => (x - 0.2).abs() < 0.09 && low.abs() < 0.24 - (x - 0.2).abs(),
        _ => x.min(low.abs()) < 0.05 && x.max(low.abs()) < 0.36,
    };
    panel || body || use_
}

/// Diameter of the sign for something this many pixels wide that is no longer drawn below `from` pixels: it
/// starts as big as what it replaces and grows while that gets smaller.
pub fn diameter(pixels: f32, from: f32, most: f32) -> f32 {
    from + (1.0 - pixels / from).clamp(0.0, 1.0) * (most - from)
}

struct Pile {
    sum: Vec2,
    count: u32,
    size: f32,
    first: [Icon; PILE - 1],
    flags: u32,
}

/// Signs of the units one task looks at.
#[derive(Default)]
pub struct Heap {
    pub icons: Vec<Icon>,
    piles: HashMap<(i32, i32, u32, u32), Pile>,
}

impl Heap {
    /// Adds the sign of a unit at `place` in the world where a pixel is `scale` metres wide.
    pub fn add(&mut self, icon: Icon, place: Vec2, scale: f32) {
        if scale < PILE_FROM {
            self.icons.push(icon);
            return;
        }
        // Places of a fixed size in the world: piles do not change while the camera moves.
        let side = (scale * PILE_PIXELS).log2().round().exp2();
        let cell = (place / side).floor().as_ivec2();
        let flags = icon.look >> 12 & 255;
        let key = (cell.x, cell.y, icon.color, icon.look & 0xfff);
        let pile = self.piles.entry(key).or_insert_with(|| Pile {
            sum: Vec2::ZERO,
            count: 0,
            size: 0.0,
            first: [Icon::default(); PILE - 1],
            flags: 0,
        });
        if let Some(slot) = pile.first.get_mut(pile.count as usize) {
            *slot = icon;
        }
        pile.sum += icon.at;
        pile.count += 1;
        pile.size = pile.size.max(icon.size);
        pile.flags |= flags;
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone)]
pub struct IconMaterial {
    #[storage(0, read_only)]
    icons: Handle<ShaderBuffer>,
    #[texture(1, dimension = "2d_array")]
    #[sampler(2)]
    glyphs: Handle<Image>,
}

impl Material2d for IconMaterial {
    fn vertex_shader() -> ShaderRef {
        "shaders/icons.wesl".into()
    }

    fn fragment_shader() -> ShaderRef {
        "shaders/icons.wesl".into()
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

#[derive(Resource)]
pub struct Icons {
    buffer: Handle<ShaderBuffer>,
    chunks: Vec<Entity>,
    shown: usize,
    list: Vec<Icon>,
}

pub fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut materials: ResMut<Assets<IconMaterial>>,
) {
    let bytes = (MOST * size_of::<Icon>()) as u64;
    let buffer = buffers.add(ShaderBuffer::with_size(
        bytes,
        RenderAssetUsages::RENDER_WORLD,
    ));
    let material = materials.add(IconMaterial {
        icons: buffer.clone(),
        glyphs: images.add(glyphs()),
    });
    let chunks = (0..MOST / CHUNK)
        .map(|chunk| {
            let mesh = meshes.add(squares(chunk * CHUNK));
            commands
                .spawn((
                    Mesh2d(mesh),
                    MeshMaterial2d(material.clone()),
                    NoFrustumCulling,
                    // Later ones are drawn over earlier ones.
                    Transform::from_xyz(0.0, 0.0, chunk as f32 * 0.1),
                    Visibility::Hidden,
                ))
                .id()
        })
        .collect();
    commands.insert_resource(Icons {
        buffer,
        chunks,
        shown: 0,
        list: Vec::new(),
    });
}

/// A corner's position is its number in the square and the number of the square.
fn squares(from: usize) -> Mesh {
    let number = from..from + CHUNK;
    let corners = number.flat_map(|n| (0..4).map(move |c| [c as f32, n as f32, 0.0]));
    let indices = (0..CHUNK as u32).flat_map(|n| [0, 1, 2, 2, 1, 3].map(|c| n * 4 + c));
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, corners.collect::<Vec<_>>())
    .with_inserted_indices(Indices::U32(indices.collect()))
}

impl Icons {
    /// Shows exactly these signs in the next picture; later ones lie over earlier ones.
    pub fn show(
        &mut self,
        under: &[Icon],
        heaps: Vec<Heap>,
        over: &[Icon],
        uploads: &mut Uploads,
        visibility: &mut Query<&mut Visibility>,
    ) {
        let list = &mut self.list;
        list.clear();
        list.extend_from_slice(under);
        let mut piles: HashMap<(i32, i32, u32, u32), Pile> = HashMap::default();
        for heap in heaps {
            list.extend(heap.icons);
            for (key, pile) in heap.piles {
                match piles.get_mut(&key) {
                    Some(all) => {
                        let room = PILE - 1 - (all.count as usize).min(PILE - 1);
                        for i in 0..room.min(pile.count as usize) {
                            all.first[all.count as usize + i] = pile.first[i];
                        }
                        all.sum += pile.sum;
                        all.count += pile.count;
                        all.size = all.size.max(pile.size);
                        all.flags |= pile.flags;
                    }
                    None => {
                        piles.insert(key, pile);
                    }
                }
            }
        }
        let begin = list.len();
        for pile in piles.values() {
            if (pile.count as usize) < PILE {
                list.extend_from_slice(&pile.first[..pile.count as usize]);
            } else {
                let mut icon = pile.first[0];
                // On whole pixels, or the number would be blurred.
                icon.at = (pile.sum / pile.count as f32).floor() + 0.5;
                icon.size = pile.size;
                icon.look |= pile.flags << 12;
                icon.count = pile.count;
                list.push(icon);
            }
        }
        // What is lower in the picture is nearer. It also keeps the order the same from frame to frame.
        list[begin..].sort_unstable_by(|a, b| {
            let key = |i: &Icon| (i.at.y, i.at.x, i.look, i.color);
            key(a).partial_cmp(&key(b)).unwrap()
        });
        list.extend_from_slice(over);
        list.truncate(MOST);
        let used = list.len().div_ceil(CHUNK);
        list.resize(used * CHUNK, Icon::default());
        for i in used.min(self.shown)..used.max(self.shown) {
            if let Ok(mut visibility) = visibility.get_mut(self.chunks[i]) {
                *visibility = if i < used {
                    Visibility::Visible
                } else {
                    Visibility::Hidden
                };
            }
        }
        self.shown = used;
        if used > 0 {
            uploads.write(&self.buffer, [&list[..]]);
        }
    }
}

/// Adds one layer with all its levels. `light` says how bright a place is, from -1 to 1 in both directions.
fn paint(data: &mut Vec<u8>, light: impl Fn(f32, f32) -> f32) {
    const FINE: usize = 6;
    let mut level: Vec<f32> = (0..SIDE * SIDE)
        .map(|k| {
            let (x, y) = (k % SIDE, k / SIDE);
            let place = |v: usize, s: usize| {
                ((v * FINE + s) as f32 + 0.5) / (SIDE * FINE) as f32 * 2.0 - 1.0
            };
            let mut sum = 0.0;
            for sy in 0..FINE {
                for sx in 0..FINE {
                    sum += light(place(x, sx), place(y, sy));
                }
            }
            let mean = sum / (FINE * FINE) as f32;
            // Full white inside, a fine edge around it.
            ((mean - 0.06).max(0.0) / 0.94).powf(0.45).min(1.0)
        })
        .collect();
    let mut size = SIDE;
    loop {
        data.extend(level.iter().map(|v| (v * 255.0 + 0.5) as u8));
        if size == 1 {
            break;
        }
        let half = size / 2;
        level = (0..half * half)
            .map(|k| {
                let (x, y) = (k % half * 2, k / half * 2);
                let at = |dx: usize, dy: usize| level[(y + dy) * size + x + dx];
                (at(0, 0) + at(1, 0) + at(0, 1) + at(1, 1)) * 0.25
            })
            .collect();
        size = half;
    }
}

/// All pictures as layers of one texture: white on nothing, with smaller and smaller levels.
fn glyphs() -> Image {
    let mut data = Vec::new();
    // The pictures are white on a black disc; only what is inside the disc counts.
    for (name, columns, rows, half) in [("units", 4, 5, 0.43), ("buildings", 6, 3, 0.36)] {
        let path = format!("{}/icons/{name}.png", folder());
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("{path}: {e}; tools/import_assets.sh copies the pictures"));
        let image = Image::from_buffer(
            &bytes,
            ImageType::Extension("png"),
            CompressedImageFormats::NONE,
            false,
            ImageSampler::Default,
            RenderAssetUsages::default(),
        )
        .expect("a picture");
        let (width, height) = (image.width() as usize, image.height() as usize);
        let texels = image.data.expect("texels");
        let tile = vec2(width as f32 / columns as f32, height as f32 / rows as f32);
        for i in 0..columns * rows {
            let middle = (vec2((i % columns) as f32, (i / columns) as f32) + 0.5) * tile;
            let reach = tile.min_element() * half;
            let light = |x: f32, y: f32| {
                if vec2(x, y).length() > 1.0 {
                    return 0.0;
                }
                let p = middle + vec2(x, y) * reach;
                let at = (p.y as usize).min(height - 1) * width + (p.x as usize).min(width - 1);
                let t = &texels[at * 4..at * 4 + 4];
                let sum = f32::from(t[0]) + f32::from(t[1]) + f32::from(t[2]);
                sum / 765.0 * f32::from(t[3]) / 255.0
            };
            paint(&mut data, light);
        }
    }
    for kind in 0..4 {
        paint(&mut data, |x, y| f32::from(u8::from(satellite(kind, x, y))));
    }
    paint(&mut data, |x, y| f32::from(u8::from(rocket(x, y))));
    for picture in 0..signs::PICTURES {
        paint(&mut data, |x, y| {
            f32::from(u8::from(signs::ink(picture, vec2(x, y))))
        });
    }
    let size = Extent3d {
        width: SIDE as u32,
        height: SIDE as u32,
        depth_or_array_layers: u32::from(signs::FIRST + signs::PICTURES),
    };
    let mut image = Image::new_uninit(
        size,
        TextureDimension::D2,
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = SIDE.ilog2() + 1;
    image.data = Some(data);
    image.texture_view_descriptor = Some(TextureViewDescriptor {
        dimension: Some(TextureViewDimension::D2Array),
        ..default()
    });
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor::linear());
    image
}

use bevy::math::vec2;
