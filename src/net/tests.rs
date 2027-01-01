use super::headless::Person;
use super::*;
use crate::replay::match_of;
use crate::sim::Settings;
use crate::sim::Unit;
use crate::sim::base::Rules;
use crate::sim::economy::Economy;
use crate::sim::machine::Machine;
use crate::sim::maps::Choice;
use crate::sim::nation::regard::Regards;
use crate::sim::outcome::{Level, Outcome};
use crate::sim::runner::{Happened, Runner, Snapshot};
use crate::sim::work::Work;
use crate::sim::{OWNERS, earth, states};
use bevy::math::Vec2;
use bevy::prelude::Entity;
use std::net::{Ipv4Addr, TcpListener};
use std::thread;

fn with(threads: usize) -> Settings {
    Settings {
        threads,
        nav_threads: threads,
        ..Settings::default()
    }
}

fn setup() -> Setup {
    let map = Choice::named("plains", Some(2)).unwrap();
    let mut setup = match_of(map, 3, 7);
    seat_people(&mut setup, 2).unwrap();
    setup
}

/// A line on which everything takes as many milliseconds as `slow` says of the number of the piece, and of whether it
/// comes from the host. Returns the port at
/// which it begins.
fn line(to: u16, slow: fn(bool, u64) -> u64) -> u16 {
    let door = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = door.local_addr().unwrap().port();
    thread::spawn(move || {
        let near = door.accept().unwrap().0;
        let far = TcpStream::connect(("127.0.0.1", to)).unwrap();
        let ways = [
            (false, near.try_clone().unwrap(), far.try_clone().unwrap()),
            (true, far, near),
        ];
        for (down, mut from, mut to) in ways {
            let (put, take) = channel::<(Instant, Vec<u8>)>();
            thread::spawn(move || {
                let mut piece = [0; 4096];
                for i in 0.. {
                    let Ok(count @ 1..) = from.read(&mut piece) else {
                        return;
                    };
                    let due = Instant::now() + Duration::from_millis(slow(down, i));
                    if put.send((due, piece[..count].to_vec())).is_err() {
                        return;
                    }
                }
            });
            thread::spawn(move || {
                for (due, piece) in take {
                    thread::sleep(due.saturating_duration_since(Instant::now()));
                    if to.write_all(&piece).is_err() {
                        return;
                    }
                }
                to.shutdown(Shutdown::Write).ok();
            });
        }
    });
    port
}

/// The host and a guest, who have found each other over such a line.
fn two(slow: fn(bool, u64) -> u64) -> (Person, Person) {
    let lobby = Lobby::open(Ipv4Addr::LOCALHOST, 0, setup(), 2000, "Anna").unwrap();
    let port = line(lobby.port(), slow);
    let guest = thread::spawn(move || {
        let invited = join(("127.0.0.1", port), "Ben").unwrap();
        assert_eq!(invited.setup, setup());
        Person::new(invited.link, invited.setup, with(1))
    });
    let host = Person::new(gather(lobby, 2).0, setup(), with(3));
    (host, guest.join().unwrap())
}

fn finish(host: &mut Person) -> Result<(), String> {
    let Link::Host(link) = &mut host.link else {
        panic!("he is no host");
    };
    link.finish(&host.sim)
}

#[test]
fn two_people_play_the_same_match_over_a_bad_line() {
    // Every now and then something is stuck for a while, and all that follows with it.
    let (mut host, mut guest) = two(|_, i| if i % 97 == 96 { 400 } else { 5 + i * 7 % 30 });
    let guest = thread::spawn(move || {
        guest.play(600).unwrap();
        guest
    });
    host.play(600).unwrap();
    finish(&mut host).unwrap();
    let mut guest = guest.join().unwrap();
    assert!(host.monkey.given > 80 && guest.monkey.given > 80);
    assert_eq!(Sums::of(&mut host.sim), Sums::of(&mut guest.sim));
}

