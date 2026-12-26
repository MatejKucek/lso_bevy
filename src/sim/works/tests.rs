use super::super::economy::Economy;
use super::super::orders::Command;
use super::super::scenario;
use super::super::travel::Mode;
use super::super::units::{Chassis, TICKS, UnitKind};
use super::super::*;
use super::garrison::Shelter;
use super::*;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(6);
const HOME: Vec2 = vec2(384.0, 384.0);

fn sim_on(terrain: Terrain) -> Sim {
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 500,
    };
    let mut sim = Sim::new(land, CHUNKS, settings);
    for side in &mut sim.world.resource_mut::<Economy>().side {
        (side.money, side.people) = (1000.0, 100.0);
    }
    sim
}

fn plain() -> Sim {
    sim_on(Terrain::plain(CHUNKS, 9.0))
}

fn build(sim: &mut Sim, kind: BuildingKind, owner: u8, at: Vec2) -> Entity {
    scenario::build(&mut sim.world, &[(kind, owner, at)]);
    find(sim, at)
}

/// The building at this place.
fn find(sim: &mut Sim, at: Vec2) -> Entity {
    let mut all = sim.world.query::<(Entity, &Building)>();
    all.iter(&sim.world)
        .find(|(_, b)| b.at.distance(at) < 1.0)
        .expect("a building")
        .0
}

fn count(sim: &mut Sim, kind: BuildingKind) -> usize {
    let mut all = sim.world.query::<&Building>();
    all.iter(&sim.world).filter(|b| b.kind == kind).count()
}

fn unit(sim: &mut Sim, kind: UnitKind, owner: u8, at: Vec2) -> Entity {
    sim.world.spawn(base::unit(kind, owner, at, 0.0)).id()
}

fn squad(sim: &mut Sim, kind: UnitKind, owner: u8, at: Vec2, count: usize) -> Vec<Entity> {
    (0..count)
        .map(|i| unit(sim, kind, owner, at + vec2(i as f32 * 2.0, 0.0)))
        .collect()
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * TICKS) as u32 {
        sim.step();
    }
}

fn order(sim: &mut Sim, job: Job) {
    sim.send(Command::Works(job));
    sim.step();
}

fn go(sim: &mut Sim, units: &[Entity], goal: Vec2) {
    sim.send(Command::Go {
        units: units.to_vec(),
        goal,
        mode: Mode::Move,
    });
}

fn at(sim: &Sim, id: Entity) -> Vec2 {
    sim.world.get::<Pos>(id).expect("alive").0
}

fn building(sim: &Sim, id: Entity) -> Building {
    *sim.world.get::<Building>(id).expect("stands")
}

fn money(sim: &Sim) -> f64 {
    sim.world.resource::<Economy>().side[0].money
}

fn road(through: &[Vec2]) -> Job {
    Job::Road {
        owner: 0,
        through: through.to_vec(),
    }
}

/// Seconds until the unit is there.
fn seconds_to(sim: &mut Sim, id: Entity, goal: Vec2) -> f32 {
    go(sim, &[id], goal);
    let mut ticks = 0;
    while at(sim, id).distance(goal) > 3.0 && ticks < 6000 {
        sim.step();
        ticks += 1;
    }
    ticks as f32 / TICKS
}

#[test]
fn everybody_is_twice_as_fast_on_a_road_and_takes_a_detour_for_it() {
    let mut sim = plain();
    let id = unit(&mut sim, UnitKind::RIFLEMAN, 0, HOME);
    let bare = seconds_to(&mut sim, id, HOME + vec2(150.0, 0.0));
    order(&mut sim, road(&[vec2(200.0, 200.0), vec2(500.0, 200.0)]));
    assert!((money(&sim) - (1000.0 - 24.0)).abs() < 1e-6, "300 m");
    let id = unit(&mut sim, UnitKind::RIFLEMAN, 0, vec2(300.0, 200.0));
    let paved = seconds_to(&mut sim, id, vec2(450.0, 200.0));
    assert!((bare / paved - 2.0).abs() < 0.15, "{bare} and {paved} s");
    // 60 m beside the road: along it is 60 + 150 + 60 m, of which the middle counts half.
    let id = unit(&mut sim, UnitKind::RIFLEMAN, 0, vec2(210.0, 235.0));
    go(&mut sim, &[id], vec2(490.0, 235.0));
    let mut on_road = 0;
    for _ in 0..2000 {
        sim.step();
        on_road += u32::from(sim.world.resource::<Nav>().map.on_road(at(&sim, id)));
    }
    assert!(at(&sim, id).distance(vec2(490.0, 235.0)) < 3.0);
    assert!(on_road > 500, "{on_road} ticks on the road");
}

