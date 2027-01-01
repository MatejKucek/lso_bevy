//! What stands on the land and comes from a model: buildings with their doors and gates, trenches, houses and trees near
//! the camera. All of it is drawn by `Mass` like the units.

use super::colors;
use super::mass::{Builder, Copy, Lists, Mass, Pictures, Tint, Way};
use super::models::{self, Model, folder};
use super::units::Eye;
use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::math::vec3;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::ComputeTaskPool;

/// Levels of a model that stands.
pub const LEVELS: usize = 3;

/// Drawn where its entity is, or with the entity it is a child of.
#[derive(Component, Clone, Copy)]
pub struct Thing {
    pub model: usize,
    pub owner: u8,
}

/// Some model: its numbers in `Mass`, and how large it is.
pub struct Shape {
    levels: [usize; LEVELS],
    pub lo: Vec3,
    pub hi: Vec3,
    /// Trees have so few triangles left at the second level that they need more pixels for the first.
    leaves: bool,
}

/// All models of things, by name.
#[derive(Resource)]
pub struct Catalog {
    names: HashMap<&'static str, usize>,
    pub shapes: Vec<Shape>,
    /// The coarsest levels of the firs and then of the other trees, and the colours of their leaves.
    pub cards: Vec<Model>,
    pub foliage: Handle<Image>,
}

impl Catalog {
    pub fn number(&self, name: &str) -> usize {
        *self
            .names
            .get(name)
            .unwrap_or_else(|| panic!("no model {name}"))
    }

    pub fn shape(&self, name: &str) -> &Shape {
        &self.shapes[self.number(name)]
    }
}

pub const HOUSES: [&str; 7] = [
    "Rowhouse",
    "RowhouseB",
    "Apartment",
    "ApartmentB",
    "ApartmentT",
    "Tower",
    "Rubble",
];
pub const FIRS: [&str; 4] = ["Spruce0", "Pine0", "Spruce1", "Pine1"];
pub const LEAFY: [&str; 4] = ["Birch0", "Oak0", "Birch1", "Oak1"];

const BUILDINGS: [&str; 34] = [
    "SpecialFactory",
    "Barracks",
    "VehicleFactory",
    "Bunker",
    "Storage",
    "SteelMill",
    "Refinery",
    "SemiconductorFactory",
    "FundraisingCenter",
    "HrOffice",
    "ResearchLab",
    "AirFactory",
    "AirFactoryDoorFront",
    "AirFactoryDoorBack",
    "Shipyard",
    "Runway",
    "ParkingSpot",
    "Hangar",
    "SamSite",
    "SentryGun",
    "Radar",
    "TradeDepot",
    "MissileSilo",
    "OilRig",
    "Sonar",
    "Jammer",
    "WallSandbag",
    "WallConcrete",
    "WallBoomBarrierBase",
    "WallBoomBarrierArm",
    "WallIronGateFrame",
    "WallIronGateLeaf",
    "SpaceLaunchFacility",
    "TrenchRun",
];
/// Half the side of the square on which an oil rig stands. Its model is larger, and not around its middle.
const RIG: f32 = 12.0;

/// The model and its two coarser levels: files if there are any, otherwise made here.
pub fn files(name: &str, load: impl Fn(&str) -> Model) -> [Model; LEVELS] {
    let fine = load(name);
    let level = |n: u32| {
        let name = format!("{name}_lod{n}");
        models::exists(&name).then(|| load(&name))
    };
    let size = fine.size();
    let made = |parts: f32, or: &Model| {
        if fine.texture.is_some() {
            or.clone()
        } else {
            fine.coarser(size / parts)
        }
    };
    let middle = level(1).unwrap_or_else(|| made(26.0, &fine));
    let low = level(2).unwrap_or_else(|| made(12.0, &middle));
    [fine, middle, low]
}

fn load(name: &str) -> [Model; LEVELS] {
    let mut levels = files(name, Model::load);
    if name == "OilRig" {
        let (half, middle) = levels[0].extent();
        let by = RIG / half.x.max(half.z);
        for level in &mut levels {
            level.fit(by, vec3(-middle.x, 0.0, -middle.z));
        }
    }
    levels
}

/// Models of all things, in the order in which `add` takes them.
pub fn load_all() -> Vec<(&'static str, [Model; LEVELS])> {
    let names = BUILDINGS.into_iter().chain(HOUSES).chain(FIRS).chain(LEAFY);
    ComputeTaskPool::get().scope(|scope| {
        for name in names {
            scope.spawn(async move { (name, load(name)) });
        }
    })
}

