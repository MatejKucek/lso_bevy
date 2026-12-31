use super::base::{self, Rules};
use super::buildings::BuildingKind;
use super::economy::{Economy, ORE};
use super::orders::Command;
use super::pit::{Pit, Pits};
use super::scenario;
use super::terrain::Terrain;
use super::travel::Mode;
use super::units::{Goods, TICKS, UnitKind};
use super::work::{Task, Work};
use super::*;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(6);
const HOME: Vec2 = vec2(384.0, 384.0);

fn plain() -> Sim {
    let land = Land::new(Arc::new(Terrain::plain(CHUNKS, 9.0)), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 500,
    };
    Sim::new(land, CHUNKS, settings)
}

/// Headquarters with goods, money and people, and some workers in front of it.
fn camp(workers: usize) -> (Sim, Vec<Entity>) {
    let mut sim = plain();
    scenario::build(&mut sim.world, &[(BuildingKind::Headquarters, 0, HOME)]);
    for mut b in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
        b.stock = [100, 50, 20];
    }
    let side = &mut sim.world.resource_mut::<Economy>().side[0];
    (side.money, side.people) = (1000.0, 100.0);
    let crew = (0..workers)
        .map(|i| {
            let at = HOME + vec2(-20.0 + 2.0 * i as f32, 30.0);
            let unit = base::unit(UnitKind::WORKER, 0, at, 0.0);
            sim.world.spawn(unit).id()
        })
        .collect();
    (sim, crew)
}

fn run(sim: &mut Sim, seconds: f32) {
    for _ in 0..(seconds * TICKS) as u32 {
        sim.step();
    }
}

fn buildings(sim: &mut Sim) -> Vec<(Entity, Building, i32)> {
    let mut all = sim.world.query::<(Entity, &Building, &Health)>();
    all.iter(&sim.world).map(|(e, b, h)| (e, *b, h.0)).collect()
}

fn the(sim: &mut Sim, kind: BuildingKind) -> Building {
    let all = buildings(sim);
    all.iter().find(|b| b.1.kind == kind).expect("stands").1
}

fn works(sim: &mut Sim) -> Vec<(Unit, Vec2, Work)> {
    let mut all = sim.world.query::<(&Unit, &Pos, &Work)>();
    all.iter(&sim.world)
        .map(|(u, p, w)| (*u, p.0, *w))
        .collect()
}

fn side(sim: &Sim) -> &economy::Side {
    &sim.world.resource::<Economy>().side[0]
}

fn place(kind: BuildingKind, at: Vec2) -> Command {
    Command::Build {
        kind,
        owner: 0,
        at,
        angle: 0.0,
    }
}

#[test]
fn a_site_is_finished_by_what_workers_bring() {
    let (mut sim, _) = camp(8);
    let kind = BuildingKind::VehicleFactory;
    sim.send(place(kind, HOME + vec2(100.0, 0.0)));
    run(&mut sim, 1.0);
    let site = the(&mut sim, kind);
    assert!(!site.done, "finished without anything brought");
    assert!((side(&sim).money - 960.0).abs() < 1e-6, "paid at once");
    run(&mut sim, 180.0);
    assert!(the(&mut sim, kind).done, "{:?}", the(&mut sim, kind).stock);
    let all = buildings(&mut sim);
    let health = all.iter().find(|b| b.1.kind == kind).unwrap().2;
    assert_eq!(health, kind.def().health * HEALTH_UNIT as i32);
}

#[test]
fn nothing_is_built_without_money_or_on_a_pit() {
    let (mut sim, _) = camp(0);
    sim.send(Command::Pit {
        owner: 0,
        at: HOME + vec2(150.0, 0.0),
        radius: 60.0,
    });
    sim.send(place(BuildingKind::Bunker, HOME + vec2(120.0, 0.0)));
    run(&mut sim, 0.1);
    assert_eq!(sim.world.resource::<Pits>().0.len(), 1);
    assert_eq!(buildings(&mut sim).len(), 1, "a bunker stands on the pit");
    sim.world.resource_mut::<Economy>().side[0].money = 5.0;
    sim.send(place(BuildingKind::Bunker, HOME - vec2(120.0, 0.0)));
    sim.send(Command::Pit {
        owner: 0,
        at: HOME + vec2(20.0, 20.0),
        radius: 60.0,
    });
    run(&mut sim, 0.1);
    assert_eq!(buildings(&mut sim).len(), 1, "a bunker for nothing");
    assert_eq!(sim.world.resource::<Pits>().0.len(), 1, "pit under a house");
}

