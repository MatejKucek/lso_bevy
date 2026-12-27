//! Launch pads, satellites and their fights.

use super::super::nation::{self, perks::Perk};
use super::super::orders::Command;
use super::super::rounds::Rounds;
use super::super::terrain::Terrain;
use super::super::units::{Chassis, UnitKind};
use super::super::vision::Vision;
use super::super::weapons::Weapon;
use super::super::*;
use super::*;
use bevy::math::vec2;

const CHUNKS: IVec2 = IVec2::splat(8);
const SIDE: f32 = 1024.0;

fn start_with(threads: usize, repeatable: bool) -> Sim {
    let terrain = Terrain::from_heights(CHUNKS, |_| 20.0);
    let land = Land::new(Arc::new(terrain), Vec::new());
    let settings = Settings {
        threads,
        nav_threads: 2,
        repeatable,
        unit_limit: 0,
    };
    let mut sim = Sim::new(land, CHUNKS, settings);
    nation::advance(&mut sim, 0, &[Perk::ORBITAL_PROGRAM]);
    nation::advance(&mut sim, 1, &[Perk::ORBITAL_PROGRAM]);
    sim
}

fn start() -> Sim {
    start_with(4, true)
}

fn build(sim: &mut Sim, kind: BuildingKind, owner: u8, at: Vec2) -> Entity {
    sim.install(|world| scenario::build(world, &[(kind, owner, at)]));
    let mut all = sim.world.query::<(Entity, &Building)>();
    let mut all = all.iter(&sim.world);
    all.find(|b| b.1.at.distance(at) < 1.0).unwrap().0
}

/// A finished pad with the goods for this in it.
fn pad(sim: &mut Sim, owner: u8, at: Vec2, payload: Option<Payload>) -> Entity {
    let pad = build(sim, BuildingKind::LaunchPad, owner, at);
    let goods = payload.map_or([0; 3], |p| p.price().goods);
    sim.world.get_mut::<Building>(pad).unwrap().stock = goods;
    pad
}

fn put(sim: &mut Sim, chassis: Chassis, role: &str, owner: u8, at: Vec2) -> Entity {
    let kind = UnitKind::find(chassis, role).unwrap_or_else(|| panic!("no {chassis:?} {role}"));
    sim.world.spawn(base::unit(kind, owner, at, 0.0)).id()
}

fn order(sim: &mut Sim, job: Job) {
    sim.send(Command::Orbital(job));
    sim.step();
}

fn run(sim: &mut Sim, ticks: u32) {
    (0..ticks).for_each(|_| sim.step());
}

fn orbit(sim: &Sim) -> &Orbit {
    sim.world.resource::<Orbit>()
}

fn sat(sim: &Sim, id: u32) -> Sat {
    *orbit(sim).sat(id).expect("satellite is gone")
}

/// A satellite that comes over the map after `ticks`.
fn deploy(sim: &mut Sim, kind: SatKind, owner: u8, way: [Vec2; 2], ticks: u32) -> u32 {
    let line = line(way[0], way[1], Vec2::splat(SIDE)).unwrap();
    let mut orbit = sim.world.resource_mut::<Orbit>();
    let id = orbit.deploy(kind, owner, line);
    orbit.sats.last_mut().unwrap().phase = Phase::Away(AWAY - ticks);
    id
}

fn news(sim: &Sim, owner: u8) -> Vec<News> {
    let all = orbit(sim).news.iter();
    all.filter(|n| n.1 == owner).map(|n| n.2).collect()
}

fn money(sim: &mut Sim) -> &mut f64 {
    let economy = sim.world.resource_mut::<economy::Economy>().into_inner();
    &mut economy.side[0].money
}

fn sees(sim: &Sim, owner: u8, at: Vec2) -> bool {
    sim.world.resource::<Vision>().at(at) >> owner & 1 != 0
}

fn health(sim: &Sim, id: Entity) -> f32 {
    let health = sim.world.get::<Health>(id);
    health.map_or(0.0, |h| h.0 as f32 / HEALTH_UNIT)
}

const ACROSS: [Vec2; 2] = [vec2(200.0, 500.0), vec2(800.0, 500.0)];

