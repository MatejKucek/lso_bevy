//! The match of the world: who plays whom, what the states say to each other, and trade between them.

use super::super::base::Rules;
use super::super::orders::Command;
use super::super::outcome::{self, Seat, Setup};
use super::super::scenario;
use super::super::states::{self, Tier};
use super::super::terrain::Terrain;
use super::super::units::TICKS;
use super::super::works::barter::{Barter, Means};
use super::super::*;
use super::regard::{self, Ask, Event, FEARED, Regards};
use super::*;
use bevy::math::vec2;
use std::sync::Arc;

const CHUNKS: IVec2 = IVec2::splat(6);
const HOME: Vec2 = vec2(384.0, 384.0);

fn setup() -> Setup {
    let who = states::find("Poland").expect("a state");
    Setup::of_the_world(who, outcome::WORLD)
}

/// The states of the world on a small plain, without their bases and without the machine.
fn world() -> Sim {
    world_of(CHUNKS)
}

fn world_of(chunks: IVec2) -> Sim {
    let land = Land::new(Arc::new(Terrain::plain(chunks, 9.0)), Vec::new());
    let settings = Settings {
        threads: 4,
        nav_threads: 2,
        repeatable: true,
        unit_limit: 500,
    };
    let mut sim = Sim::new(land, chunks, settings);
    let setup = setup();
    sim.world.insert_resource(Regards::new(&setup));
    sim.world.insert_resource(Barter::default());
    sim.world.insert_resource(setup.relations());
    for side in &mut sim.world.resource_mut::<Economy>().side {
        (side.money, side.people) = (1000.0, 100.0);
    }
    sim
}

fn run(sim: &mut Sim, seconds: f32) {
    (0..(seconds * TICKS) as u32).for_each(|_| sim.step());
}

fn order(sim: &mut Sim, job: Job) {
    sim.send(Command::Nation(job));
    sim.step();
}

fn regards(sim: &mut Sim) -> Mut<'_, Regards> {
    sim.world.resource_mut::<Regards>()
}

fn stance(sim: &Sim, a: u8, b: u8) -> Stance {
    sim.world.resource::<Relations>().stance(a, b)
}

fn money(sim: &Sim, owner: usize) -> i32 {
    sim.world.resource::<Economy>().side[owner].money.round() as i32
}

/// Three computer players near each other, the second far stronger than the first.
fn neighbours(sim: &mut Sim) -> [u8; 3] {
    let mut r = regards(sim);
    let mut near: Vec<u8> = (2..OWNERS as u8).collect();
    near.sort_by(|a, b| r.distance(1, *a).total_cmp(&r.distance(1, *b)));
    let all = [1, near[0], near[1]];
    for (owner, power) in all.into_iter().zip([1000.0, 50_000.0, 1000.0]) {
        r.power[owner as usize] = power;
    }
    all
}

#[test]
fn every_state_can_be_played() {
    for state in &states::ALL {
        let setup = Setup::of_the_world(state, outcome::WORLD);
        assert_eq!(setup.state(0).map(|s| s.name), Some(state.name));
        assert_eq!(setup.seats[0], Seat::Player);
        let people = setup.seats.iter().filter(|s| **s == Seat::Player);
        assert_eq!(people.count(), 1, "{}", state.name);
        let mut names: Vec<&str> = (0..OWNERS)
            .filter_map(|o| setup.state(o).map(|s| s.name))
            .collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), OWNERS, "{}", state.name);
        assert!(setup.can_start());
    }
}

#[test]
fn one_can_change_ones_mind_about_whom_to_play() {
    let mut setup = setup();
    for name in ["Japan", "Chad", "United States", "Poland"] {
        let Some(state) = states::find(name) else {
            continue;
        };
        setup.play(state);
        assert_eq!(setup.state(0).map(|s| s.name), Some(state.name));
        let empty = setup.seats.iter().filter(|s| **s == Seat::Empty);
        let people = setup.seats.iter().filter(|s| **s == Seat::Player);
        assert_eq!((empty.count(), people.count()), (0, 1), "{name}");
    }
}

#[test]
fn everybody_begins_at_peace_and_great_powers_have_more() {
    let relations = setup().relations();
    for a in 0..OWNERS as u8 {
        for b in (0..OWNERS as u8).filter(|b| *b != a) {
            assert_eq!(relations.stance(a, b), Stance::Peace);
        }
    }
    let [small, middle, great] = [Tier::Small, Tier::Middle, Tier::Great].map(Tier::start);
    for (less, more) in [(&small, &middle), (&middle, &great)] {
        assert!(less.money < more.money && less.people < more.people);
        assert!(less.army < more.army && less.limit < more.limit && less.wealth < more.wealth);
    }
}