/// Land with a river across it.
fn river() -> Sim {
    sim_on(Terrain::from_heights(CHUNKS, |p| {
        (((p.x - HOME.x).abs() - 30.0) * 0.4).clamp(-5.0, 9.0)
    }))
}

#[test]
fn a_road_leads_over_water() {
    let mut sim = river();
    let (from, to) = (vec2(300.0, 384.0), vec2(470.0, 384.0));
    let id = unit(&mut sim, UnitKind::TANK, 0, from);
    go(&mut sim, &[id], to);
    run(&mut sim, 20.0);
    assert!(at(&sim, id).x < 360.0, "swims");
    order(&mut sim, road(&[from, to]));
    let map = sim.world.resource::<Nav>().map.clone();
    assert!(!map.blocked(HOME) && map.blocked(HOME + vec2(0.0, 30.0)));
    go(&mut sim, &[id], to);
    run(&mut sim, 20.0);
    assert!(at(&sim, id).distance(to) < 6.0, "{}", at(&sim, id));
}

#[test]
fn roads_join_others_and_go_around_houses() {
    let mut sim = plain();
    order(&mut sim, road(&[vec2(200.0, 200.0), vec2(300.0, 200.0)]));
    order(&mut sim, road(&[vec2(306.0, 204.0), vec2(306.0, 300.0)]));
    let roads = sim.world.resource::<Land>().roads.clone();
    assert_eq!(roads[1].a, roads[0].b, "the end is not taken over");
    build(&mut sim, BuildingKind::Storage, 0, HOME);
    let before = money(&sim);
    order(&mut sim, road(&[HOME - 100.0, HOME + 100.0]));
    assert_eq!(sim.world.resource::<Land>().roads.len(), 2);
    assert_eq!(money(&sim), before);
    // And nobody builds on a road.
    let count_before = count(&mut sim, BuildingKind::Bunker);
    sim.send(Command::Build {
        kind: BuildingKind::Bunker,
        owner: 0,
        at: vec2(250.0, 205.0),
        angle: 0.0,
    });
    sim.step();
    assert_eq!(count(&mut sim, BuildingKind::Bunker), count_before);
}

fn wall(kind: BuildingKind, from: Vec2, to: Vec2) -> Job {
    Job::Wall {
        owner: 0,
        kind,
        from,
        to,
    }
}

#[test]
fn a_line_of_walls_has_no_gaps_and_a_gate_where_a_road_goes_through() {
    let mut sim = plain();
    order(&mut sim, road(&[vec2(384.0, 200.0), vec2(384.0, 560.0)]));
    let before = money(&sim);
    // Slanted, so that the pieces do not lie on whole cells.
    let (from, to) = (vec2(280.0, 370.0), vec2(500.0, 400.0));
    order(&mut sim, wall(BuildingKind::Sandbags, from, to));
    assert_eq!(count(&mut sim, BuildingKind::BoomBarrier), 1);
    let tiles = count(&mut sim, BuildingKind::Sandbags);
    assert!((24..=25).contains(&tiles), "{tiles} for 190 m");
    assert!((before - money(&sim) - (2 * tiles + 10) as f64).abs() < 1e-6);
    let map = sim.world.resource::<Nav>().map.clone();
    assert!(map.gated);
    for i in 0..=220 {
        let p = from.lerp(to, i as f32 / 220.0);
        let near = (-3..=3).any(|d| map.used_cell((p + vec2(0.0, d as f32)).as_ivec2()));
        assert!(near, "a gap at {p}");
    }
}