#[test]
fn a_line_goes_exactly_where_it_is_drawn() {
    let map = vec2(1000.0, 2000.0);
    let (from, to) = (vec2(300.0, 400.0), vec2(500.0, 1000.0));
    let [enter, leave] = line(from, to, map).unwrap();
    let way = (to - from).normalize();
    for p in [from, to] {
        assert!((p - enter).perp_dot(way).abs() < 0.01);
    }
    assert!((leave - enter).normalize().distance(way) < 1e-5);
    assert!(enter.y.abs() < 0.01 && (leave.x - 833.333).abs() < 0.01 && leave.y == 2000.0);
    // The other way round it comes from the other side.
    let [back, out] = line(to, from, map).unwrap();
    assert!(back.distance(leave) < 0.01 && out.distance(enter) < 0.01);
    // Straight along an axis.
    let [enter, leave] = line(vec2(20.0, 700.0), vec2(20.0, 300.0), map).unwrap();
    assert_eq!((enter, leave), (vec2(20.0, 2000.0), vec2(20.0, 0.0)));
    assert!(line(from, from + 100.0, map).is_none(), "too short");
    assert!(line(vec2(-50.0, 0.0), vec2(-50.0, 900.0), map).is_none());
}

#[test]
fn a_pad_builds_with_what_is_in_it() {
    let mut sim = start();
    let payload = Payload::Sat(SatKind::Recon);
    let pad = pad(&mut sim, 0, vec2(500.0, 500.0), None);
    *money(&mut sim) = 1000.0;
    order(
        &mut sim,
        Job::Build {
            owner: 0,
            pad,
            payload,
        },
    );
    assert_eq!(*money(&mut sim), 700.0);
    order(
        &mut sim,
        Job::Build {
            owner: 0,
            pad,
            payload,
        },
    );
    assert_eq!(news(&sim, 0), [News::Refused(No::Busy)]);
    run(&mut sim, 100);
    assert_eq!(
        orbit(&sim).pads[0].share,
        0.0,
        "it has nothing to build with"
    );
    // Half of the steel lets it do half of the work.
    sim.world.get_mut::<Building>(pad).unwrap().stock = [15, 100, 100];
    run(&mut sim, 1200);
    let share = orbit(&sim).pads[0].share;
    assert!((share - 0.5).abs() < 0.01, "{share}");
    let b = *sim.world.get::<Building>(pad).unwrap();
    assert_eq!((b.stock, b.owes), ([0, 92, 80], [15, 7, 20]));
    sim.world.get_mut::<Building>(pad).unwrap().stock[0] = 40;
    run(&mut sim, 601);
    assert!(orbit(&sim).pads[0].is_ready());
    let b = *sim.world.get::<Building>(pad).unwrap();
    assert_eq!((b.stock, b.owes), ([25, 85, 60], [0; 3]));
    assert_eq!(news(&sim, 0).last(), Some(&News::Ready(payload)));
    // The money comes back, the goods do not.
    order(&mut sim, Job::Cancel { owner: 0, pad });
    assert_eq!(*money(&mut sim), 1000.0);
    assert!(orbit(&sim).pads.is_empty() && orbit(&sim).is_idle());
    // Only the owner has a say.
    order(
        &mut sim,
        Job::Build {
            owner: 1,
            pad,
            payload,
        },
    );
    assert_eq!(news(&sim, 1), [News::Refused(No::Pad)]);
}

#[test]
fn a_pad_takes_a_second_of_work_for_a_second() {
    let mut sim = start();
    let payload = Payload::Interceptor;
    let pad = pad(&mut sim, 0, vec2(500.0, 500.0), Some(payload));
    *money(&mut sim) = 1000.0;
    order(
        &mut sim,
        Job::Build {
            owner: 0,
            pad,
            payload,
        },
    );
    run(&mut sim, 45 * 20 - 2);
    assert!(!orbit(&sim).pads[0].is_ready());
    sim.step();
    assert!(orbit(&sim).pads[0].is_ready());
}