#[test]
fn only_the_weak_give_way_to_a_threat() {
    let mut sim = world();
    let [weak, strong, _] = neighbours(&mut sim);
    let before = regards(&mut sim).value(weak, strong);
    order(&mut sim, Job::Threaten { owner: strong, to: weak });
    let tick = sim.world.resource::<Nav>().tick;
    let r = regards(&mut sim);
    assert!(r.is_cowed(weak, strong, tick));
    assert!(r.value(weak, strong) < before);
    let threats = |r: &Regards| {
        let is = |e: &&(u32, Event)| matches!(e.1, Event::Threat { .. });
        r.events.iter().filter(is).count()
    };
    assert_eq!(threats(&r), 1);
    // The same again so soon is only noise.
    order(&mut sim, Job::Threaten { owner: strong, to: weak });
    assert_eq!(threats(&regards(&mut sim)), 1);
    // The other way round it is a reason for war.
    order(&mut sim, Job::Threaten { owner: weak, to: strong });
    let r = regards(&mut sim);
    assert!(!r.is_cowed(strong, weak, tick));
    assert!(r.has_reason(strong, weak, tick));
    assert!(r.tension > 0.0);
}

#[test]
fn money_that_was_asked_for_is_paid_or_refused() {
    let mut sim = world();
    let [weak, strong, other] = neighbours(&mut sim);
    let ask = Ask::Pay { money: 400 };
    for (to, yes) in [(weak, true), (other, false)] {
        let owner = strong;
        order(&mut sim, Job::Ask { owner, to, ask });
        let by = strong;
        order(&mut sim, Job::Reply { owner: to, by, yes });
    }
    assert_eq!(money(&sim, weak as usize), 600);
    assert_eq!(money(&sim, other as usize), 1000);
    assert_eq!(money(&sim, strong as usize), 1400);
    let tick = sim.world.resource::<Nav>().tick;
    let r = regards(&mut sim);
    assert!(r.has_reason(strong, other, tick));
    assert!(r.asks.is_empty());
}

#[test]
fn silence_is_a_no() {
    let mut sim = world();
    let [weak, strong, _] = neighbours(&mut sim);
    let ask = Ask::Pay { money: 400 };
    order(&mut sim, Job::Ask { owner: strong, to: weak, ask });
    assert!(regards(&mut sim).asked(strong, weak).is_some());
    run(&mut sim, regard::STANDS as f32 / TICKS + 2.0);
    let r = regards(&mut sim);
    assert!(r.asked(strong, weak).is_none());
    let refused = |e: &(u32, Event)| matches!(e.1, Event::Tribute { paid: false, .. });
    assert!(r.events.iter().any(refused));
    assert_eq!(money(&sim, weak as usize), 1000);
}

#[test]
fn research_is_swapped_and_sold() {
    let mut sim = world();
    let [a, b, c] = neighbours(&mut sim);
    let firsts: Vec<Perk> = Perk::all()
        .filter(|p| p.before().into_iter().next().is_none() && p.def().rival.is_none())
        .take(2)
        .collect();
    let [one, two] = firsts[..] else {
        panic!("there are first steps");
    };
    advance(&mut sim, a, &[one]);
    advance(&mut sim, b, &[two]);
    let ask = Ask::Swap { give: one, take: two };
    order(&mut sim, Job::Ask { owner: a, to: b, ask });
    order(&mut sim, Job::Reply { owner: b, by: a, yes: true });
    run(&mut sim, 0.2);
    let ask = Ask::Buy { perk: one, money: 300 };
    order(&mut sim, Job::Ask { owner: c, to: a, ask });
    order(&mut sim, Job::Reply { owner: a, by: c, yes: true });
    run(&mut sim, 0.2);
    let nations = sim.world.resource::<Nations>();
    let has = |o: u8, perk| nations.side[o as usize].has(perk);
    assert!(has(a, two) && has(b, one), "swapped");
    assert!(has(c, one), "sold");
    assert_eq!([money(&sim, a as usize), money(&sim, c as usize)], [1300, 700]);
}

#[test]
fn a_second_gift_brings_less() {
    let mut sim = world();
    let [a, b, _] = neighbours(&mut sim);
    let mut last = regards(&mut sim).value(a, b);
    let mut brought = Vec::new();
    for _ in 0..2 {
        let (money, people) = (300, 0);
        order(&mut sim, Job::Give { owner: a, to: b, money, people });
        let now = regards(&mut sim).value(a, b);
        brought.push(now - last);
        last = now;
    }
    assert!(brought[0] > 5.0 && brought[1] < brought[0], "{brought:?}");
    assert_eq!(money(&sim, b as usize), 1600);
}

