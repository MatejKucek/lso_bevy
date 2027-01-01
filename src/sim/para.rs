//! Men who jump out of aircraft (`ParaDropSystem`, `ParachuteDropSystem`). Who sits in which is up to
//! `transport`.

use super::air::Sky;
use super::transport::{self, Lift, Passenger};
use super::travel::Route;
use super::units::DT;
use super::{Height, Pos, Unit};
use crate::nav::Nav;
use crate::same;
use bevy::ecs::entity::Entities;
use bevy::math::Vec2;
use bevy::prelude::*;

/// One follows the other after so many ticks, while a plane flies at this share of its speed. The first one jumps
/// so early that they come down on either side of the place, but at least so close.
const EVERY: u8 = 2;
pub const SLOWLY: f32 = 0.5;
const NEAR: f32 = 60.0;
/// Metres per second down and aside.
const FALL: f32 = 38.0;
const DRIFT: f32 = 4.0;
/// Nobody jumps from lower.
const LOWEST: f32 = 20.0;

/// An aircraft whose men are to jump.
#[derive(serde::Serialize)]
struct Jump {
    plane: Entity,
    at: Vec2,
    /// Those still aboard, once they have begun; how many have jumped, and ticks until the next one.
    men: Option<Vec<Entity>>,
    jumped: u32,
    wait: u8,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Jumps(Vec<Jump>);

impl Jumps {
    pub fn order(&mut self, plane: Entity, at: Vec2) {
        self.0.push(Jump {
            plane,
            at,
            men: None,
            jumped: 0,
            wait: 0,
        });
    }

    /// Where the men of this aircraft are to jump, and whether they do so already.
    pub fn place(&self, plane: Entity) -> Option<(Vec2, bool)> {
        let jump = self.0.iter().find(|j| j.plane == plane)?;
        Some((jump.at, jump.men.is_some()))
    }

    /// These aircraft have got other orders; whoever has not jumped stays in them.
    pub fn forget(&mut self, planes: &[Entity]) {
        self.0.retain(|j| !planes.contains(&j.plane));
    }
}

/// Lets men jump, takes those who hang on their parachutes down, and sends them on their way.
pub fn drop(
    mut commands: Commands,
    nav: Res<Nav>,
    sky: Res<Sky>,
    entities: &Entities,
    mut jumps: ResMut<Jumps>,
    mut lift: ResMut<Lift>,
    passengers: Query<(Entity, &Passenger)>,
    mut units: Query<(&mut Pos, &mut Height, &mut Route, &Unit)>,
) {
    if sky.falling.is_empty() && jumps.0.is_empty() {
        return;
    }
    let map = &nav.map;
    if let Some((mut at, mut height, mut route, _)) = units.contiguous_iter_mut().unwrap().next() {
        for row in &sky.falling {
            let r = *row as usize;
            let left = height[r].now - FALL * DT;
            let aside = same::from_angle(*row as f32 * 2.399_963) * DRIFT * DT;
            at[r].0 = (at[r].0 + aside).clamp(Vec2::splat(1.0), map.size() - 1.0);
            height[r].now = left.max(0.0);
            if left <= 0.0 {
                // Not on a roof and not in the water.
                at[r].0 = map.nearest_free(at[r].0, None, 60).unwrap_or(at[r].0);
                route[r] = Route::NEW;
            }
        }
    }
    jumps.0.retain_mut(|jump| {
        if entities.get_spawned(jump.plane).is_err() {
            return false;
        }
        let Some(load) = lift.load(jump.plane).copied() else {
            return false;
        };
        let Ok((at, height, _, unit)) = units.get(jump.plane) else {
            return false;
        };
        let def = unit.kind.def();
        let pace = if def.hovers() {
            0.0
        } else {
            def.speed * SLOWLY
        };
        let line = f32::from(load.heads) * f32::from(EVERY) * DT * pace;
        let near = at.0.distance(jump.at) < NEAR.max(line * 0.5) && height.now > LOWEST;
        if jump.men.is_none() && !near {
            return true;
        }
        let men = jump.men.get_or_insert_with(|| {
            let all = passengers.iter().filter(|p| p.1.carrier == jump.plane);
            let mut men: Vec<Entity> = all.map(|p| p.0).collect();
            men.sort();
            men
        });
        jump.wait = jump.wait.saturating_sub(1);
        if jump.wait > 0 {
            return true;
        }
        jump.wait = EVERY;
        let Some((id, man)) = men.pop().and_then(|id| passengers.get(id).ok()) else {
            return false;
        };
        // They gather where they were to land.
        let i = jump.jumped as f32;
        let spot = jump.at + same::from_angle(i * 2.399_963) * (i + 0.5).sqrt() * 1.6;
        jump.jumped += 1;
        let up = (height.now - 2.0).max(0.0);
        let goal = map.nearest_free(spot, None, 40).unwrap_or(spot);
        let height = Height { now: up, last: up };
        transport::set_down(&mut commands, id, man, at.0, goal, height);
        lift.let_out(jump.plane, man);
        !men.is_empty()
    });
}
