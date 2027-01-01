//! Towns (`Urban.cs`): blocks of houses with streets between them. Houses belong to nobody. They stop units, views and
//! shots, and fall when enough shells burst beside them.

use super::frame::Frame;
use super::maps::{Choice, Style};
use super::scenario::Dice;
use super::terrain::Terrain;
use super::weapons::Armor;
use super::{Events, Land, Sea};
use crate::nav::Nav;
use crate::same::{self, Same};
use bevy::math::{IVec2, Vec2, Vec3Swizzles, ivec2, vec2};
use bevy::prelude::*;
use std::collections::HashMap;
use std::sync::Arc;

/// From the middle of a street to the next one, and how wide it is.
const BLOCK: f32 = 76.0;
const STREET: f32 = 17.0;
/// Free ground between the houses of a block.
const YARD: f32 = 7.0;
/// Side of the cells in which houses are looked up.
const CELL: f32 = 64.0;
/// A house lies in all cells that far around its middle.
const LARGEST: f32 = 45.0;

#[derive(Clone, Copy, serde::Serialize)]
pub struct House {
    pub frame: Frame,
    pub height: f32,
    /// At 0 it lies in ruins.
    pub health: f32,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct City {
    pub houses: Arc<Vec<House>>,
    /// Grows whenever a house falls.
    pub fallen: u32,
    #[serde(skip)]
    cells: HashMap<IVec2, Vec<u32>>,
}

/// Middle and radius of each town of a map.
pub fn towns(choice: &Choice) -> Vec<(Vec2, f32)> {
    match choice.map().style {
        Style::World => return super::earth::cities(choice.extent(), choice.most_players()),
        Style::Metropolis => {}
        _ => return Vec::new(),
    }
    let side = choice.side();
    let (middle, radius) = (Vec2::splat(side * 0.5), (side * 0.085).clamp(260.0, 800.0));
    let mut towns = vec![(middle, radius)];
    if choice.size > 2 {
        towns.extend((0..4).map(|i| {
            let way = same::from_angle((i as f32 * 0.25 + 0.0625) * std::f32::consts::TAU);
            (middle + way * side * 0.29, radius * 0.45)
        }));
    }
    towns
}

/// Where the houses of these towns stand.
pub fn plan(terrain: &Terrain, towns: &[(Vec2, f32)], bases: &[Vec2], seed: u32) -> Vec<House> {
    let mut dice = Dice(u64::from(seed) * 977 + 5);
    let mut houses = Vec::new();
    for (middle, radius) in towns {
        let angle = (dice.roll() - 0.5) * 0.7;
        let turned = same::from_angle(angle);
        let count = (radius / BLOCK).ceil() as i32;
        for i in 0..(2 * count + 1).pow(2) {
            let block = ivec2(i % (2 * count + 1), i / (2 * count + 1)) - count;
            let at = block.as_vec2() * BLOCK;
            let far = at.length() / radius;
            // The edge of a town frays, and here and there is a square.
            if far > 0.8 + 0.25 * dice.roll() || dice.roll() < 0.09 {
                continue;
            }
            let free = BLOCK - STREET;
            let half = (free - YARD) * 0.5;
            let parts: &[(Vec2, Vec2)] = match (dice.roll() * 4.0) as i32 {
                0 => &[(Vec2::ZERO, vec2(free, free * 0.62))],
                1 => &[
                    (vec2(-1.0, 0.0), vec2(half, free)),
                    (vec2(1.0, 0.0), vec2(half, free)),
                ],
                2 => &[
                    (vec2(-1.0, -1.0), vec2(half, half)),
                    (vec2(1.0, -1.0), vec2(half, half)),
                    (vec2(0.0, 1.0), vec2(free, half)),
                ],
                _ => &[
                    (vec2(-1.0, -1.0), vec2(half, half)),
                    (vec2(1.0, -1.0), vec2(half, half)),
                    (vec2(-1.0, 1.0), vec2(half, half)),
                    (vec2(1.0, 1.0), vec2(half, half)),
                ],
            };
            for (side, size) in parts {
                let place = at + *side * (half + YARD) * 0.5;
                let high = (1.0 - far).max(0.0).same_powf(1.5) * (radius / 500.0).min(1.3);
                let floors = (2.0 + dice.roll() * 3.0 + high * (4.0 + 22.0 * dice.roll())).floor();
                let frame = Frame {
                    at: *middle + turned.rotate(place),
                    half: *size * 0.5 * (0.88 + 0.12 * dice.roll()),
                    angle,
                };
                let corners = frame.corners();
                let level = corners.iter().map(|c| terrain.height(*c));
                let low = level.clone().fold(f32::MAX, f32::min);
                let steep = level.fold(f32::MIN, f32::max) - low > 5.0;
                let home = bases.iter().any(|b| b.distance(frame.at) < 330.0);
                if low < 1.5 || steep || home {
                    continue;
                }
                let area = frame.half.x * frame.half.y * 4.0;
                houses.push(House {
                    frame,
                    height: floors * 3.2 + 1.0,
                    health: 110.0 + 0.1 * area,
                });
            }
        }
    }
    houses
}

impl City {
    /// Puts the houses on the land.
    pub fn new(houses: Vec<House>, land: &mut Land) -> Self {
        let mut cells: HashMap<IVec2, Vec<u32>> = HashMap::new();
        for (i, house) in houses.iter().enumerate() {
            land.cover(house.frame, house.height, true);
            let lo = ((house.frame.at - LARGEST) / CELL).floor().as_ivec2();
            let hi = ((house.frame.at + LARGEST) / CELL).floor().as_ivec2();
            for y in lo.y..=hi.y {
                for x in lo.x..=hi.x {
                    cells.entry(ivec2(x, y)).or_default().push(i as u32);
                }
            }
        }
        land.fixed.extend(houses.iter().map(|h| h.frame.shape()));
        Self {
            houses: Arc::new(houses),
            fallen: 0,
            cells,
        }
    }
}

/// Explosions harm the houses beside them; a house that falls leaves the way free.
pub fn crumble(
    events: Res<Events>,
    city: Option<ResMut<City>>,
    mut land: ResMut<Land>,
    mut nav: ResMut<Nav>,
    mut sea: ResMut<Sea>,
) {
    let Some(mut city) = city.filter(|_| !events.bursts.is_empty()) else {
        return;
    };
    let city = &mut *city;
    let mut fallen: Vec<usize> = Vec::new();
    for burst in &events.bursts {
        if burst.shot_down {
            continue;
        }
        let def = burst.weapon.with(burst.ammo);
        let (p, blast) = (burst.at.xz(), def.blast().max(1.0));
        let damage = def.damage * def.warhead.against(Armor::Structure);
        if burst.at.y > land.terrain.top(p) + 60.0 {
            continue;
        }
        let lo = ((p - blast) / CELL).floor().as_ivec2();
        let hi = ((p + blast) / CELL).floor().as_ivec2();
        for i in 0..(hi.x - lo.x + 1) * (hi.y - lo.y + 1) {
            let at = lo + ivec2(i % (hi.x - lo.x + 1), i / (hi.x - lo.x + 1));
            for i in city.cells.get(&at).into_iter().flatten() {
                let house = city.houses[*i as usize];
                // One that lies in several cells counts in the one where it is nearest.
                let near = house.frame.near(p);
                let distance = near.distance(p);
                if house.health <= 0.0
                    || distance >= blast
                    || (near / CELL).floor().as_ivec2() != at
                {
                    continue;
                }
                let house = &mut Arc::make_mut(&mut city.houses)[*i as usize];
                house.health -= damage * (1.0 - 0.7 * distance / blast);
                if house.health <= 0.0 {
                    fallen.push(*i as usize);
                }
            }
        }
    }
    if fallen.is_empty() {
        return;
    }
    let stand = city.houses.iter().filter(|h| h.health > 0.0);
    land.fixed = stand.map(|h| h.frame.shape()).collect();
    let mut opened = Vec::new();
    for i in fallen {
        let House { frame, height, .. } = city.houses[i];
        land.cover(frame, height, false);
        opened.push(frame.bounds());
        city.fallen += 1;
    }
    land.changed_at(&mut nav, &opened);
    land.sea_changed_at(&mut sea, &opened);
}

#[cfg(test)]
mod tests {
    use super::super::ammo::Ammo;
    use super::super::maps;
    use super::super::outcome::Setup;
    use super::super::scenario::Scenario;
    use super::super::weapons::Weapon;
    use super::super::{Burst, Settings};
    use super::*;