/// A wall across the whole map with a gate in the middle.
fn border(sim: &mut Sim) {
    let y = 384.0;
    order(
        sim,
        wall(BuildingKind::BoomBarrier, vec2(368.0, y), vec2(400.0, y)),
    );
    order(
        sim,
        wall(BuildingKind::Sandbags, vec2(368.0, y), vec2(6.0, y)),
    );
    order(
        sim,
        wall(BuildingKind::Sandbags, vec2(400.0, y), vec2(762.0, y)),
    );
}

#[test]
fn gates_open_for_friends_and_stop_enemies_who_break_them() {
    let mut sim = plain();
    border(&mut sim);
    assert_eq!(count(&mut sim, BuildingKind::BoomBarrier), 1);
    let own = unit(&mut sim, UnitKind::WORKER, 0, vec2(384.0, 350.0));
    let foe = unit(&mut sim, UnitKind::WORKER, 1, vec2(380.0, 300.0));
    let to = vec2(384.0, 440.0);
    go(&mut sim, &[own], to);
    go(&mut sim, &[foe], to);
    let gate = find(&mut sim, vec2(384.0, 384.0));
    run(&mut sim, 11.0);
    assert!(building(&sim, gate).care.open > 0.9, "stays shut");
    run(&mut sim, 35.0);
    assert!(at(&sim, own).distance(to) < 3.0, "{}", at(&sim, own));
    assert!(at(&sim, foe).y < 384.0, "an enemy got through");
    assert_eq!(building(&sim, gate).care.open, 0.0);
    // Soldiers get through, once the gate is gone.
    let squad = squad(&mut sim, UnitKind::TANK, 1, vec2(370.0, 330.0), 2);
    go(&mut sim, &squad, to);
    run(&mut sim, 60.0);
    assert!(sim.world.get_entity(gate).is_err(), "the gate still stands");
    assert!(at(&sim, squad[0]).y > 400.0);
}

#[test]
fn infantry_in_a_bunker_is_safe_until_it_falls() {
    let mut sim = plain();
    let post = build(&mut sim, BuildingKind::Bunker, 0, HOME);
    let squad = squad(
        &mut sim,
        UnitKind::RIFLEMAN,
        0,
        HOME + vec2(-10.0, 30.0),
        10,
    );
    order(
        &mut sim,
        Job::Enter {
            units: squad.clone(),
            building: post,
        },
    );
    run(&mut sim, 30.0);
    assert_eq!(building(&sim, post).care.guests, 8);
    let inside = |sim: &Sim, id: &Entity| sim.world.get::<Shelter>(*id).is_some_and(|s| s.inside);
    let first = *squad.iter().find(|id| inside(&sim, id)).unwrap();
    assert!(at(&sim, first).distance(HOME) < 9.0);
    // They shoot from there, and only the bunker is hit.
    let foes: Vec<Entity> = (0..4)
        .map(|i| {
            unit(
                &mut sim,
                UnitKind::RIFLEMAN,
                1,
                HOME + vec2(80.0, i as f32 * 3.0),
            )
        })
        .collect();
    let rest: Vec<Entity> = squad
        .iter()
        .copied()
        .filter(|id| !inside(&sim, id))
        .collect();
    rest.iter().for_each(|id| {
        sim.world.despawn(*id);
    });
    run(&mut sim, 20.0);
    assert!(foes.iter().all(|id| sim.world.get_entity(*id).is_err()));
    assert!(sim.world.get::<Health>(first).unwrap().0 == 50 * HEALTH_UNIT as i32);
    // One goes where he is sent.
    let out = HOME + vec2(0.0, 60.0);
    go(&mut sim, &[first], out);
    run(&mut sim, 40.0);
    assert!(at(&sim, first).distance(out) < 2.0);
    assert!(!inside(&sim, &first));
    assert_eq!(building(&sim, post).care.guests, 7);
    // The others die with the bunker.
    sim.world.get_mut::<Health>(post).unwrap().0 = 0;
    run(&mut sim, 0.2);
    let left = squad.iter().filter(|id| sim.world.get_entity(**id).is_ok());
    assert_eq!(left.count(), 1);
}