#[test]
fn trucks_bring_only_what_is_ordered() {
    let mut sim = start();
    let store = build(&mut sim, BuildingKind::Storage, 0, vec2(300.0, 500.0));
    sim.world.get_mut::<Building>(store).unwrap().stock = [200; 3];
    let pad = pad(&mut sim, 0, vec2(500.0, 500.0), None);
    for i in 0..4 {
        let at = vec2(380.0, 440.0 + 30.0 * i as f32);
        sim.world.spawn(base::unit(UnitKind::TRUCK, 0, at, 0.0));
    }
    run(&mut sim, 600);
    assert_eq!(sim.world.get::<Building>(pad).unwrap().stock, [0; 3]);
    *money(&mut sim) = 1000.0;
    let payload = Payload::Sat(SatKind::Laser);
    order(
        &mut sim,
        Job::Build {
            owner: 0,
            pad,
            payload,
        },
    );
    for _ in 0..4000 {
        sim.step();
        if orbit(&sim).pads[0].is_ready() {
            break;
        }
    }
    assert!(orbit(&sim).pads[0].is_ready());
    run(&mut sim, 600);
    let left = sim.world.get::<Building>(pad).unwrap().stock;
    assert_eq!(left, [0; 3], "nothing is brought too much");
    assert_eq!(
        sim.world.get::<Building>(store).unwrap().stock,
        [150, 180, 100]
    );
}

#[test]
fn it_takes_research_and_money() {
    let mut sim = start();
    let payload = Payload::Interceptor;
    let mine = pad(&mut sim, 0, vec2(500.0, 500.0), None);
    let theirs = pad(&mut sim, 2, vec2(700.0, 500.0), None);
    *money(&mut sim) = 100.0;
    order(
        &mut sim,
        Job::Build {
            owner: 0,
            pad: mine,
            payload,
        },
    );
    order(
        &mut sim,
        Job::Build {
            owner: 2,
            pad: theirs,
            payload,
        },
    );
    assert_eq!(news(&sim, 0), [News::Refused(No::Money)]);
    assert_eq!(news(&sim, 2), [News::Refused(No::Research)]);
    assert!(orbit(&sim).pads.is_empty());
}

/// Has a pad with this on it, ready to go.
fn ready(sim: &mut Sim, owner: u8, at: Vec2, payload: Payload) -> Entity {
    let pad = pad(sim, owner, at, None);
    sim.world.resource_mut::<Orbit>().pads.push(Pad {
        id: pad,
        owner,
        payload,
        share: 1.0,
        used: [0; 3],
        paid: 0,
    });
    pad
}

#[test]
fn a_rocket_takes_a_satellite_up_and_it_passes_on_its_line() {
    let mut sim = start();
    let recon = Payload::Sat(SatKind::Recon);
    let pad = ready(&mut sim, 0, vec2(500.0, 200.0), recon);
    let [from, to] = ACROSS;
    let launch = Job::Launch {
        owner: 0,
        pad,
        from,
        to,
    };
    order(
        &mut sim,
        Job::Launch {
            owner: 0,
            pad,
            from,
            to: from + 50.0,
        },
    );
    assert_eq!(news(&sim, 0), [News::Refused(No::Line)]);
    order(&mut sim, launch);
    let id = orbit(&sim).sats[0].id;
    let Phase::Climbs(number) = sat(&sim, id).phase else {
        panic!("it does not climb");
    };
    assert!(orbit(&sim).pads.is_empty(), "the pad is free again");
    // Everybody is told once, whether he has an uplink or not.
    assert_eq!(news(&sim, EVERYBODY), [News::Launch(0)]);
    let mut last = 0.0;
    let mut ticks = 1;
    while let Some(at) = sim.world.resource::<Rounds>().place(number) {
        assert!(at.xz() == vec2(500.0, 200.0) && at.y > last);
        last = at.y;
        ticks += 1;
        sim.step();
    }
    assert!((ticks as f32 / 20.0 - 14.4).abs() < 0.2, "{ticks}");
    assert!(sim.world.resource::<Events>().bursts.is_empty());
    assert_eq!(news(&sim, 0).last(), Some(&News::InOrbit(SatKind::Recon)));
    let mut away = 0;
    while sat(&sim, id).at(1.0).is_none() {
        sim.step();
        away += 1;
    }
    assert_eq!(away, FIRST);
    let mut pass = 0;
    while let Some(at) = sat(&sim, id).at(1.0) {
        let goal = vec2(SIDE * pass as f32 / PASS as f32, 500.0);
        assert!(at.distance(goal) < 0.01);
        sim.step();
        pass += 1;
    }
    assert_eq!(pass, PASS);
    // Another line only counts from the next pass on.
    run(&mut sim, AWAY);
    let (from, to) = (vec2(700.0, 900.0), vec2(700.0, 300.0));
    order(
        &mut sim,
        Job::Track {
            owner: 0,
            sat: id,
            from,
            to,
        },
    );
    run(&mut sim, 50);
    assert_eq!(sat(&sim, id).at(1.0).unwrap().y, 500.0);
    run(&mut sim, PASS + AWAY - 40);
    assert_eq!(sat(&sim, id).at(1.0).unwrap().x, 700.0);
}