#[test]
fn ore_from_a_pit_becomes_steel_and_the_pit_gets_deeper() {
    let (mut sim, _) = camp(20);
    let mill = (BuildingKind::SteelMill, 0, HOME + vec2(-70.0, 0.0));
    scenario::build(&mut sim.world, &[mill]);
    let at = HOME + vec2(-170.0, 0.0);
    sim.send(Command::Pit {
        owner: 0,
        at,
        radius: 60.0,
    });
    run(&mut sim, 300.0);
    let made = side(&sim).made[0];
    assert!(made > 100, "only {made} steel");
    let pit = sim.world.resource::<Pits>().0[0];
    assert!(pit.depth > 3.0, "{} m deep", pit.depth);
    let terrain = sim.world.resource::<Land>().terrain.clone();
    assert!((terrain.height(at) - (9.0 - pit.depth)).abs() < 0.05);
    // What is missing in the land is what has been carried away.
    let steps = terrain.steps;
    let gone: f32 = (0..steps.element_product())
        .map(|i| terrain.dug(i % steps.x, i / steps.x) * 16.0)
        .sum();
    let ore = made as f32 * ORE;
    assert!(ore > gone * 0.2 * 0.8, "{ore} of {gone}");
    assert!(ore < gone * 0.35, "{ore} of {gone}");
}

#[test]
fn a_pit_can_be_walked_everywhere_whatever_its_depth() {
    let mut terrain = Terrain::plain(CHUNKS, 9.0);
    let mut pit = Pit::new(0, HOME, 90.0);
    let mut loads = 0;
    while !pit.is_empty() {
        pit.dig();
        loads += 1;
        if loads % 40 == 0 {
            pit.settle();
            terrain.lower(&pit);
            for y in 0..CHUNKS.y {
                for x in 0..CHUNKS.x {
                    let blocked = terrain.ground(IVec2::new(x, y), &[]);
                    assert!(blocked.is_none(), "blocked at {} m", pit.depth);
                }
            }
        }
    }
    assert!((400..1200).contains(&loads), "{loads} loads");
    assert!(terrain.height(HOME) < -20.0);
    assert!(terrain.top(HOME) < -20.0, "the pit is full of water");
}

/// Goods in buildings and in hands.
fn there_is(sim: &mut Sim) -> Goods {
    let mut sum = [0; 3];
    for (_, b, _) in buildings(sim) {
        (0..3).for_each(|g| sum[g] += b.stock[g]);
    }
    for (_, _, w) in works(sim) {
        sum[w.good as usize] += w.load;
    }
    sum
}

/// Goods that units and finished buildings consist of.
fn built_in(sim: &mut Sim) -> Goods {
    let mut sum = [0; 3];
    let mut add = |goods: Goods| (0..3).for_each(|g| sum[g] += goods[g]);
    for (_, b, _) in buildings(sim) {
        if b.done {
            add(b.kind.def().cost.goods);
        }
        if let Some(kind) = b.making {
            add(kind.def().cost.goods);
        }
    }
    for (unit, ..) in works(sim) {
        add(unit.kind.def().cost.goods);
    }
    sum
}

#[test]
fn no_good_is_lost_or_comes_from_nowhere() {
    let mut sim = plain();
    scenario::settle(&mut sim.world, 0, HOME, false);
    sim.world.resource_mut::<Economy>().side[0].money = 5000.0;
    let start = (there_is(&mut sim), built_in(&mut sim));
    for kind in [UnitKind::RIFLEMAN, UnitKind::TANK, UnitKind::TRUCK] {
        sim.send(Command::Make {
            owner: 0,
            kind,
            count: 6,
        });
    }
    sim.send(place(BuildingKind::Barracks, HOME + vec2(110.0, -90.0)));
    sim.send(place(BuildingKind::Refinery, HOME + vec2(0.0, 130.0)));
    let mut units = 0;
    for part in 0..40 {
        run(&mut sim, 10.0);
        let made = side(&sim).made;
        let (stock, inside) = (there_is(&mut sim), built_in(&mut sim));
        for g in 0..3 {
            let smelted = if g == 0 { made[2] } else { 0 };
            assert_eq!(
                stock[g] + inside[g],
                start.0[g] + start.1[g] + made[g] - smelted,
                "good {g} after {part}0 seconds"
            );
        }
        units = works(&mut sim).len();
    }
    assert_eq!(units, 32 + 18, "not everything was made");
    assert!(buildings(&mut sim).iter().all(|b| b.1.done));
}