#[test]
fn everybody_leaves_a_bunker_when_told_to_and_when_it_is_torn_down() {
    let mut sim = plain();
    let post = build(&mut sim, BuildingKind::Bunker, 0, HOME);
    let squad = squad(&mut sim, UnitKind::RIFLEMAN, 0, HOME + vec2(-8.0, 14.0), 6);
    let enter = Job::Enter {
        units: squad.clone(),
        building: post,
    };
    order(&mut sim, enter.clone());
    run(&mut sim, 15.0);
    assert_eq!(building(&sim, post).care.guests, 6);
    order(
        &mut sim,
        Job::Leave {
            owner: 0,
            building: post,
        },
    );
    run(&mut sim, 1.0);
    assert_eq!(building(&sim, post).care.guests, 0);
    let map = sim.world.resource::<Nav>().map.clone();
    assert!(squad.iter().all(|id| !map.blocked(at(&sim, *id))));
    order(&mut sim, enter);
    run(&mut sim, 15.0);
    assert_eq!(building(&sim, post).care.guests, 6);
    order(&mut sim, demolish(post));
    run(&mut sim, 1.0);
    assert!(squad.iter().all(|id| sim.world.get_entity(*id).is_ok()));
}

fn demolish(building: Entity) -> Job {
    Job::Demolish {
        owner: 0,
        building,
        line: false,
    }
}

#[test]
fn a_trench_is_dug_by_those_in_it_and_halves_the_damage() {
    let mut sim = plain();
    let squad = squad(&mut sim, UnitKind::RIFLEMAN, 0, HOME, 10);
    order(
        &mut sim,
        Job::Trench {
            owner: 0,
            units: squad.clone(),
            from: HOME + vec2(0.0, 20.0),
            to: HOME + vec2(30.0, 20.0),
        },
    );
    run(&mut sim, 18.0);
    let share = sim.world.resource::<Trenches>().0[0].share();
    assert!(share > 0.3 && share < 1.0, "{share}");
    run(&mut sim, 12.0);
    assert!(sim.world.resource::<Trenches>().0[0].is_done());
    let shelter = sim.world.get::<Shelter>(squad[4]).unwrap();
    assert_eq!(shelter.soften(101, sim.tick), 51);
    let outside = unit(&mut sim, UnitKind::RIFLEMAN, 0, HOME + vec2(0.0, 40.0));
    run(&mut sim, 1.0);
    let shelter = sim.world.get::<Shelter>(outside).unwrap();
    assert_eq!(shelter.soften(101, sim.tick), 101);
}

#[test]
fn buildings_claim_land_and_nobody_builds_on_that_of_an_enemy() {
    let mut sim = plain();
    let mine = build(&mut sim, BuildingKind::Runway, 0, vec2(150.0, 384.0));
    build(&mut sim, BuildingKind::Bunker, 1, vec2(700.0, 384.0));
    run(&mut sim, 2.1);
    let owner = |sim: &Sim, x: f32| sim.world.resource::<Territory>().at(vec2(x, 384.0));
    assert_eq!(
        (owner(&sim, 700.0), owner(&sim, 300.0)),
        (1, 1),
        "a bunker is stronger"
    );
    let kind = BuildingKind::Storage;
    let place = |sim: &mut Sim, owner, at| {
        sim.send(Command::Build {
            kind,
            owner,
            at,
            angle: 0.0,
        });
        sim.step();
        count(sim, kind)
    };
    assert_eq!(place(&mut sim, 0, vec2(500.0, 500.0)), 0, "on enemy land");
    assert_eq!(place(&mut sim, 1, vec2(500.0, 500.0)), 1);
    // At peace it is allowed.
    sim.world.resource_mut::<Relations>().peace[0] = 0b10;
    assert_eq!(place(&mut sim, 0, vec2(600.0, 600.0)), 2);
    let all: Vec<Entity> = {
        let mut list = sim.world.query::<(Entity, &Building)>();
        list.iter(&sim.world)
            .map(|b| b.0)
            .filter(|b| *b != mine)
            .collect()
    };
    for id in all {
        sim.world.get_mut::<Health>(id).unwrap().0 = 0;
    }
    run(&mut sim, 6.0);
    assert_eq!(owner(&sim, 700.0), 1, "lost at once");
    run(&mut sim, 40.0);
    assert_eq!(
        (owner(&sim, 700.0), owner(&sim, 300.0)),
        (territory::NOBODY, 0)
    );
}