#[test]
fn a_pass_is_seen_only_with_an_uplink() {
    let mut sim = start();
    let far = vec2(900.0, 500.0);
    let pad = pad(&mut sim, 0, vec2(100.0, 100.0), None);
    deploy(&mut sim, SatKind::Laser, 0, ACROSS, 100);
    run(&mut sim, 90);
    assert!(!sees(&sim, 0, far));
    // The disc reaches 1000 m to each side.
    run(&mut sim, 30);
    assert!(sees(&sim, 0, far) && !sees(&sim, 1, far));
    sim.world.despawn(pad);
    run(&mut sim, 10);
    assert!(!sees(&sim, 0, far));
    assert_eq!(news(&sim, 0), [News::Uplink(false)]);
    let id = orbit(&sim).sats[0].id;
    order(
        &mut sim,
        Job::Burn {
            owner: 0,
            sat: id,
            at: far,
            to: None,
        },
    );
    assert_eq!(news(&sim, 0).last(), Some(&News::Refused(No::Uplink)));
    super::tests::pad(&mut sim, 0, vec2(100.0, 300.0), None);
    run(&mut sim, 10);
    assert!(sees(&sim, 0, far));
    assert_eq!(news(&sim, 0).last(), Some(&News::Uplink(true)));
}

#[test]
fn a_laser_burns_one_place_in_each_pass() {
    let mut sim = start();
    pad(&mut sim, 0, vec2(100.0, 100.0), None);
    let at = vec2(700.0, 500.0);
    let tank = put(&mut sim, Chassis::Tank, "Tank gun", 1, at + vec2(20.0, 0.0));
    let beside = put(&mut sim, Chassis::Tank, "Tank gun", 1, at + vec2(60.0, 0.0));
    let own = put(&mut sim, Chassis::Truck, "Cargo", 0, at - vec2(20.0, 0.0));
    let house = build(&mut sim, BuildingKind::Storage, 1, at + vec2(0.0, 45.0));
    let (full, before) = (health(&sim, beside), health(&sim, house));
    let id = deploy(&mut sim, SatKind::Laser, 0, ACROSS, 40);
    order(
        &mut sim,
        Job::Burn {
            owner: 0,
            sat: id,
            at,
            to: None,
        },
    );
    let line = sat(&sim, id).line;
    let eta = sat(&sim, id).eta(at, &line).unwrap();
    let mut waited = 0;
    while sat(&sim, id).beam.is_none() {
        sim.step();
        waited += 1;
        assert!(waited < 200);
    }
    assert!(eta.abs_diff(waited) <= 1, "{eta} {waited}");
    run(&mut sim, BURN);
    assert!(sat(&sim, id).beam.is_none() && sat(&sim, id).task.is_none());
    assert_eq!(health(&sim, tank), 0.0);
    assert_eq!(health(&sim, beside), full);
    assert!(health(&sim, own) > 0.0, "own forces are never hurt");
    assert_eq!(health(&sim, house), (before - BURN as f32 * HEAT).max(0.0));
    // A second place has to wait for the next pass, and it may choose from where it comes.
    let to = Some(at + vec2(0.0, 300.0));
    order(
        &mut sim,
        Job::Burn {
            owner: 0,
            sat: id,
            at,
            to,
        },
    );
    run(&mut sim, PASS);
    assert!(sat(&sim, id).task.is_some() && sat(&sim, id).beam.is_none());
    run(&mut sim, AWAY);
    assert!(sat(&sim, id).task.is_none());
    assert_eq!(sat(&sim, id).line, [vec2(700.0, 0.0), vec2(700.0, SIDE)]);
}