#[test]
fn others_take_over_when_carriers_die() {
    let (mut sim, crew) = camp(4);
    sim.send(place(BuildingKind::SteelMill, HOME + vec2(150.0, 0.0)));
    run(&mut sim, 25.0);
    assert!(works(&mut sim).iter().any(|w| w.2.task == Task::Bring));
    for worker in crew {
        sim.world.get_mut::<Health>(worker).unwrap().0 = 0;
    }
    for i in 0..4 {
        let at = HOME + vec2(-20.0 + 2.0 * i as f32, 30.0);
        sim.world.spawn(base::unit(UnitKind::WORKER, 0, at, 0.0));
    }
    run(&mut sim, 240.0);
    assert!(the(&mut sim, BuildingKind::SteelMill).done);
}

#[test]
fn workers_stay_where_the_player_sends_them_until_he_says_otherwise() {
    let (mut sim, crew) = camp(4);
    sim.send(place(BuildingKind::VehicleFactory, HOME + vec2(120.0, 0.0)));
    run(&mut sim, 10.0);
    let goal = HOME + vec2(0.0, 150.0);
    sim.send(Command::Go {
        units: crew.clone(),
        goal,
        mode: Mode::Move,
    });
    run(&mut sim, 90.0);
    for (_, at, work) in works(&mut sim) {
        assert!(at.distance(goal) < 6.0, "{at}");
        assert_eq!(work.task, Task::Held);
    }
    sim.send(Command::Work {
        units: crew,
        at: None,
    });
    run(&mut sim, 240.0);
    assert!(the(&mut sim, BuildingKind::VehicleFactory).done);
}

#[test]
fn factories_wait_for_goods_and_money() {
    let (mut sim, _) = camp(6);
    let factory = (BuildingKind::VehicleFactory, 0, HOME + vec2(80.0, 0.0));
    scenario::build(&mut sim.world, &[factory]);
    // For one, and not for another.
    let price = UnitKind::TANK.def().cost.money + 6;
    let tanks = |sim: &mut Sim| {
        let all = works(sim);
        all.iter().filter(|w| w.0.kind == UnitKind::TANK).count()
    };
    sim.world.resource_mut::<Economy>().side[0].money = f64::from(price);
    sim.send(Command::Make {
        owner: 0,
        kind: UnitKind::TANK,
        count: 2,
    });
    run(&mut sim, 3.0);
    assert_eq!(the(&mut sim, BuildingKind::VehicleFactory).making, None);
    run(&mut sim, 120.0);
    assert_eq!(tanks(&mut sim), 1, "there was money for one");
    assert_eq!(side(&sim).queue.len(), 1);
    sim.world.resource_mut::<Economy>().side[0].money = f64::from(price);
    run(&mut sim, UnitKind::TANK.def().build + 5.0);
    assert_eq!(tanks(&mut sim), 2);
}

#[test]
fn the_same_economy_whatever_the_number_of_threads() {
    let result = |threads: usize| {
        let mut sim = Scenario::Skirmish.start(Settings {
            threads,
            nav_threads: threads,
            repeatable: true,
            unit_limit: 300,
        });
        sim.world.resource_mut::<Rules>().machine[0] = true;
        run(&mut sim, 150.0);
        let places: Vec<(u32, u32)> = works(&mut sim)
            .iter()
            .map(|w| (w.1.x.to_bits(), w.1.y.to_bits()))
            .collect();
        let stock: Vec<Goods> = buildings(&mut sim).iter().map(|b| b.1.stock).collect();
        (places, stock)
    };
    let one = result(1);
    assert!(one == result(5));
}

#[test]
fn the_machine_builds_up_and_attacks() {
    let mut sim = Scenario::Skirmish.start(Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 400,
    });
    let start = buildings(&mut sim).len();
    run(&mut sim, 540.0);
    // It leaves when it is strong enough, and then has a long way to go.
    for _ in 0..24 {
        if sim.world.resource::<Stats>().lost[0] > 10 {
            break;
        }
        run(&mut sim, 10.0);
    }
    let list = buildings(&mut sim);
    let own = |owner: u8| list.iter().filter(|b| b.1.owner == owner).count();
    let machine = &sim.world.resource::<Economy>().side[1];
    let stats = sim.world.resource::<Stats>();
    println!(
        "buildings {} and {}, made {:?}, money {:.0}, crew {:?}, units {:?}, lost {:?}",
        own(0),
        own(1),
        machine.made,
        machine.money,
        machine.crew,
        &stats.units[..2],
        &stats.lost[..2]
    );
    assert!(own(1) >= start / 2 + 6, "{} buildings", own(1));
    assert!(machine.made[0] > 300, "{:?}", machine.made);
    // The other side only stands there, so whatever it has lost was attacked.
    assert!(stats.lost[0] > 10, "nobody attacked");
    assert!(stats.units[1] + stats.lost[1] > 250, "{:?}", stats.units);
}