#[test]
fn whoever_goes_another_way_is_noticed_in_the_same_tick() {
    let (mut host, mut guest) = two(|_, _| 0);
    guest.nudge = Some(100);
    let guest = thread::spawn(move || guest.play(u32::MAX).unwrap_err());
    let why = host.play(400).unwrap_err();
    assert!(why.contains("since tick 101, in: movement"), "{why}");
    assert_eq!(guest.join().unwrap(), why);
}

#[test]
fn a_machine_goes_on_for_whoever_leaves() {
    let (mut host, mut guest) = two(|_, _| 0);
    let leaves = thread::spawn(move || {
        // Nobody can give up for somebody else.
        guest.link.give(Command::Surrender { owner: 0 });
        guest.play(50).unwrap();
        // What a machine would never undo.
        let mut workers = guest.sim.world.query::<(Entity, &Unit, &Work)>();
        let workers = workers.iter(&guest.sim.world).filter(|w| w.1.owner == 1);
        let units: Vec<Entity> = workers.map(|w| w.0).collect();
        assert!(!units.is_empty());
        guest.link.give(Command::Stop { units });
        guest.link.give(Command::Repeat { owner: 1, on: true });
        // The host may be some ticks ahead, so nobody knows in which one that comes.
        let is_set = |guest: &Person| {
            let side = &guest.sim.world.resource::<Economy>().side[1];
            side.repeat && side.crew.held > 0
        };
        while !is_set(&guest) {
            assert!(guest.sim.tick < 200);
            guest.play(guest.sim.tick + 1).unwrap();
        }
        guest.link.leave();
    });
    while !host.link.is_alone() {
        assert!(host.sim.tick < 300);
        host.play(host.sim.tick + 1).unwrap();
    }
    // The news does not stay for long.
    assert!(host.link.note().contains("Ben"));
    leaves.join().unwrap();
    host.play(host.sim.tick + 200).unwrap();
    assert!(host.sim.world.resource::<Rules>().machine[1]);
    assert!(host.sim.world.resource::<Outcome>().is_in(0));
    let side = &host.sim.world.resource::<Economy>().side[1];
    assert!(!side.repeat && side.crew.held == 0 && side.crew.all() > 0);
    assert!(host.sim.world.resource::<Machine>().minds[1].is_some());
}

/// The host is still there, but nothing of him arrives.
#[test]
fn whoever_hears_nothing_goes_and_does_not_hold_up_the_host() {
    let (mut host, mut guest) = two(|down, i| if down && i > 60 { 3_600_000 } else { 0 });
    let guest = thread::spawn(move || {
        let why = guest.play(u32::MAX).unwrap_err();
        // He still looks at the picture.
        (guest, why)
    });
    host.play(400).unwrap();
    assert!(host.link.is_alone());
    assert!(guest.join().unwrap().1.contains("nothing heard"));
}

/// The same way as with a window, where the simulation has a thread of its own.
#[test]
fn runners_share_orders_and_the_pace() {
    let (host, guest) = two(|_, _| 20);
    let runners = [host, guest].map(|p| Runner::start_linked(p.sim, p.link));
    let mut states = [(); 2].map(|()| (Snapshot::default(), Happened::default()));
    let mut wait = |what: &dyn Fn(&Runner, &Snapshot) -> bool| {
        let start = Instant::now();
        loop {
            let mut all = runners.iter().zip(&mut states);
            if all.all(|(r, (state, happened))| {
                r.newer(state, happened);
                what(r, state)
            }) {
                return;
            }
            assert!(start.elapsed() < 3 * SILENCE, "{}", runners[0].word());
            thread::sleep(Duration::from_millis(5));
        }
    };
    wait(&|_, state| state.tick > 10);
    runners[1].send(Command::Surrender { owner: 1 });
    wait(&|_, state| !state.outcome.is_in(1));
    runners[1].faster(true);
    runners[1].faster(true);
    wait(&|r, _| r.speed() == 3.0);
    // Neither undoes the other.
    runners[0].pause(true);
    runners[1].faster(false);
    wait(&|r, _| r.is_paused() && r.speed() == 2.0);
    runners[1].pause(false);
    wait(&|r, state| !r.is_paused() && state.tick > 60);
    drop(runners);
}