#[test]
fn a_laser_that_never_gets_there_says_so() {
    let map = Vec2::splat(8000.0);
    let line = |y: f32| line(vec2(0.0, y), vec2(4000.0, y), map).unwrap();
    let mut orbit = Orbit::default();
    orbit.deploy(SatKind::Laser, 0, line(1000.0));
    let mut sat = orbit.sats[0];
    let at = vec2(4000.0, 3000.0);
    assert_eq!(sat.eta(at, &sat.line), None);
    // Straight above it the satellite is after half of the pass, and within reach 150 ticks before.
    assert_eq!(sat.eta(at, &line(3000.0)), Some(FIRST + 450));
    sat.phase = Phase::Pass(1000);
    sat.line = line(3000.0);
    assert_eq!(sat.eta(at, &sat.line), Some(200 + AWAY + 450));
    sat.phase = Phase::Pass(500);
    assert_eq!(sat.eta(at, &sat.line), Some(1));
}

#[test]
fn warheads_come_down_where_they_are_sent() {
    let mut sim = start();
    pad(&mut sim, 0, vec2(100.0, 100.0), None);
    let id = deploy(&mut sim, SatKind::Platform, 0, ACROSS, 60);
    let at = vec2(777.0, 801.0);
    let foe = put(&mut sim, Chassis::Tank, "Tank gun", 1, at);
    order(
        &mut sim,
        Job::Strike {
            owner: 0,
            sat: id,
            at,
        },
    );
    run(&mut sim, 50);
    assert!(
        sat(&sim, id).ammo == 8 && sat(&sim, id).task.is_some(),
        "it waits for the pass"
    );
    run(&mut sim, 12);
    assert_eq!((sat(&sim, id).ammo, sat(&sim, id).task), (7, None));
    let mut hit = None;
    for _ in 0..200 {
        sim.step();
        if let Some(burst) = sim.world.resource::<Events>().bursts.first() {
            hit = Some(*burst);
            break;
        }
    }
    let hit = hit.unwrap();
    assert_eq!(
        (hit.at.xz(), hit.weapon, hit.shot_down),
        (at, Weapon::Icbm, false)
    );
    assert_eq!(health(&sim, foe), 0.0);
    // The next one takes ten seconds.
    let started = sim.tick;
    order(
        &mut sim,
        Job::Strike {
            owner: 0,
            sat: id,
            at,
        },
    );
    while sat(&sim, id).ammo == 7 {
        sim.step();
    }
    assert!(sim.tick - started < RELOAD && sat(&sim, id).reload == RELOAD);
    sim.world.resource_mut::<Orbit>().sats[0].ammo = 0;
    order(
        &mut sim,
        Job::Strike {
            owner: 0,
            sat: id,
            at,
        },
    );
    assert_eq!(news(&sim, 0), [News::Refused(No::Ammo)]);
}

#[test]
fn far_warheads_fly_level_first() {
    assert_eq!(descent(100.0), DROP);
    assert!((descent(30_000.0) - 20.0).abs() < 1e-3);
    assert_eq!((fallen(12.0), fallen(DROP), fallen(0.0)), (1.0, 1.0, 0.0));
    assert!(fallen(2.0) < 0.6 && fallen(2.0) > 0.3);
}