pub fn add(
    builder: &mut Builder,
    made: &[(&'static str, [Model; LEVELS])],
    pictures: &Pictures,
) -> Catalog {
    let mut names = HashMap::default();
    let shapes = made.iter().enumerate().map(|(i, (name, levels))| {
        names.insert(*name, i);
        let (half, middle) = levels[0].extent();
        let way = if HOUSES.contains(name) {
            Way::Stretched
        } else {
            Way::Veiled
        };
        Shape {
            levels: std::array::from_fn(|l| builder.add(&levels[l], true, way)),
            lo: middle - half,
            hi: middle + half,
            leaves: levels[0].cutout,
        }
    });
    let shapes = shapes.collect();
    let trees = &made[made.len() - FIRS.len() - LEAFY.len()..];
    let cards: Vec<Model> = trees.iter().map(|t| t.1[LEVELS - 1].clone()).collect();
    let foliage = cards[0]
        .texture
        .as_ref()
        .map(|set| pictures[set][0].clone());
    Catalog {
        names,
        shapes,
        cards,
        foliage: foliage.unwrap_or_default(),
    }
}

/// Loads both pictures of each set of textures.
pub fn pictures<'a>(
    models: impl Iterator<Item = &'a Model>,
    images: &mut Assets<Image>,
) -> Pictures {
    let mut sets: Vec<&str> = models.filter_map(|m| m.texture.as_deref()).collect();
    sets.sort_unstable();
    sets.dedup();
    let made = ComputeTaskPool::get().scope(|scope| {
        for set in sets {
            scope.spawn(async move {
                let color = picture(&format!("{set}_c"), true);
                (set.to_owned(), [color, picture(&format!("{set}_n"), false)])
            });
        }
    });
    made.into_iter()
        .map(|(set, pair)| (set, pair.map(|image| images.add(image))))
        .collect()
}

/// A picture packed as DXT5 with all its smaller sizes, as `projects/blender` of the C# version writes them. There is no
/// other kind, so this need not be a whole reader of DDS files.
fn picture(name: &str, shown: bool) -> Image {
    const HEAD: usize = 128;
    let path = format!("{}/textures/models/{name}.dds", folder());
    let mut data = std::fs::read(&path)
        .unwrap_or_else(|e| panic!("{path}: {e}; tools/import_assets.sh copies the textures"));
    assert!(
        data.len() > HEAD && &data[..4] == b"DDS " && &data[84..88] == b"DXT5",
        "{path} is not packed as DXT5"
    );
    let number = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().expect("four bytes"));
    let (height, width, levels) = (number(12), number(16), number(28).max(1));
    let blocks = |side: u32, level: u32| ((side >> level).max(1) as usize).div_ceil(4);
    let bytes: usize = (0..levels)
        .map(|l| blocks(width, l) * blocks(height, l) * 16)
        .sum();
    assert_eq!(data.len(), HEAD + bytes, "{path} has another length");
    data.drain(..HEAD);
    let format = if shown {
        TextureFormat::Bc3RgbaUnormSrgb
    } else {
        TextureFormat::Bc3RgbaUnorm
    };
    let mut image = Image::new_uninit(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.mip_level_count = levels;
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

/// One thing of a group, which never moves.
pub struct Placed {
    pub model: usize,
    pub copy: Copy,
    pub middle: Vec3,
    pub radius: f32,
}

/// Things close together, so that what is behind the camera is left out at once.
pub struct Group {
    middle: Vec3,
    radius: f32,
    list: Vec<Placed>,
}

impl Group {
    pub fn new(list: Vec<Placed>) -> Self {
        let lo = list
            .iter()
            .fold(Vec3::MAX, |m, p| m.min(p.middle - p.radius));
        let hi = list
            .iter()
            .fold(Vec3::MIN, |m, p| m.max(p.middle + p.radius));
        Self {
            middle: (lo + hi) * 0.5,
            radius: lo.distance(hi) * 0.5,
            list,
        }
    }
}

/// Who has put a group there, and which of his it is.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    House(IVec2),
    Tree(IVec2),
    Trench(u32),
}

/// All groups that there are now, and while rays are followed the trees that are not drawn one by one.
#[derive(Resource, Default)]
pub struct Scenery(pub HashMap<Place, Group>, pub HashMap<IVec2, Group>);

/// The level of something with a radius of this many pixels.
fn level(shape: &Shape, pixels: f32) -> usize {
    let from = if shape.leaves {
        [110.0, 38.0]
    } else {
        [60.0, 20.0]
    };
    from.iter().position(|p| pixels > *p).unwrap_or(2)
}

impl Group {
    pub fn show(&self, catalog: &Catalog, eye: &Eye, lists: &mut Lists) {
        if eye.pixels(self.middle, self.radius).is_none() {
            return;
        }
        for thing in &self.list {
            let Some(pixels) = eye.pixels(thing.middle, thing.radius) else {
                continue;
            };
            if pixels > 0.7 {
                let shape = &catalog.shapes[thing.model];
                lists[shape.levels[level(shape, pixels)]].push(thing.copy);
            }
        }
    }
}

/// Trees that are drawn many at once, each for itself, so that rays hit them: by model.
pub fn unseen(
    scenery: &Scenery,
    catalog: &Catalog,
    eye: &Eye,
    mass: &Mass,
) -> Vec<(usize, Vec<Copy>)> {
    if scenery.1.is_empty() {
        return Vec::new();
    }
    let groups: Vec<&Group> = scenery.1.values().collect();
    let found = ComputeTaskPool::get().scope(|scope| {
        for chunk in groups.chunks(12) {
            scope.spawn(async move {
                let mut lists = mass.lists();
                for group in chunk {
                    if eye.pixels(group.middle, group.radius).is_none() {
                        continue;
                    }
                    for tree in &group.list {
                        if eye.pixels(tree.middle, tree.radius).is_some() {
                            let model = catalog.shapes[tree.model].levels[LEVELS - 1];
                            lists[model].push(tree.copy);
                        }
                    }
                }
                lists
            });
        }
    });
    let all = found
        .into_iter()
        .flat_map(|lists| lists.into_copies().into_iter().enumerate());
    all.filter(|(_, list)| !list.is_empty()).collect()
}

/// Shows a thing that may move: a building that rises or falls, a door, a leaf of a gate.
pub fn show(thing: &Thing, place: &Transform, catalog: &Catalog, eye: &Eye, lists: &mut Lists) {
    let shape = &catalog.shapes[thing.model];
    let middle = place.transform_point((shape.lo + shape.hi) * 0.5);
    let radius = shape.lo.distance(shape.hi) * 0.5;
    if let Some(pixels) = eye.pixels(middle, radius) {
        let tint = Tint::new(colors::of(thing.owner as usize), 0.0);
        let mut copy = standing(place, tint);
        // Heaps of rubble are as large as what has fallen.
        if place.scale != Vec3::ONE {
            copy = copy.sized(place.scale);
        }
        lists[shape.levels[level(shape, pixels)]].push(copy);
    }
}

/// A copy that is turned like this. Its upper side has to be up, if only a little.
fn standing(place: &Transform, tint: Tint) -> Copy {
    let (x, y) = (place.rotation * Vec3::X, place.rotation * Vec3::Y);
    let ahead = x - y * (x.y / y.y.max(0.01));
    Copy::new(place.translation, ahead.z.atan2(ahead.x), 1.0, tint).leaning(y)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_leaning_thing_keeps_its_turn() {
        for (turn, lean) in [(0.0, 0.0), (1.2, 0.13), (-2.5, 1.4), (3.0, -1.4)] {
            let axis = vec3(1.0, 0.0, 0.0);
            let rotation = Quat::from_rotation_y(turn) * Quat::from_axis_angle(axis, lean);
            let place = Transform::from_rotation(rotation);
            let copy = standing(&place, Tint::BURNT);
            // As in `mass.wesl`.
            let (up, ahead) = (
                rotation * Vec3::Y,
                vec3(copy.yaw.cos(), 0.0, copy.yaw.sin()),
            );
            let x = (ahead - up * ahead.dot(up)).normalize();
            assert!(x.distance(rotation * Vec3::X) < 1e-3, "{turn} {lean}: {x}");
        }
    }

    #[test]
    fn all_models_and_their_textures_are_there() {
        let mut sets = Vec::new();
        for name in BUILDINGS.into_iter().chain(HOUSES).chain(FIRS).chain(LEAFY) {
            let levels = load(name);
            assert!(levels[2].indices.len() <= levels[0].indices.len(), "{name}");
            sets.extend(levels.into_iter().filter_map(|m| m.texture));
        }
        sets.sort_unstable();
        sets.dedup();
        assert!(sets.len() > 10, "{sets:?}");
        for set in sets {
            let image = picture(&format!("{set}_c"), true);
            assert!(image.texture_descriptor.mip_level_count > 8);
            picture(&format!("{set}_n"), false);
        }
    }
}