#[test]
fn only_numbers_are_sound() {
    let launch = |x: f32| Command::Launch {
        owner: 0,
        at: Vec2::new(x, 1.0),
    };
    assert!(is_sound(&launch(-3.5)));
    assert!(!is_sound(&launch(f32::NAN)) && !is_sound(&launch(-f32::INFINITY)));
    let go = Command::Go {
        units: vec![Entity::PLACEHOLDER],
        goal: Vec2::ONE,
        mode: crate::sim::travel::Mode::Attack,
    };
    assert!(is_sound(&go));
}

#[test]
fn everybody_can_stop_the_match_and_let_it_go_on() {
    let (mut host, mut guest) = two(|_, _| 0);
    let stops = thread::spawn(move || {
        guest.play(50).unwrap();
        let mut pace = guest.pace;
        let turn = |guest: &mut Person, pace: &mut Pace| guest.link.turn(&mut guest.sim, pace);
        let mut until = |guest: &mut Person, paused: bool| {
            (0..5).for_each(|_| guest.link.wish(Wish::Faster));
            guest.link.wish(Wish::Pause(paused));
            let start = Instant::now();
            while pace.paused != paused {
                turn(guest, &mut pace);
                assert!(start.elapsed() < SILENCE);
            }
            // As much faster as is good for all.
            assert_eq!(pace.speed, FASTEST);
        };
        until(&mut guest, true);
        thread::sleep(Duration::from_millis(100));
        while turn(
            &mut guest,
            &mut Pace {
                paused: true,
                speed: 3,
            },
        ) == Went::On
        {}
        let stood = guest.sim.tick;
        thread::sleep(Duration::from_millis(200));
        turn(
            &mut guest,
            &mut Pace {
                paused: true,
                speed: 3,
            },
        );
        assert_eq!(guest.sim.tick, stood);
        until(&mut guest, false);
        guest.play(200).unwrap();
        guest
    });
    host.play(200).unwrap();
    finish(&mut host).unwrap();
    let mut guest = stops.join().unwrap();
    assert_eq!(Sums::of(&mut host.sim), Sums::of(&mut guest.sim));
}

#[test]
fn another_build_cannot_take_part() {
    let lobby = Lobby::open(Ipv4Addr::LOCALHOST, 0, setup(), 2000, "Anna").unwrap();
    let port = lobby.port();
    let host = thread::spawn(move || gather(lobby, 2));
    let wire = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let wire = Wire::new(wire, LONGEST).unwrap();
    let name = "Ben".into();
    wire.say(Word::Hello { program: 1, name });
    let answer = wire.wait(SILENCE);
    assert!(matches!(answer, Ok(Word::No(_))));
    // The seat is still free for somebody else.
    assert!(join(("127.0.0.1", port), "Ben").is_ok());
    host.join().unwrap();
}

/// Somebody says that he is ready, or not, just as it begins.
#[test]
fn a_word_that_crosses_the_beginning_does_no_harm() {
    let mut lobby = Lobby::open(Ipv4Addr::LOCALHOST, 0, setup(), 2000, "Anna").unwrap();
    let port = lobby.port();
    let guest = thread::spawn(move || {
        let mut visit = Visit::new(("127.0.0.1", port), "Ben").unwrap();
        visit.ready(true);
        while visit.tick() != Heard::Begin {
            thread::sleep(Duration::from_millis(1));
        }
        visit.ready(false);
        visit.ready(true);
        let setup = visit.room.setup;
        let mut guest = Person::new(visit.begin(), setup, with(1));
        guest.play(40).unwrap();
        guest
    });
    while !lobby.can_begin() || lobby.room().count().0 < 2 {
        lobby.tick();
        thread::sleep(Duration::from_millis(1));
    }
    let mut host = Person::new(lobby.begin().0, setup(), with(1));
    host.play(40).unwrap();
    finish(&mut host).unwrap();
    assert!(!host.link.has_lost_somebody());
    guest.join().unwrap();
}