#[test]
fn hunters_shoot_first_and_ram_last() {
    let mut sim = start();
    pad(&mut sim, 0, vec2(100.0, 100.0), None);
    let hunter = deploy(&mut sim, SatKind::Hunter, 0, ACROSS, 2000);
    let own = deploy(&mut sim, SatKind::Recon, 0, ACROSS, 2000);
    let prey = deploy(&mut sim, SatKind::Recon, 1, ACROSS, 2000);
    order(
        &mut sim,
        Job::Attack {
            owner: 0,
            sat: hunter,
            target: own,
        },
    );
    assert_eq!(news(&sim, 0), [News::Refused(No::Target)]);
    order(
        &mut sim,
        Job::Attack {
            owner: 0,
            sat: hunter,
            target: prey,
        },
    );
    order(
        &mut sim,
        Job::Attack {
            owner: 0,
            sat: hunter,
            target: prey,
        },
    );
    assert_eq!(news(&sim, 0).last(), Some(&News::Refused(No::Busy)));
    run(&mut sim, MISSILE - 2);
    assert!(orbit(&sim).sat(prey).is_none());
    assert_eq!((sat(&sim, hunter).ammo, sat(&sim, hunter).task), (3, None));
    assert_eq!(news(&sim, 1), [News::Lost(SatKind::Recon)]);
    assert_eq!(news(&sim, 0).last(), Some(&News::Destroyed(SatKind::Recon)));
    // Left alone it goes for the most dangerous one, and nobody is shot at twice.
    let recon = deploy(&mut sim, SatKind::Recon, 1, ACROSS, 2000);
    let platform = deploy(&mut sim, SatKind::Platform, 1, ACROSS, 2000);
    let second = deploy(&mut sim, SatKind::Hunter, 0, ACROSS, 2000);
    for sat in [hunter, second] {
        order(
            &mut sim,
            Job::Auto {
                owner: 0,
                sat,
                on: true,
            },
        );
    }
    let after = |sim: &Sim, id: u32| match sat(sim, id).task {
        Some(Task::Attack { target, ram, .. }) => (target, ram),
        _ => panic!("it does nothing"),
    };
    assert_eq!(after(&sim, hunter), (platform, false));
    assert_eq!(after(&sim, second), (recon, false));
    // Peace calls it off.
    sim.world
        .resource_mut::<Relations>()
        .set(0, 1, nation::relations::Stance::Peace);
    run(&mut sim, MISSILE + 10);
    assert!(orbit(&sim).sat(platform).is_some() && orbit(&sim).sat(recon).is_some());
    sim.world
        .resource_mut::<Relations>()
        .set(0, 1, nation::relations::Stance::War);
    // Without missiles it goes itself, but only if it is told to.
    for sat in &mut sim.world.resource_mut::<Orbit>().sats {
        (sat.ammo, sat.task) = (0, None);
    }
    run(&mut sim, 10);
    assert_eq!(sat(&sim, hunter).task, None);
    order(
        &mut sim,
        Job::Attack {
            owner: 0,
            sat: hunter,
            target: platform,
        },
    );
    assert_eq!(after(&sim, hunter), (platform, true));
    run(&mut sim, RAM);
    assert!(orbit(&sim).sat(platform).is_none() && orbit(&sim).sat(hunter).is_none());
}

#[test]
fn rockets_supply_and_destroy() {
    let mut sim = start();
    let near = vec2(200.0, 200.0);
    let first = ready(&mut sim, 0, near, Payload::Ammo(SatKind::Platform));
    let second = ready(&mut sim, 0, near + vec2(200.0, 0.0), Payload::Interceptor);
    let own = deploy(&mut sim, SatKind::Platform, 0, ACROSS, 2000);
    let foe = deploy(&mut sim, SatKind::Laser, 1, ACROSS, 30);
    sim.world.resource_mut::<Orbit>().sats[0].ammo = 1;
    order(
        &mut sim,
        Job::LaunchAt {
            owner: 0,
            pad: first,
            target: foe,
        },
    );
    assert_eq!(news(&sim, 0), [News::Refused(No::Target)]);
    // What is on the other side cannot be reached from here.
    order(
        &mut sim,
        Job::LaunchAt {
            owner: 0,
            pad: second,
            target: foe,
        },
    );
    assert_eq!(news(&sim, 0).len(), 2);
    run(&mut sim, 30);
    order(
        &mut sim,
        Job::LaunchAt {
            owner: 0,
            pad: first,
            target: own,
        },
    );
    order(
        &mut sim,
        Job::LaunchAt {
            owner: 0,
            pad: second,
            target: foe,
        },
    );
    assert_eq!(orbit(&sim).climbs.len(), 2);
    run(&mut sim, 280);
    assert!(sat(&sim, own).ammo == 1 && orbit(&sim).sat(foe).is_some());
    run(&mut sim, 15);
    assert_eq!(sat(&sim, own).ammo, 8);
    assert!(orbit(&sim).sat(foe).is_none() && orbit(&sim).climbs.is_empty());
    assert_eq!(news(&sim, 1), [News::Lost(SatKind::Laser)]);
    let last = &news(&sim, 0)[2..];
    assert!(last.contains(&News::Supplied(SatKind::Platform)));
    assert!(last.contains(&News::Destroyed(SatKind::Laser)));
}