    /// A house is in the way until shells have brought it down.
    #[test]
    fn houses_block_until_they_fall() {
        let mut setup = Setup::default();
        setup.map.map = maps::find("metropolis").unwrap();
        setup.map.size = 2;
        let mut sim = Scenario::Match(setup).start(Settings::default());
        let houses = sim.world.resource::<City>().houses.clone();
        assert!(houses.len() > 40, "{} houses", houses.len());
        let house = houses[houses.len() / 2];
        let at = house.frame.at;
        let top = sim.world.resource::<Land>().terrain.height(at);
        let aside = Vec2::X * (house.frame.half.length() + 12.0);
        let free = |sim: &super::super::Sim| {
            let land = sim.world.resource::<Land>();
            let clear = land.clear(
                (at - aside).extend(top + 3.0).xzy(),
                (at + aside).extend(top + 3.0).xzy(),
            );
            (clear, !sim.world.resource::<Nav>().map.blocked(at))
        };
        assert_eq!(free(&sim), (false, false));
        let weapon = Weapon::Howitzer;
        for _ in 0..200 {
            let bursts = &mut sim.world.resource_mut::<Events>().bursts;
            bursts.clear();
            bursts.push(Burst {
                at: at.extend(top).xzy(),
                weapon,
                ammo: Ammo::Usual,
                shot_down: false,
            });
            sim.world.run_system_cached(crumble).unwrap();
            if sim.world.resource::<City>().fallen > 0 {
                break;
            }
        }
        assert!(sim.world.resource::<City>().fallen > 0);
        assert!(free(&sim).1);
    }
}