fn trade(good: Good, buy: bool) -> Job {
    Job::Trade {
        owner: 0,
        building: None,
        good,
        buy,
    }
}

#[test]
fn trucks_bring_what_is_bought_and_money_for_what_is_sold() {
    let mut sim = plain();
    let store = build(&mut sim, BuildingKind::Storage, 0, HOME);
    order(&mut sim, trade(Good::Steel, true));
    // 20 of 8 each and 10 % more, rounded up.
    assert!(
        (money(&sim) - (1000.0 - 180.0)).abs() < 1e-6,
        "{}",
        money(&sim)
    );
    assert_eq!(
        building(&sim, store).stock,
        [0; 3],
        "nothing is there at once"
    );
    run(&mut sim, 40.0);
    assert_eq!(building(&sim, store).stock, [20, 0, 0]);
    assert!(
        sim.world.resource::<Market>().runs.is_empty(),
        "never leaves"
    );
    assert_eq!(sim.world.resource::<Stats>().units[0], 0);
    let before = money(&sim);
    order(&mut sim, trade(Good::Oil, false));
    assert!(
        sim.world.resource::<Market>().runs.is_empty(),
        "no oil to sell"
    );
    order(&mut sim, trade(Good::Steel, false));
    assert_eq!(building(&sim, store).stock, [0; 3]);
    assert_eq!(money(&sim), before, "paid before it is away");
    run(&mut sim, 40.0);
    assert!(
        (money(&sim) - before - 140.0).abs() < 1e-6,
        "{}",
        money(&sim)
    );
}

#[test]
fn a_shot_truck_is_a_loss_and_a_player_cannot_take_one() {
    let mut sim = plain();
    let store = build(&mut sim, BuildingKind::TradeDepot, 0, HOME);
    order(&mut sim, trade(Good::Chips, true));
    assert!(
        (money(&sim) - (1000.0 - 420.0)).abs() < 1e-6,
        "half the fee"
    );
    let truck = sim.world.resource::<Market>().runs[0].truck;
    go(&mut sim, &[truck], vec2(700.0, 700.0));
    run(&mut sim, 5.0);
    sim.world.get_mut::<Health>(truck).unwrap().0 = 0;
    run(&mut sim, 40.0);
    assert_eq!(building(&sim, store).stock, [0; 3]);
    assert!(sim.world.resource::<Market>().runs.is_empty());
    order(&mut sim, trade(Good::Chips, true));
    let truck = sim.world.resource::<Market>().runs[0].truck;
    go(&mut sim, &[truck], vec2(700.0, 700.0));
    run(&mut sim, 40.0);
    assert_eq!(building(&sim, store).stock, [0, 0, 20]);
}

#[test]
fn prices_follow_demand_and_come_back() {
    let mut sim = plain();
    build(&mut sim, BuildingKind::Storage, 0, HOME);
    let usual = sim.world.resource::<Market>().price;
    order(
        &mut sim,
        Job::People {
            owner: 0,
            buy: true,
            count: 40,
        },
    );
    let side = &sim.world.resource::<Economy>().side[0];
    assert_eq!((side.people, side.money), (140.0, 1000.0 - 280.0));
    for _ in 0..3 {
        sim.send(Command::Works(trade(Good::Steel, true)));
    }
    run(&mut sim, 2.0);
    let now = sim.world.resource::<Market>().price;
    assert!(now[0] > usual[0] && now[3] > usual[3], "{now:?}");
    run(&mut sim, 30.0);
    assert_eq!(sim.world.resource::<Market>().price, usual);
}