#[test]
fn a_rocket_can_be_shot_down() {
    let mut sim = start();
    let at = vec2(500.0, 500.0);
    let recon = Payload::Sat(SatKind::Recon);
    let pad = ready(&mut sim, 0, at, recon);
    // Somebody who sees it start, but cannot follow it into orbit.
    for i in 0..6 {
        let place = at + vec2(150.0, 40.0 * i as f32 - 100.0);
        build(&mut sim, BuildingKind::AntiAir, 1, place);
    }
    let full = health(&sim, pad);
    let [from, to] = ACROSS;
    order(
        &mut sim,
        Job::Launch {
            owner: 0,
            pad,
            from,
            to,
        },
    );
    let mut bursts = Vec::new();
    for _ in 0..300 {
        sim.step();
        let events = sim.world.resource::<Events>();
        bursts.extend(
            events
                .bursts
                .iter()
                .filter(|b| b.weapon == Weapon::SpaceRocket)
                .copied(),
        );
    }
    assert!(orbit(&sim).sats.is_empty());
    assert_eq!(news(&sim, 0), [News::Lost(SatKind::Recon)]);
    assert!(bursts.len() == 1 && bursts[0].shot_down);
    assert_eq!(health(&sim, pad), full, "there is no warhead in it");
}

#[test]
fn whoever_has_no_pad_goes_on_flying() {
    let mut sim = start();
    let id = deploy(&mut sim, SatKind::Platform, 0, ACROSS, 20);
    sim.world.resource_mut::<Orbit>().sats[0].task = Some(Task::Strike(vec2(500.0, 500.0)));
    run(&mut sim, 60);
    assert!(sat(&sim, id).task.is_some() && sat(&sim, id).at(1.0).is_some());
    pad(&mut sim, 0, vec2(100.0, 100.0), None);
    run(&mut sim, 2);
    assert!(
        sat(&sim, id).task.is_none(),
        "what it has been told has waited"
    );
}

/// A bit of everything, and what is left of it.
fn battle(threads: usize, repeatable: bool) -> Vec<i32> {
    let mut sim = start_with(threads, repeatable);
    pad(&mut sim, 0, vec2(100.0, 100.0), None);
    let theirs = ready(&mut sim, 1, vec2(900.0, 900.0), Payload::Interceptor);
    for i in 0..40 {
        let at = vec2(400.0 + 20.0 * (i % 8) as f32, 600.0 + 20.0 * (i / 8) as f32);
        put(&mut sim, Chassis::Car, "AA", (i % 2) as u8, at);
    }
    let laser = deploy(&mut sim, SatKind::Laser, 0, ACROSS, 10);
    let platform = deploy(&mut sim, SatKind::Platform, 0, ACROSS, 10);
    let at = vec2(450.0, 640.0);
    order(
        &mut sim,
        Job::Burn {
            owner: 0,
            sat: laser,
            at,
            to: None,
        },
    );
    order(
        &mut sim,
        Job::Strike {
            owner: 0,
            sat: platform,
            at: at + 250.0,
        },
    );
    run(&mut sim, 20);
    order(
        &mut sim,
        Job::LaunchAt {
            owner: 1,
            pad: theirs,
            target: platform,
        },
    );
    run(&mut sim, 400);
    let mut all = sim.world.query::<(&Unit, &Health)>();
    let mut left: Vec<i32> = all.iter(&sim.world).map(|(_, h)| h.0).collect();
    left.push(orbit(&sim).sats.len() as i32);
    left
}

#[test]
fn it_is_the_same_on_any_number_of_threads() {
    let one = battle(1, true);
    assert!(one.len() < 41 && one.len() > 1);
    assert_eq!(one, battle(6, true));
    // Finding ways on other threads does not get in its way.
    assert!(battle(6, false).len() < 41);
}