#[test]
fn allies_join_a_war_and_a_person_is_called() {
    let mut sim = world();
    let [a, b, c] = neighbours(&mut sim);
    let mut relations = sim.world.resource_mut::<Relations>();
    relations.set(a, c, Stance::Allied);
    relations.set(a, 0, Stance::Allied);
    order(&mut sim, Job::War { owner: b, on: a });
    assert_eq!(stance(&sim, b, a), Stance::War);
    assert_eq!(stance(&sim, b, c), Stance::War);
    assert_eq!(stance(&sim, b, 0), Stance::Peace);
    assert_eq!(regards(&mut sim).called(0, b), Some(a));
    // Whoever does not come is no ally any more.
    run(&mut sim, 95.0);
    assert_eq!(stance(&sim, a, 0), Stance::Peace);
    assert_eq!(regards(&mut sim).called(0, b), None);
}

#[test]
fn war_at_random_costs_friends() {
    let mut sim = world();
    let [a, b, _] = neighbours(&mut sim);
    let others = |r: &Regards| {
        let rest = (0..OWNERS as u8).filter(|o| ![a, b].contains(o));
        rest.map(|o| r.value(b, o)).sum::<f32>()
    };
    let before = others(&regards(&mut sim));
    order(&mut sim, Job::War { owner: b, on: a });
    assert!(others(&regards(&mut sim)) < before - 100.0);
}

#[test]
fn far_powers_frighten_less() {
    let mut sim = world();
    let [weak, strong, _] = neighbours(&mut sim);
    let relations = setup().relations();
    let r = regards(&mut sim);
    let far = (1..OWNERS as u8)
        .max_by(|a, b| r.distance(*a, weak).total_cmp(&r.distance(*b, weak)))
        .expect("somebody");
    assert!(r.fear(&relations, strong, weak) > FEARED);
    assert!(r.reaches(far, weak) < r.reaches(strong, weak));
}

/// A store of one who has steel and one of somebody who wants it.
fn stores(sim: &mut Sim) {
    stores_at(sim, HOME - vec2(120.0, 0.0), HOME + vec2(120.0, 0.0));
}

fn stores_at(sim: &mut Sim, seller: Vec2, buyer: Vec2) {
    for (owner, at) in [(1u8, seller), (2, buyer)] {
        scenario::build(&mut sim.world, &[(BuildingKind::Storage, owner, at)]);
    }
    for mut b in sim.world.query::<&mut Building>().iter_mut(&mut sim.world) {
        b.stock = if b.owner == 1 { [100, 0, 0] } else { [0; 3] };
        (b.care.buy, b.care.sell) = ([0; 3], [0; 3]);
    }
    let tick = sim.world.resource::<Nav>().tick;
    let mut barter = sim.world.resource_mut::<Barter>();
    barter.want(tick, 1, Good::Steel, -40);
    barter.want(tick, 2, Good::Steel, 40);
}

fn steel(sim: &mut Sim, owner: u8) -> i32 {
    let mut all = sim.world.query::<&Building>();
    let own = all.iter(&sim.world).filter(|b| b.owner == owner);
    own.map(|b| b.stock[0]).sum()
}

#[test]
fn who_has_too_much_sells_to_who_has_too_little() {
    let mut sim = world();
    regards(&mut sim).move_by(1, 2, 200.0);
    stores(&mut sim);
    run(&mut sim, 7.0);
    let hauls = &sim.world.resource::<Barter>().hauls;
    assert_eq!(hauls.len(), 1);
    assert_eq!((hauls[0].load, hauls[0].means), (40, Means::Truck));
    // Paid at once, but the seller has it only when the goods are there.
    assert!(money(&sim, 2) < 1000);
    assert_eq!(money(&sim, 1), 1000);
    run(&mut sim, 70.0);
    assert_eq!([steel(&mut sim, 1), steel(&mut sim, 2)], [60, 40]);
    assert_eq!(money(&sim, 1) + money(&sim, 2), 2000);
    assert!(money(&sim, 1) > 1000);
    let barter = sim.world.resource::<Barter>();
    assert!(barter.hauls.is_empty());
    assert_eq!((barter.brought, barter.lost), ([40, 0, 0], 0));
}