#[test]
fn a_store_keeps_its_levels_by_itself() {
    let mut sim = plain();
    let store = build(&mut sim, BuildingKind::Storage, 0, HOME);
    sim.world.get_mut::<Building>(store).unwrap().stock = [0, 100, 0];
    let limits = |good, buy, sell| Job::Limits {
        owner: 0,
        building: store,
        good,
        buy,
        sell,
    };
    order(&mut sim, limits(Good::Steel, 50, 0));
    order(&mut sim, limits(Good::Oil, 0, 60));
    run(&mut sim, 90.0);
    assert_eq!(building(&sim, store).stock, [60, 60, 0]);
}

#[test]
fn neighbours_hand_goods_to_each_other() {
    let mut sim = plain();
    let mill = build(&mut sim, BuildingKind::SteelMill, 0, HOME);
    let chips = build(
        &mut sim,
        BuildingKind::ChipFactory,
        0,
        HOME + vec2(80.0, 0.0),
    );
    let far = build(
        &mut sim,
        BuildingKind::ChipFactory,
        0,
        HOME + vec2(0.0, 120.0),
    );
    sim.world.get_mut::<Building>(mill).unwrap().stock[0] = 195;
    run(&mut sim, 2.5);
    assert_eq!(building(&sim, far).stock[0], 0);
    let (mill, chips) = (building(&sim, mill), building(&sim, chips));
    // What it needs, and what the mill has no room for.
    assert!(chips.stock[0] >= 10 && mill.stock[0] <= 180);
    assert_eq!(chips.stock[0] + mill.stock[0], 195);
}

#[test]
fn whoever_is_first_gets_everything_first() {
    let mut sim = plain();
    let hq = build(&mut sim, BuildingKind::Headquarters, 0, HOME);
    sim.world.get_mut::<Building>(hq).unwrap().stock = [12, 0, 0];
    let near = build(
        &mut sim,
        BuildingKind::ChipFactory,
        0,
        HOME + vec2(0.0, 90.0),
    );
    let far = build(
        &mut sim,
        BuildingKind::ChipFactory,
        0,
        HOME + vec2(0.0, -200.0),
    );
    order(
        &mut sim,
        Job::First {
            owner: 0,
            building: far,
            on: true,
        },
    );
    squad(&mut sim, UnitKind::WORKER, 0, HOME + vec2(-4.0, 20.0), 2);
    run(&mut sim, 100.0);
    let all = |b: Building| b.stock[0] + b.stock[2];
    assert_eq!(all(building(&sim, far)), 10);
    assert!(all(building(&sim, near)) <= 2);
}

#[test]
fn half_comes_back_from_a_building_and_all_from_a_site() {
    let mut sim = plain();
    let store = build(&mut sim, BuildingKind::Storage, 0, HOME);
    let mill = build(
        &mut sim,
        BuildingKind::SteelMill,
        0,
        HOME + vec2(100.0, 0.0),
    );
    sim.world.get_mut::<Building>(mill).unwrap().stock[0] = 30;
    order(&mut sim, demolish(mill));
    let side = sim.world.resource::<Economy>().side[0].clone();
    assert!((side.money - 1010.0).abs() < 1e-6 && (side.people - 108.0).abs() < 1e-6);
    assert_eq!(building(&sim, store).stock, [36, 2, 1]);
    let map = sim.world.resource::<Nav>().map.clone();
    assert!(!map.blocked(HOME + vec2(100.0, 0.0)));

    let site = HOME + vec2(0.0, 100.0);
    sim.send(Command::Build {
        kind: BuildingKind::VehicleFactory,
        owner: 0,
        at: site,
        angle: 0.0,
    });
    sim.step();
    let site = find(&mut sim, site);
    sim.world.get_mut::<Building>(site).unwrap().stock = [5, 1, 0];
    // Twice in one tick is paid back once; somebody else may not do it at all.
    sim.send(Command::Works(Job::Demolish {
        owner: 1,
        building: site,
        line: false,
    }));
    sim.step();
    assert!(sim.world.get_entity(site).is_ok());
    sim.send(Command::Works(demolish(site)));
    sim.send(Command::Works(demolish(site)));
    sim.step();
    let side = &sim.world.resource::<Economy>().side[0];
    assert!((side.money - 1010.0).abs() < 1e-6 && (side.people - 108.0).abs() < 1e-6);
    assert_eq!(building(&sim, store).stock, [41, 3, 1]);
}