#[test]
fn trips_name_every_carrier_on_its_way() {
    use super::work::{Trip, trips};
    let mut sim = Scenario::Skirmish.start(Settings::default());
    run(&mut sim, 40.0);
    let mut list = Vec::new();
    // Until some of them happen to be on the same way.
    for _ in 0..60 {
        run(&mut sim, 1.0);
        list.clear();
        trips(&mut sim.world, &mut list);
        let mut works = sim.world.query::<&Work>();
        let on_way = works
            .iter(&sim.world)
            .filter(|w| matches!(w.task, Task::Fetch | Task::Bring | Task::Smelt))
            .count();
        let named: usize = list.iter().map(|t| usize::from(t.count)).sum();
        assert_eq!(named, on_way);
        let way = |t: &Trip| (t.owner, t.good, t.from, t.to);
        for (i, a) in list.iter().enumerate() {
            assert!(list[..i].iter().all(|b| way(a) != way(b)), "{list:?}");
        }
        if on_way > 5 && list.len() < on_way {
            break;
        }
    }
    assert!(list.iter().any(|t| t.count > 1), "{list:?}");
    let places: Vec<Vec2> = buildings(&mut sim).iter().map(|b| b.1.at).collect();
    assert!(list.iter().all(|t| places.contains(&t.to)));
}

/// Headquarters full of goods and a factory 424 m away that has none, with convoys, and one soldier but nobody who works.
fn far_apart() -> Sim {
    let (mut sim, _) = camp(0);
    let far = HOME + vec2(-300.0, 0.0);
    sim.world.resource_mut::<convoy::Convoys>().on[0] = true;
    let guard = base::unit(UnitKind::RIFLEMAN, 0, HOME + vec2(60.0, -60.0), 0.0);
    sim.world.spawn(guard);
    scenario::build(
        &mut sim.world,
        &[(BuildingKind::VehicleFactory, 0, far + vec2(0.0, 300.0))],
    );
    for mut b in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
        if b.kind == BuildingKind::Headquarters {
            b.stock = [100, 50, 20];
        }
    }
    sim
}

fn on_the_road(sim: &Sim) -> Vec<convoy::Convoy> {
    sim.world.resource::<convoy::Convoys>().runs.clone()
}

fn tally(sim: &Sim) -> convoy::Tally {
    sim.world.resource::<convoy::Convoys>().tally[0]
}

#[test]
fn a_convoy_comes_by_itself_and_is_gone_when_it_has_unloaded() {
    let mut sim = far_apart();
    let money = side(&sim).money;
    run(&mut sim, 5.0);
    assert!(!on_the_road(&sim).is_empty());
    run(&mut sim, 90.0);
    let factory = the(&mut sim, BuildingKind::VehicleFactory);
    assert_eq!(factory.stock, [36, 18, 12]);
    assert_eq!(the(&mut sim, BuildingKind::Headquarters).stock, [64, 32, 8]);
    assert!(on_the_road(&sim).is_empty());
    assert_eq!(works(&mut sim).len(), 1, "only the soldier is left");
    let tally = tally(&sim);
    // One for each good, 424 m away.
    assert_eq!((tally.trips, tally.fees), (3, 24.0));
    assert_eq!(side(&sim).money, money - 24.0);
    assert_eq!((tally.delivered, tally.lost), ([36, 18, 12], [0; 3]));
}

#[test]
fn a_lost_convoy_takes_its_goods_along_and_shuts_the_way() {
    let mut sim = far_apart();
    run(&mut sim, 6.0);
    let first = on_the_road(&sim)[0];
    sim.world.get_mut::<Health>(first.unit).unwrap().0 = 0;
    run(&mut sim, 1.0);
    let lost = tally(&sim);
    assert_eq!(lost.shot, 1);
    assert_eq!(lost.lost[first.good as usize], first.load);
    // The others that were on their way arrive, and only then does the next one leave.
    let trips = lost.trips;
    run(&mut sim, 20.0);
    assert_eq!(tally(&sim).trips, trips);
    run(&mut sim, 90.0);
    assert!(tally(&sim).trips > trips);
    let factory = the(&mut sim, BuildingKind::VehicleFactory);
    assert_eq!(factory.stock, [36, 18, 12]);
}

