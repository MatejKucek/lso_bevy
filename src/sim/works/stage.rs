//! A match in which the player already has roads, walls, gates, a trench and a full bunker.

use super::super::buildings::BuildingKind;
use super::super::economy::Economy;
use super::super::orders::Command;
use super::super::scenario::{self, BASES};
use super::super::units::{Good, UnitKind};
use super::super::{Building, HEALTH_UNIT, Health, Land, Settings, Sim, base};
use super::Job;
use bevy::math::{Vec2, vec2};
use bevy::prelude::*;

pub fn start(settings: Settings) -> Sim {
    use BuildingKind::*;
    let mut sim = scenario::skirmish(settings);
    let home = BASES[0];
    let at = |x: f32, y: f32| home + vec2(x, y);
    {
        let side = &mut sim.world.resource_mut::<Economy>().side[0];
        (side.money, side.people) = (5000.0, 200.0);
    }
    let depot = at(140.0, 80.0);
    let more = [
        (TradeDepot, 0, depot),
        (Bunker, 0, at(-30.0, -135.0)),
        (Bunker, 1, at(420.0, -560.0)),
        (Barracks, 1, at(450.0, -520.0)),
    ];
    sim.install(|world| scenario::build(world, &more));
    let road = |through: &[Vec2]| Job::Road {
        owner: 0,
        through: through.to_vec(),
    };
    let wall = |kind, from, to| Job::Wall {
        owner: 0,
        kind,
        from,
        to,
    };
    let mut jobs = vec![
        road(&[at(-100.0, -32.0), at(24.0, -32.0), at(24.0, -330.0)]),
        road(&[
            at(24.0, -32.0),
            at(31.0, 40.0),
            at(31.0, 130.0),
            at(230.0, 130.0),
        ]),
        wall(ConcreteWall, at(-90.0, -165.0), at(110.0, -165.0)),
        wall(Sandbags, at(110.0, -165.0), at(190.0, -110.0)),
        wall(BoomBarrier, at(190.0, -110.0), at(206.0, -82.0)),
        wall(Sandbags, at(206.0, -82.28), at(230.0, -40.0)),
    ];
    jobs.push(Job::Level {
        owner: 0,
        from: at(-60.0, 130.0),
        to: at(-10.0, 170.0),
    });
    // The nearest lake gets a bridge.
    let terrain = sim.world.resource::<Land>().terrain.clone();
    let places =
        (-50..=50).flat_map(|y| (-50..=50).map(move |x| home + vec2(x as f32, y as f32) * 24.0));
    let deep = places.filter(|p| terrain.height(*p) < -2.0);
    let lake = deep.min_by(|a, b| {
        let far = |p: &Vec2| p.distance_squared(home);
        far(a).total_cmp(&far(b))
    });
    if let Some(lake) = lake {
        let shore = |way: Vec2| {
            let far = (1..100).find(|i| terrain.height(lake + way * *i as f32 * 8.0) > 3.0);
            lake + way * (far.unwrap_or(0) as f32 * 8.0 + 24.0)
        };
        jobs.push(road(&[shore(Vec2::X), shore(-Vec2::X)]));
    }
    let mut people = |count: usize, middle: Vec2| -> Vec<Entity> {
        (0..count)
            .map(|i| {
                let place = middle + vec2((i % 8) as f32 * 2.0, (i / 8) as f32 * 2.0);
                let unit = base::unit(UnitKind::RIFLEMAN, 0, place, -1.5);
                sim.world.spawn(unit).id()
            })
            .collect()
    };
    let diggers = people(24, at(-50.0, -180.0));
    let guards = people(8, at(-40.0, -115.0));
    jobs.push(Job::Trench {
        owner: 0,
        units: diggers,
        from: at(-80.0, -195.0),
        to: at(-10.0, -205.0),
    });
    jobs.into_iter()
        .for_each(|job| sim.send(Command::Works(job)));
    sim.step();
    let mut all = sim.world.query::<(Entity, &mut Building, &mut Health)>();
    let mut post = None;
    for (id, mut b, mut health) in all.iter_mut(&mut sim.world) {
        if b.kind.is_wall() {
            (b.done, b.stock) = (true, [0; 3]);
            health.0 = b.kind.def().health * HEALTH_UNIT as i32;
        }
        if b.kind == Bunker && b.at.distance(at(-30.0, -135.0)) < 1.0 {
            post = Some(id);
        }
    }
    if let Some(building) = post {
        sim.send(Command::Works(Job::Enter {
            units: guards,
            building,
        }));
    }
    for good in [Good::Steel, Good::Oil] {
        sim.send(Command::Works(Job::Trade {
            owner: 0,
            building: None,
            good,
            buy: true,
        }));
    }
    sim
}