#[test]
fn a_wall_goes_as_a_whole() {
    let mut sim = plain();
    order(
        &mut sim,
        wall(
            BuildingKind::Sandbags,
            vec2(300.0, 300.0),
            vec2(380.0, 330.0),
        ),
    );
    order(
        &mut sim,
        wall(
            BuildingKind::Sandbags,
            vec2(380.0, 330.0),
            vec2(380.0, 400.0),
        ),
    );
    order(
        &mut sim,
        wall(
            BuildingKind::Sandbags,
            vec2(500.0, 500.0),
            vec2(540.0, 500.0),
        ),
    );
    let first = {
        let mut all = sim.world.query::<(Entity, &Building)>();
        all.iter(&sim.world).next().unwrap().0
    };
    order(
        &mut sim,
        Job::Demolish {
            owner: 0,
            building: first,
            line: true,
        },
    );
    assert_eq!(count(&mut sim, BuildingKind::Sandbags), 5);
}

#[test]
fn concrete_is_built_by_few_workers_on_one_way() {
    let mut sim = plain();
    let hq = build(&mut sim, BuildingKind::Headquarters, 0, HOME);
    sim.world.get_mut::<Building>(hq).unwrap().stock[0] = 40;
    squad(&mut sim, UnitKind::WORKER, 0, HOME + vec2(-4.0, 20.0), 4);
    order(
        &mut sim,
        wall(
            BuildingKind::ConcreteWall,
            HOME + vec2(-60.0, 60.0),
            HOME + vec2(60.0, 60.0),
        ),
    );
    // One of them may have taken a piece too many and has to bring it back.
    run(&mut sim, 110.0);
    let mut all = sim.world.query::<&Building>();
    let open = all.iter(&sim.world).filter(|b| !b.done).count();
    assert_eq!(open, 0);
    assert_eq!(building(&sim, hq).stock[0], 40 - 15);
}

#[test]
fn buildings_recover_and_workers_and_engineers_help() {
    let mut sim = plain();
    let bunker = build(&mut sim, BuildingKind::Bunker, 0, HOME);
    let full = 2500 * HEALTH_UNIT as i32;
    let health = |sim: &Sim, id| sim.world.get::<Health>(id).unwrap().0;
    let hurt = |sim: &mut Sim, id: Entity, by: i32| {
        let tick = sim.tick;
        sim.world.get_mut::<Health>(id).unwrap().0 -= by * HEALTH_UNIT as i32;
        sim.world.get_mut::<Building>(id).unwrap().care.hurt = tick;
    };
    run(&mut sim, 1.0);
    hurt(&mut sim, bunker, 100);
    run(&mut sim, 9.0);
    assert_eq!(health(&sim, bunker), full - 100 * HEALTH_UNIT as i32);
    run(&mut sim, 7.0);
    assert_eq!(health(&sim, bunker), full);
    assert_eq!(money(&sim), 1000.0, "it costs nothing");

    hurt(&mut sim, bunker, 800);
    squad(&mut sim, UnitKind::WORKER, 0, HOME + vec2(-8.0, 16.0), 8);
    order(
        &mut sim,
        Job::Mend {
            owner: 0,
            building: bunker,
            on: true,
        },
    );
    run(&mut sim, 9.5);
    assert_eq!(health(&sim, bunker), full, "with eight workers");
    assert!((money(&sim) - 200.0).abs() < 1.0, "{}", money(&sim));
    assert!(!building(&sim, bunker).care.mend);

    let tank = unit(&mut sim, UnitKind::TANK, 0, HOME + vec2(60.0, 0.0));
    sim.world.get_mut::<Health>(tank).unwrap().0 -= 100 * HEALTH_UNIT as i32;
    unit(&mut sim, UnitKind::ENGINEER, 0, HOME + vec2(60.0, 40.0));
    run(&mut sim, 3.0);
    assert_eq!(health(&sim, tank), 250 * HEALTH_UNIT as i32);
    assert!((money(&sim) - 100.0).abs() < 1.0);
}

