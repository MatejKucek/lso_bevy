//! Light that fire throws on what is around it. Every burning puff of a frame gives some; those close together
//! become one lamp, and the strongest lamps shine on land, water and units through Bevy's lights and on smoke
//! through `puff.wesl`.

use super::puffs::{Lamp, Puff, Puffs};
use super::units::Eye;
use crate::game::Stage;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::f32::consts::PI;

/// Lamps at the same time, as many as in `puff.wesl`.
pub const LAMPS: usize = 32;
/// Candela per square metre of what is as bright in the picture as 1, at the exposure of the camera (EV 13.6).
const WHITE: f32 = 14_900.0;
/// How much of a puff's light leaves it. Its picture alone would give a third of that, hardly to be seen in the sun.
const SHARE: f32 = 1.0;
/// Lux that are lost in the light of day; as far as that a lamp reaches.
const FAINT: f32 = 5000.0;
const FARTHEST: f32 = 700.0;
/// Fires in a cube with this side shine as one, and as large ones when they are far away, in shares of the distance.
const CELL: f32 = 9.0;
const COARSE: f32 = 0.03;

/// The lights of Bevy that stand where the fires are.
#[derive(Component)]
pub struct FireLight;

pub fn setup(mut commands: Commands) {
    for _ in 0..LAMPS {
        commands.spawn((
            FireLight,
            PointLight {
                intensity: 0.0,
                shadow_maps_enabled: false,
                ..default()
            },
            Visibility::Hidden,
            DespawnOnExit(Stage::Match),
        ));
    }
}

/// What burns in one place.
#[derive(Default, Clone, Copy)]
struct Heap {
    /// Sum of places, each as often as it is bright.
    at: Vec3,
    /// Brightness times the square of the radius.
    light: Vec3,
    weight: f32,
    size: f32,
}

/// The strongest fires of this frame.
#[derive(Default)]
pub struct Fires {
    heaps: HashMap<IVec3, Heap>,
    order: Vec<(f32, Lamp)>,
    pub lamps: Vec<Lamp>,
}

impl Fires {
    /// Finds them among everything soft that is in the picture.
    pub fn find(&mut self, list: &[Puff], eye: &Eye) {
        self.heaps.clear();
        for puff in list {
            let light = puff.shine() * SHARE * puff.size * puff.size;
            let weight = light.max_element();
            if weight <= 0.0 {
                continue;
            }
            let cell = CELL.max(puff.at.distance(eye.place()) * COARSE);
            // Whole powers of two, or the cells would change all the time while the camera moves.
            let cell = cell.log2().ceil().exp2();
            let heap = self.heaps.entry((puff.at / cell).round().as_ivec3());
            let heap = heap.or_default();
            heap.at += puff.at * weight;
            heap.light += light;
            heap.weight += weight;
            heap.size = heap.size.max(puff.size);
        }
        self.order.clear();
        self.order.extend(self.heaps.values().map(|heap| {
            // Above the ground, or it would only graze it.
            let at = heap.at / heap.weight + Vec3::Y * (heap.size + 1.5);
            let range = (heap.weight * PI * WHITE / FAINT).sqrt().min(FARTHEST);
            let lamp = Lamp::new(at, range, heap.light, heap.size);
            // What counts is how much of the picture it lights.
            (range / eye.place().distance(at).max(1.0), lamp)
        }));
        self.order.retain(|(seen, _)| *seen > 0.004);
        self.order.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        self.lamps.clear();
        let strongest = self.order.iter().take(LAMPS);
        self.lamps.extend(strongest.map(|(_, lamp)| *lamp));
    }
}

/// Puts Bevy's lights where the fires are.
pub fn shine(
    puffs: Res<Puffs>,
    mut lights: Query<(&mut PointLight, &mut Transform, &mut Visibility), With<FireLight>>,
) {
    let mut lamps = puffs.fires.lamps.iter();
    for (mut light, mut place, mut shown) in &mut lights {
        let Some(lamp) = lamps.next() else {
            shown.set_if_neq(Visibility::Hidden);
            continue;
        };
        shown.set_if_neq(Visibility::Visible);
        place.translation = lamp.at;
        let strength = lamp.light.max_element();
        let color = lamp.light / strength;
        light.color = Color::linear_rgb(color.x, color.y, color.z);
        // Candela are brightness times the area one sees; Bevy wants the lumens of all directions together.
        light.intensity = strength * PI * WHITE * 4.0 * PI;
        light.range = lamp.range;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::math::Vec3Swizzles;

    fn fire(at: Vec3, light: f32) -> Puff {
        Puff::new(at, 3.0, Vec3::new(1.0, 0.4, 0.1), 1.0, light, 0.0)
    }

    /// Fires beside each other are one lamp, smoke is none, and there are never more than the shader has room for.
    #[test]
    fn fires_become_few_lamps() {
        let eye = Eye::above(Vec3::Y * 100.0);
        let mut fires = Fires::default();
        let near = [
            fire(Vec3::ZERO, 9.0),
            fire(Vec3::X, 9.0),
            fire(Vec3::X * 2.0, 0.0),
        ];
        fires.find(&near, &eye);
        assert_eq!(fires.lamps.len(), 1);
        let both = fires.lamps[0].light.x;
        assert!((fires.lamps[0].at.x - 0.5).abs() < 0.01);
        fires.find(&near[..1], &eye);
        assert!((both / fires.lamps[0].light.x - 2.0).abs() < 0.01);
        let many: Vec<Puff> = (0..500)
            .map(|i| fire(Vec3::new((i % 25) as f32, 0.0, (i / 25) as f32) * 40.0, 9.0))
            .collect();
        fires.find(&many, &eye);
        assert_eq!(fires.lamps.len(), LAMPS);
        assert!(
            fires
                .lamps
                .iter()
                .all(|lamp| lamp.at.xz().length() < 40.0 * 9.0)
        );
    }
}