#[test]
fn far_goods_come_through_the_air() {
    for (far, means) in [(8500.0, Means::Helicopter), (12_000.0, Means::Plane)] {
        let mut sim = world_of(IVec2::new(100, 3));
        regards(&mut sim).move_by(1, 2, 200.0);
        let seller = vec2(300.0, 192.0);
        stores_at(&mut sim, seller, seller + vec2(far, 0.0));
        run(&mut sim, 7.0);
        let hauls = &sim.world.resource::<Barter>().hauls;
        assert_eq!(hauls.len(), 1, "{means:?}");
        assert_eq!(hauls[0].means, means);
        // There and back again.
        let mut seconds = 7;
        while !sim.world.resource::<Barter>().hauls.is_empty() && seconds < 900 {
            run(&mut sim, 5.0);
            seconds += 5;
        }
        println!("{means:?}: {seconds} s");
        assert_eq!([steel(&mut sim, 1), steel(&mut sim, 2)], [60, 40], "{means:?}");
        let barter = sim.world.resource::<Barter>();
        assert_eq!((barter.brought[means as usize], barter.lost), (40, 0));
        assert!(barter.hauls.is_empty(), "{means:?}");
        assert_eq!(sim.world.query::<&Unit>().iter(&sim.world).count(), 0);
    }
}

#[test]
fn nobody_trades_with_who_he_cannot_stand() {
    let mut sim = world();
    regards(&mut sim).move_by(1, 2, -200.0);
    stores(&mut sim);
    run(&mut sim, 15.0);
    assert!(sim.world.resource::<Barter>().hauls.is_empty());
    assert_eq!(steel(&mut sim, 1), 100);
}

#[test]
fn war_turns_the_goods_back_and_a_shot_truck_is_paid_back() {
    for shot in [false, true] {
        let mut sim = world();
        regards(&mut sim).move_by(1, 2, 200.0);
        stores(&mut sim);
        run(&mut sim, 8.0);
        let truck = sim.world.resource::<Barter>().hauls[0].unit;
        assert!(money(&sim, 2) < 1000);
        if shot {
            sim.world.despawn(truck);
        } else {
            order(&mut sim, Job::War { owner: 1, on: 2 });
        }
        run(&mut sim, 60.0);
        assert_eq!([money(&sim, 1), money(&sim, 2)], [1000, 1000]);
        assert_eq!(steel(&mut sim, 2), 0);
        assert_eq!(steel(&mut sim, 1), if shot { 60 } else { 100 });
        assert_eq!(sim.world.resource::<Barter>().lost, if shot { 40 } else { 0 });
    }
}

/// The world on a small plain with a second person, who has Japan. Returns which player that is.
fn two_people() -> (Sim, u8) {
    let mut setup = setup();
    let japan = earth::starts(OWNERS).iter().position(|s| s.name == "Japan");
    assert!(setup.play_at(5, japan.expect("a state")));
    let mut sim = world();
    sim.world.insert_resource(Regards::new(&setup));
    // Machines have all others, and would answer.
    let mut rules = sim.world.resource_mut::<Rules>();
    (0..OWNERS).for_each(|o| rules.machine[o] = setup.seats[o] != Seat::Player);
    (sim, 5)
}

fn news(sim: &Sim, owner: u8) -> Vec<News> {
    let all = sim.world.resource::<Nations>().news.iter();
    all.filter(|n| n.1 == owner).map(|n| n.2).collect()
}

#[test]
fn several_people_choose_states_and_nobody_takes_that_of_another() {
    let mut setup = setup();
    let place = |name: &str| {
        let states = earth::starts(OWNERS);
        states.iter().position(|s| s.name == name).expect("a state")
    };
    assert!(setup.play_at(5, place("Japan")));
    assert!(setup.play_at(9, place("France")));
    assert!(!setup.play_at(9, place("Japan")) && !setup.play_at(5, place("Poland")));
    assert!(setup.play_at(5, place("Egypt")));
    let names = [0, 5, 9].map(|o| setup.state(o).unwrap().name);
    assert_eq!(names, ["Poland", "Egypt", "France"]);
    let people = setup.seats.iter().filter(|s| **s == Seat::Player);
    assert_eq!(people.count(), 3);
    setup.hand_back(9);
    let mut places = setup.places;
    places.sort_unstable();
    assert!(places.iter().enumerate().all(|(i, p)| i == usize::from(*p)));
    for owner in (0..OWNERS).filter(|o| ![0, 5].contains(o)) {
        // Great powers are played well, whoever has had them before.
        let level = setup.usual(owner).unwrap();
        assert_eq!(setup.seats[owner], Seat::Machine(level));
    }
}