/// Land that rises by one metre in ten.
fn slope() -> Sim {
    sim_on(Terrain::from_heights(CHUNKS, |p| 9.0 + p.x * 0.1))
}

#[test]
fn workers_level_land_and_buildings_stand_on_level_ground() {
    let mut sim = slope();
    build(&mut sim, BuildingKind::Headquarters, 0, vec2(200.0, 200.0));
    squad(&mut sim, UnitKind::WORKER, 0, HOME + vec2(-20.0, 40.0), 20);
    let from = HOME - vec2(24.0, 24.0);
    let height = sim.world.resource::<Land>().terrain.height(from);
    order(
        &mut sim,
        Job::Level {
            owner: 0,
            from,
            to: HOME + vec2(24.0, 24.0),
        },
    );
    assert_eq!(sim.world.resource::<Levels>().0.len(), 1);
    run(&mut sim, 40.0);
    let far = |sim: &Sim| {
        let terrain = &sim.world.resource::<Land>().terrain;
        let corners = [vec2(23.0, 23.0), vec2(-23.0, 23.0), vec2(23.0, -23.0)];
        corners.map(|c| (terrain.height(HOME + c) - height).abs())
    };
    let half = far(&sim);
    assert!(half[0] > 0.1 && half[0] < 4.5, "{half:?}");
    run(&mut sim, 60.0);
    assert!(sim.world.resource::<Levels>().0.is_empty(), "never done");
    assert!(far(&sim).iter().all(|f| *f < 0.05), "{:?}", far(&sim));
    assert_eq!(sim.world.resource::<Land>().terrain.dug(96, 96), 0.0);

    let at = vec2(560.0, 384.0);
    sim.send(Command::Build {
        kind: BuildingKind::Storage,
        owner: 0,
        at,
        angle: 0.0,
    });
    sim.step();
    let terrain = sim.world.resource::<Land>().terrain.clone();
    let heights =
        [(-11.0, -11.0), (11.0, 11.0), (11.0, -11.0)].map(|(x, y)| terrain.height(at + vec2(x, y)));
    assert!((heights[0] - heights[1]).abs() < 0.01 && (heights[0] - heights[2]).abs() < 0.01);
}

#[test]
fn a_road_costs_nothing_where_there_is_none() {
    let mut sim = plain();
    let id = unit(&mut sim, UnitKind::RIFLEMAN, 0, HOME);
    go(&mut sim, &[id], HOME + 100.0);
    run(&mut sim, 1.0);
    let map = &sim.world.resource::<Nav>().map;
    assert!(map.paved == 0 && !map.gated);
    let places = (0..36).map(|i| vec2((i % 6) as f32 + 0.5, (i / 6) as f32 + 0.5) * 128.0);
    let mut chunks = places.map(|p| map.chunk(map.locate(p).unwrap().0));
    assert!(chunks.all(|c| c.road().is_none() && c.is_open()));
    assert_eq!(sim.world.resource::<Territory>().changes, 0);
}

#[test]
fn engineers_come_from_the_barracks() {
    let kind = UnitKind::find(Chassis::LightInfantry, "Engineer").unwrap();
    assert!(kind.def().repairs && BuildingKind::Barracks.can_make(kind));
    assert!(UnitKind::all().filter(|k| k.def().repairs).count() == 1);
}
