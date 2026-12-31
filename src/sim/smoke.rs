//! Clouds of smoke, through which nobody sees, aims or keeps a missile on its target. Ports `SmokeFields.cs`.

use super::units::TICKS;
use crate::nav::Nav;
use bevy::math::Vec2;
use bevy::prelude::*;

#[derive(Clone, Copy, serde::Serialize)]
pub struct Cloud {
    pub at: Vec2,
    pub radius: f32,
    /// Ticks when it came up and when it is gone.
    pub since: u32,
    pub until: u32,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Smoke {
    pub clouds: Vec<Cloud>,
}

/// Radius and seconds of a smoke shell, and of the dischargers of a vehicle.
pub const SHELL: (f32, f32) = (95.0, 20.0);
pub const DISCHARGER: (f32, f32) = (70.0, 12.0);
/// Clouds on the whole map. Whoever aims asks for all of them.
const MOST: usize = 128;

impl Smoke {
    pub fn add(&mut self, at: Vec2, (radius, seconds): (f32, f32), tick: u32) {
        let cloud = Cloud {
            at,
            radius,
            since: tick,
            until: tick + (seconds * TICKS) as u32,
        };
        if self.clouds.len() < MOST {
            self.clouds.push(cloud);
        } else if let Some(oldest) = self.clouds.iter_mut().min_by_key(|c| c.until) {
            *oldest = cloud;
        }
    }

    /// Any cloud lies between the two places, or over one of them.
    pub fn blocks(&self, a: Vec2, b: Vec2) -> bool {
        self.clouds.iter().any(|c| {
            let way = b - a;
            let share = ((c.at - a).dot(way) / way.length_squared().max(1e-6)).clamp(0.0, 1.0);
            c.at.distance_squared(a + way * share) < c.radius * c.radius
        })
    }
}

/// Old smoke disperses.
pub fn disperse(nav: Res<Nav>, mut smoke: ResMut<Smoke>) {
    if !smoke.clouds.is_empty() {
        smoke.clouds.retain(|c| c.until > nav.tick);
    }
}