#[test]
fn two_people_deal_with_each_other_like_with_anybody() {
    let (mut sim, other) = two_people();
    // No person gives way by himself to a threat.
    regards(&mut sim).power[0] = 100_000.0;
    order(&mut sim, Job::Threaten { owner: 0, to: other });
    let tick = sim.tick;
    assert!(!regards(&mut sim).is_cowed(other, 0, tick));
    assert!(news(&sim, other).contains(&News::Threatened { by: 0 }));
    assert!(news(&sim, 0).is_empty(), "nobody has answered for him");

    // He alone answers what he is asked.
    let ask = Ask::Pay { money: 200 };
    order(&mut sim, Job::Ask { owner: other, to: 0, ask });
    order(&mut sim, Job::Ask { owner: other, to: 9, ask });
    run(&mut sim, 10.0);
    assert!(regards(&mut sim).asked(other, 9).is_none(), "a machine answers");
    assert!(regards(&mut sim).asked(other, 0).is_some());
    let before = [money(&sim, 0), money(&sim, 5)];
    order(&mut sim, Job::Reply { owner: 0, by: other, yes: true });
    assert!((before[0] - money(&sim, 0) - 200).abs() <= 2);
    assert!((money(&sim, 5) - before[1] - 200).abs() <= 2);

    let give = Job::Give { owner: 0, to: other, money: 100, people: 0 };
    order(&mut sim, give);
    assert!(news(&sim, other).iter().any(|n| matches!(n, News::Money { by: 0, .. })));
    let pact = Pact::Alliance;
    order(&mut sim, Job::Offer { owner: 0, to: other, pact });
    assert_eq!(stance(&sim, 0, other), Stance::Peace);
    order(&mut sim, Job::Answer { owner: other, by: 0, yes: true });
    assert_eq!(stance(&sim, 0, other), Stance::Allied);

    // An ally who is a person is called, and does not join by himself.
    order(&mut sim, Job::War { owner: 7, on: 0 });
    assert_eq!(stance(&sim, 7, other), Stance::Peace);
    assert!(regards(&mut sim).called(other, 7).is_some());
    order(&mut sim, Job::War { owner: other, on: 7 });
    assert_eq!(stance(&sim, 7, other), Stance::War);

    order(&mut sim, Job::Leave { owner: other, ally: 0 });
    order(&mut sim, Job::War { owner: other, on: 0 });
    assert_eq!(stance(&sim, 0, other), Stance::War);
    let pact = Pact::Peace;
    order(&mut sim, Job::Offer { owner: 0, to: other, pact });
    order(&mut sim, Job::Answer { owner: other, by: 0, yes: true });
    assert_eq!(stance(&sim, 0, other), Stance::Peace);
}

#[test]
fn a_machine_answers_the_call_to_which_a_person_did_not_come() {
    let (mut sim, other) = two_people();
    let (owner, pact) = (0, Pact::Alliance);
    order(&mut sim, Job::Offer { owner, to: other, pact });
    order(&mut sim, Job::Answer { owner: other, by: 0, yes: true });
    order(&mut sim, Job::War { owner: 7, on: 0 });
    assert_eq!(stance(&sim, 7, other), Stance::Peace);
    sim.send(Command::TakeOver { owner: other });
    sim.step();
    assert_eq!(stance(&sim, 7, other), Stance::War);
    assert_eq!(stance(&sim, 0, other), Stance::Allied);
    let joined = Event::Joined { by: other, on: 7, ally: 0 };
    assert!(regards(&mut sim).events.iter().any(|e| e.1 == joined));
}

#[test]
fn a_state_whose_person_leaves_is_one_of_the_machines() {
    let (mut sim, other) = two_people();
    sim.send(Command::TakeOver { owner: other });
    sim.step();
    assert!(!regards(&mut sim).is_person(other) && regards(&mut sim).is_person(0));
    // Nobody reads news there any more, and it gives way to somebody far stronger.
    let (at, far) = {
        let r = regards(&mut sim);
        (r.home(0), r.home(other))
    };
    assert_ne!(at, far);
    let by = {
        let mut r = regards(&mut sim);
        let near = (1..OWNERS as u8).filter(|o| *o != other);
        let by = near
            .min_by(|a, b| r.distance(other, *a).total_cmp(&r.distance(other, *b)))
            .unwrap();
        r.power[by as usize] = 1_000_000.0;
        by
    };
    order(&mut sim, Job::Threaten { owner: by, to: other });
    let tick = sim.tick;
    assert!(regards(&mut sim).is_cowed(other, by, tick));
    assert!(news(&sim, other).is_empty());
}