/// Whoever is no guest is hung up on, however long he would like to stay, and does not keep others out.
#[test]
fn strangers_at_the_door_do_not_stay() {
    let mut lobby = Lobby::open(Ipv4Addr::LOCALHOST, 0, setup(), 2000, "Anna").unwrap();
    let port = lobby.port();
    let knock = || TcpStream::connect(("127.0.0.1", port)).unwrap();
    // More than find room there, all silent; one who talks about something else, and one who never ends.
    let _silent: Vec<TcpStream> = (0..20).map(|_| knock()).collect();
    let (mut other, mut long) = (knock(), knock());
    other.write_all(b"Ready\n").unwrap();
    long.write_all(&[b'a'; 5000]).ok();
    let guest = thread::spawn(move || Visit::new(("127.0.0.1", port), "Ben").map(|v| v.seat));
    let ends = [other, long].map(|mut stream| {
        thread::spawn(move || {
            stream.set_read_timeout(Some(3 * SILENCE)).unwrap();
            let start = Instant::now();
            // It ends, even though he goes on talking.
            while start.elapsed() < 3 * SILENCE {
                if stream.write_all(b"Beat\n").is_err() {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
            panic!("he is still there");
        })
    });
    while !guest.is_finished() || !ends.iter().all(thread::JoinHandle::is_finished) {
        lobby.tick();
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(guest.join().unwrap(), Ok(1));
    for end in ends {
        end.join().unwrap();
    }
}

#[test]
fn more_people_than_seats_are_too_many() {
    assert!(seat_people(&mut setup(), 1000).is_err());
    assert!(seat_people(&mut setup(), 0).is_err());
}

/// The world in which Anna is the host, with one guest who has chosen his state.
fn world() -> (Person, Person) {
    let anna = states::find("Poland").unwrap();
    let setup = Setup::of_the_world(anna, 64);
    let lobby = Lobby::open(Ipv4Addr::LOCALHOST, 0, setup, 2000, "Anna").unwrap();
    let port = lobby.port();
    let japan = earth::starts(OWNERS).iter().position(|s| s.name == "Japan");
    let guest = thread::spawn(move || {
        let mut visit = Visit::new(("127.0.0.1", port), "Ben").unwrap();
        visit.pick(japan.unwrap() as u8);
        visit.ready(true);
        loop {
            match visit.tick() {
                Heard::Begin => break,
                Heard::Over(why) => panic!("{why}"),
                _ => thread::sleep(Duration::from_millis(2)),
            }
        }
        let setup = visit.room.setup;
        let guest = Person::new(visit.begin(), setup, with(2));
        (guest, setup)
    });
    let (link, setup) = gather(lobby, 2);
    let host = Person::new(link, setup, with(4));
    let (guest, same) = guest.join().unwrap();
    assert_eq!(setup, same);
    let seat = usize::from(guest.link.seat());
    assert_eq!(setup.state(seat).map(|s| s.name), Some("Japan"));
    assert_eq!(setup.state(0).map(|s| s.name), Some("Poland"));
    (host, guest)
}

#[test]
fn two_people_share_the_world_until_one_leaves() {
    let (mut host, mut guest) = world();
    let seat = guest.link.seat();
    let guest = thread::spawn(move || {
        guest.play(200).unwrap();
        let sums = Sums::of(&mut guest.sim);
        guest.link.leave();
        sums
    });
    host.play(200).unwrap();
    let sums = Sums::of(&mut host.sim);
    assert_eq!(sums, guest.join().unwrap());
    let orders = host.monkey.given;
    assert!(orders > 20, "{orders}");
    // A computer goes on with his state, and the others know it.
    host.play(260).unwrap();
    assert!(host.link.has_lost_somebody());
    assert!(host.sim.world.resource::<Rules>().machine[usize::from(seat)]);
    assert!(!host.sim.world.resource::<Regards>().is_person(seat));
    assert!(host.sim.world.resource::<Regards>().is_person(0));
    // It plays Japan as well as it would have from the start.
    let mind = host.sim.world.resource::<Machine>().minds[usize::from(seat)].as_ref();
    assert_eq!(mind.expect("it thinks").traits.level, Level::Hard);
}