#[test]
fn without_money_goods_wait_unless_workers_are_to_carry_them() {
    let mut sim = far_apart();
    sim.world.resource_mut::<Economy>().side[0].money = 0.0;
    for i in 0..6 {
        let at = HOME + vec2(-20.0 + 2.0 * i as f32, 30.0);
        sim.world.spawn(base::unit(UnitKind::WORKER, 0, at, 0.0));
    }
    run(&mut sim, 60.0);
    assert_eq!(tally(&sim).trips, 0);
    assert!(tally(&sim).unpaid > 0);
    let held = &sim.world.resource::<convoy::Convoys>().held;
    assert!(held.iter().any(|h| h.why == convoy::Why::Money));
    let factory = the(&mut sim, BuildingKind::VehicleFactory);
    assert_eq!(factory.stock, [0; 3], "nobody carries it for nothing");

    let order = spend(&mut sim, convoy::Rides::Never);
    sim.send(order);
    let mut brought = 0;
    for _ in 0..33 {
        run(&mut sim, 10.0);
        let factory = the(&mut sim, BuildingKind::VehicleFactory);
        brought = factory.stock.iter().sum::<i32>();
        if brought > 20 {
            break;
        }
    }
    assert_eq!(tally(&sim).trips, 0);
    assert!(brought > 20, "{brought}");
}

/// The order that says what is spent on convoys for the factory.
fn spend(sim: &mut Sim, rides: convoy::Rides) -> Command {
    let all = buildings(sim);
    let mut all = all.iter();
    let factory = all.find(|b| b.1.kind == BuildingKind::VehicleFactory);
    Command::Works(works::Job::Convoys {
        owner: 0,
        building: factory.unwrap().0,
        rides,
    })
}

#[test]
fn a_convoy_waits_for_a_load_that_is_worth_the_fee() {
    // Steel for the factory is there, but only a little, and it wants a lot.
    let trips = |rides, seconds| {
        let mut sim = far_apart();
        for mut b in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
            if b.kind == BuildingKind::Headquarters {
                b.stock = [8, 0, 0];
            }
        }
        let order = spend(&mut sim, rides);
        sim.send(order);
        run(&mut sim, seconds);
        tally(&sim).trips
    };
    assert_eq!(trips(convoy::Rides::Usual, 12.0), 0);
    assert_eq!(
        trips(convoy::Rides::Usual, 25.0),
        1,
        "it has waited for long"
    );
    assert_eq!(trips(convoy::Rides::Swift, 12.0), 1);
    assert_eq!(trips(convoy::Rides::Full, 40.0), 0);
    assert_eq!(trips(convoy::Rides::Never, 40.0), 0);
}

#[test]
fn a_way_is_shut_for_longer_after_each_loss() {
    let mut sim = far_apart();
    let mut shut = Vec::new();
    for _ in 0..2 {
        // Until one is on the road, which is lost.
        for _ in 0..200 {
            run(&mut sim, 1.0);
            if !on_the_road(&sim).is_empty() {
                break;
            }
        }
        for run in on_the_road(&sim) {
            sim.world.get_mut::<Health>(run.unit).unwrap().0 = 0;
        }
        run(&mut sim, 1.0);
        let tick = sim.world.resource::<Nav>().tick;
        let convoys = sim.world.resource::<convoy::Convoys>();
        assert!(!convoys.graves.is_empty());
        shut.push(convoys.shut[0].until - tick);
    }
    assert!(shut[1] > shut[0] * 3 / 2, "{shut:?}");
}

#[test]
fn a_convoy_is_called_off_when_its_goods_are_gone_before_it_leaves() {
    let mut sim = far_apart();
    let money = side(&sim).money;
    while on_the_road(&sim).is_empty() {
        sim.step();
    }
    let from = on_the_road(&sim)[0].from;
    sim.world.despawn(from);
    run(&mut sim, 1.0);
    assert!(on_the_road(&sim).is_empty());
    assert_eq!(side(&sim).money, money, "the fee comes back");
}

#[test]
fn no_convoy_goes_where_the_player_wants_none() {
    let mut sim = far_apart();
    let order = spend(&mut sim, convoy::Rides::Never);
    sim.send(order);
    run(&mut sim, 20.0);
    assert_eq!(tally(&sim).trips, 0);
    let order = spend(&mut sim, convoy::Rides::Usual);
    sim.send(order);
    run(&mut sim, 20.0);
    assert_eq!(tally(&sim).trips, 3);
}
