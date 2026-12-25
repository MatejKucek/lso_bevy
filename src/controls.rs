//! `lso_bevy controls`: plays through the controls with made-up key and mouse messages, offscreen, and says what
//! did not work. It takes the way real input takes, except for the window system.

use bevy::app::AppExit;
use bevy::input::ButtonState;
use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::mouse::{MouseButtonInput, MouseScrollUnit, MouseWheel};
use bevy::input::touch::TouchPhase;
use bevy::math::{vec2, vec3};
use bevy::prelude::*;
use bevy::ui::UiGlobalTransform;
use bevy::window::PrimaryWindow;
use lso_bevy::game::camera::Rig;
use lso_bevy::game::designer::{Bench, Pick};
use lso_bevy::game::keys::Order;
use lso_bevy::game::menu::{Choice, Over};
use lso_bevy::game::minimap;
use lso_bevy::game::nation::{self, Act as Affair, Page};
use lso_bevy::game::operations::Deed;
use lso_bevy::game::orbital::{self, Act as Orbital, Space};
use lso_bevy::game::overlays::{Layer, Layers};
use lso_bevy::game::panel::{Act, Grid};
use lso_bevy::game::select::{Pointer, Selection};
use lso_bevy::game::ui::{Button, Press as Named};
use lso_bevy::game::works::{self, Open, Tool};
use lso_bevy::game::{Battle, PLAYER};
use lso_bevy::sim::ammo::Ammo;
use lso_bevy::sim::arms::Stance;
use lso_bevy::sim::buildings::BuildingKind;
use lso_bevy::sim::designs::{self, Module};
use lso_bevy::sim::nation::{News, perks::Perk, relations::Pact, relations::Stance as Stand};
use lso_bevy::sim::operations::{Operation, Phase};
use lso_bevy::sim::orbital::{Orbit, Payload, Phase as Orbiting, SatKind, Task};
use lso_bevy::sim::plans::Aim;
use lso_bevy::sim::runner::UnitView;
use lso_bevy::sim::scenario::{BASES, SHORES};
use lso_bevy::sim::terrain::STEP;
use lso_bevy::sim::units::{Category, Chassis, Domain, UnitKind};
use lso_bevy::sim::weapons::Weapon;
use lso_bevy::sim::{Building, Sim, base};

enum Do {
    Down(KeyCode),
    Up(KeyCode),
    Tap(KeyCode),
    /// Letters, as a keyboard sends them.
    Type(&'static str),
    /// Mouse to a place in the world.
    Point(Vec2),
    /// On a button.
    PointOn(Named),
    /// The same place, but on the map in the corner.
    PointMap(Vec2),
    /// On the first own unit like this.
    PointUnit(fn(&UnitView) -> bool),
    Press(MouseButton),
    Release(MouseButton),
    Wheel(f32),
    /// Until this is so; walking takes longer.
    See(&'static str, fn(&World, &mut Memory) -> bool),
    Await(&'static str, fn(&World, &mut Memory) -> bool),
}

#[derive(Default)]
pub struct Memory {
    number: f32,
    count: usize,
}

#[derive(Resource)]
pub struct Script {
    steps: Vec<Do>,
    at: usize,
    since: f32,
    memory: Memory,
    failed: u32,
}

fn battle(world: &World) -> &Battle {
    world.resource::<Battle>()
}

fn pointer(world: &World) -> &Pointer {
    world.resource::<Pointer>()
}

fn chosen(world: &World) -> Vec<(UnitKind, Vec2)> {
    let selection = world.resource::<Selection>();
    let units = battle(world).snapshot.units.iter();
    units
        .filter(|u| selection.units.contains(&u.id))
        .map(|u| (u.unit.kind, u.at))
        .collect()
}

fn rig(world: &World) -> Rig {
    let mut query = world.try_query::<&Rig>().unwrap();
    *query.single(world).unwrap()
}

// All of them above the grids at the bottom.
const STORE: Vec2 = vec2(-90.0, -80.0);
const FACTORY: Vec2 = vec2(80.0, -15.0);
const RALLY: Vec2 = vec2(120.0, 30.0);
const PIT: [Vec2; 2] = [vec2(-70.0, -185.0), vec2(50.0, -185.0)];
const MEETING: Vec2 = vec2(20.0, 45.0);
const ARMY: Vec2 = vec2(170.0, -90.0);
const CORNER: Vec2 = vec2(190.0, 20.0);
const LINE: [Vec2; 2] = [vec2(110.0, 60.0), vec2(210.0, 60.0)];
const ROAD: [Vec2; 2] = [vec2(150.0, -230.0), vec2(270.0, -230.0)];
const WALL: [Vec2; 2] = [vec2(150.0, -270.0), vec2(230.0, -270.0)];
const RUNWAY: Vec2 = vec2(-180.0, -170.0);
/// Where those with special weapons stand, and what they shell.
const SPECIAL: Vec2 = vec2(-20.0, 150.0);
const SHELLED: Vec2 = vec2(120.0, 160.0);
/// The line of a satellite, and what a laser burns.
const PASS: [Vec2; 2] = [vec2(-60.0, 60.0), vec2(200.0, -60.0)];
const BURNT: Vec2 = vec2(150.0, -20.0);

/// Adds a howitzer, a sapper and a carrier of an ICBM, which a match does not begin with.
pub fn prepare(sim: &mut Sim) {
    let kinds = [
        (Chassis::Tank, "Howitzer"),
        (Chassis::HeavyInfantry, "Mines"),
        (Chassis::Tank, "ICBM"),
    ];
    for (i, (chassis, role)) in kinds.into_iter().enumerate() {
        let kind = UnitKind::find(chassis, role).unwrap();
        let at = BASES[0] + SPECIAL + vec2(i as f32 * 12.0, 0.0);
        sim.world.spawn(base::unit(kind, PLAYER, at, 0.0));
    }
    // A launch pad with a satellite, one with the goods for it, and a laser that is away for a while.
    let payload = Payload::Sat(SatKind::Recon);
    let pads = crate::space::PADS.map(|p| crate::space::pad(sim, BASES[0] + p, payload));
    let mut orbit = sim.world.resource_mut::<Orbit>();
    orbit.load(pads[0], PLAYER, payload);
    orbit.deploy(
        SatKind::Laser,
        PLAYER,
        [vec2(0.0, 1000.0), vec2(4096.0, 1000.0)],
    );
    orbit.sats[0].phase = Orbiting::Away(0);
}

fn orbit(world: &World) -> &Orbit {
    &battle(world).snapshot.orbit
}

/// Launch pads and satellites.
fn space(s: &mut Vec<Do>) {
    use Do::*;
    use MouseButton::{Left, Right};
    let home = BASES[0];
    let click = |button| [Press(button), Release(button)];
    let on = |act: Orbital| PointOn(Named::Orbital(act));
    s.push(Tap(KeyCode::Home));
    s.push(Tap(KeyCode::KeyK));
    s.push(See("K opens the sheet of satellites", |w, _| {
        w.resource::<Space>().open
    }));
    s.push(Await("there is money for one", |w, _| {
        battle(w).snapshot.economy.side[PLAYER as usize].money >= 310.0
    }));
    s.push(on(Orbital::Build(Payload::Sat(SatKind::Recon))));
    s.extend(click(Left));
    s.push(See("a click there builds one on the free pad", |w, _| {
        let pads = &orbit(w).pads;
        pads.len() == 2 && pads[1].payload == Payload::Sat(SatKind::Recon) && pads[1].share > 0.0
    }));
    // The laser burns something from its next pass on.
    s.push(on(Orbital::Use(0)));
    s.extend(click(Left));
    s.push(See("a click on Burn arms the pointer", |w, _| {
        matches!(pointer(w).orbital, Some(orbital::Aim::Burn(_)))
    }));
    s.push(Point(home + BURNT));
    s.extend(click(Right));
    s.push(See("a right click takes that back", |w, _| {
        pointer(w).orbital.is_none() && orbit(w).sats[0].task.is_none()
    }));
    s.push(on(Orbital::Use(0)));
    s.extend(click(Left));
    s.push(PointMap(home + BURNT));
    s.extend(click(Left));
    s.push(See("a left click on the map is its target", |w, _| {
        // A pixel there is 16 m wide.
        let there = |p: Vec2| p.distance(BASES[0] + BURNT) < 17.0;
        matches!(orbit(w).sats[0].task, Some(Task::Burn(p)) if there(p))
    }));
    s.push(on(Orbital::Track(0)));
    s.extend(click(Left));
    s.push(Point(home + PASS[0]));
    s.push(Press(Left));
    s.push(Point(home + PASS[1]));
    s.push(Release(Left));
    s.push(See("a drag is its next line", |w, _| {
        orbit(w).sats[0].next.is_some_and(is_drawn)
    }));
    s.push(Tap(KeyCode::Escape));
    s.push(See("Escape closes the sheet of satellites", |w, _| {
        !w.resource::<Space>().open && *w.resource::<Over>() == Over::Nothing
    }));
}

/// The start of a rocket. It takes a while, so it comes last.
fn launch(s: &mut Vec<Do>) {
    use Do::*;
    use MouseButton::Left;
    let home = BASES[0];
    let click = |button| [Press(button), Release(button)];
    s.push(Tap(KeyCode::Home));
    s.push(PointOn(Named::Orbital(Orbital::Open)));
    s.extend(click(Left));
    s.push(PointOn(Named::Orbital(Orbital::Launch(0))));
    s.extend(click(Left));
    s.push(Point(home + PASS[0]));
    s.extend(click(Left));
    s.push(Point(home + PASS[1]));
    s.extend(click(Left));
    s.push(See("two clicks launch it on their line", |w, _| {
        let sat = orbit(w).sats.last().unwrap();
        sat.id == 2 && sat.kind == SatKind::Recon && is_drawn(sat.line)
    }));
    s.push(Await("it reaches its orbit", |w, _| {
        orbit(w).sat(2).is_some_and(|s| s.is_up())
    }));
}

/// It goes through both places that were drawn.
fn is_drawn([from, to]: [Vec2; 2]) -> bool {
    let way = (to - from).normalize();
    let aside = |p: Vec2| (BASES[0] + p - from).perp_dot(way).abs();
    PASS.iter().all(|p| aside(*p) < 3.0)
}

fn script() -> Vec<Do> {
    use Do::*;
    use MouseButton::{Left, Right};
    let home = BASES[0];
    let front = (BASES[1] - BASES[0]).normalize();
    let army = home + front * 240.0;
    let click = |button| [Press(button), Release(button)];
    let mut s = vec![See("the first state", |w, _| {
        !battle(w).snapshot.units.is_empty()
    })];
    // Building with the mouse on the grid.
    s.push(Tap(KeyCode::Space));
    s.push(See("Space opens the grid of buildings", |w, _| {
        pointer(w).grid == Some(Grid::Buildings)
    }));
    s.push(PointOn(Named::Panel(Act::Place(BuildingKind::Storage))));
    s.extend(click(Left));
    s.push(See("a click on a cell chooses the building", |w, _| {
        pointer(w).building == Some(BuildingKind::Storage)
    }));
    s.push(Point(home + STORE));
    s.extend(click(Left));
    s.push(See("a click on the ground builds it", |w, _| {
        let mut all = battle(w).snapshot.buildings.iter();
        all.any(|b| b.1.owner == PLAYER && b.1.at.distance(BASES[0] + STORE) < 2.0)
    }));
    s.push(See("nothing is placed any more", |w, _| {
        pointer(w).building.is_none()
    }));
    // A pit by key and drag.
    s.push(Tap(KeyCode::KeyT));
    s.push(Point(home + PIT[0]));
    s.push(Press(Left));
    s.push(Point(home + PIT[1]));
    s.push(Release(Left));
    s.push(See("a drag stakes a pit of that width", |w, _| {
        let middle = BASES[0] + (PIT[0] + PIT[1]) * 0.5;
        let mut pits = battle(w).snapshot.pits.iter();
        pits.any(|p| p.at.distance(middle) < 3.0 && (p.radius - 60.0).abs() < 3.0)
    }));
    // What is laid over the picture.
    s.push(Tap(KeyCode::F9));
    s.push(See("F9 shows what the own side sees", |w, _| {
        w.resource::<Layers>().has(Layer::Sensors)
    }));
    s.push(PointOn(Named::Layer(Layer::Supply)));
    s.extend(click(Left));
    s.push(See("a click on Supply shows who carries what", |w, _| {
        w.resource::<Layers>().has(Layer::Supply) && !battle(w).snapshot.trips.is_empty()
    }));
    s.push(PointOn(Named::Layer(Layer::Supply)));
    s.extend(click(Left));
    s.push(See("and another click hides it", |w, _| {
        !w.resource::<Layers>().has(Layer::Supply)
    }));
    // The letters move the camera only while no grid is open.
    s.push(See("remember the camera", |w, m| {
        m.number = rig(w).focus.x;
        true
    }));
    s.extend([
        Down(KeyCode::KeyD),
        Point(home),
        Point(home),
        Up(KeyCode::KeyD),
    ]);
    s.push(See("D chooses a trade depot, the camera stays", |w, m| {
        pointer(w).building == Some(BuildingKind::TradeDepot) && rig(w).focus.x == m.number
    }));
    s.push(Tap(KeyCode::Escape));
    s.push(See("Escape closes everything", |w, _| {
        pointer(w).grid.is_none() && pointer(w).building.is_none()
    }));
    // Orders for the factories.
    s.push(Tap(KeyCode::Tab));
    s.extend([Tap(KeyCode::KeyW), Tap(KeyCode::KeyC)]);
    s.push(See("W and C order five riflemen", |w, _| {
        ordered(w, UnitKind::RIFLEMAN) == 5
    }));
    s.push(PointOn(Named::Panel(Act::Unit(false, 1))));
    s.extend(click(Right));
    s.push(See("a right click takes one back", |w, _| {
        ordered(w, UnitKind::RIFLEMAN) == 4
    }));
    let with_shift = |key| [Down(KeyCode::ShiftLeft), Tap(key), Up(KeyCode::ShiftLeft)];
    s.extend(with_shift(KeyCode::KeyZ));
    s.push(See("Shift+Z switches repeating on", |w, _| {
        battle(w).snapshot.economy.side[PLAYER as usize].repeat
    }));
    s.push(Tap(KeyCode::Tab));
    // A factory and its rally point.
    s.push(Point(home + FACTORY));
    s.extend(click(Left));
    s.push(See("a click selects the factory", |w, _| {
        let id = world_building(w);
        id.is_some_and(|b| b.kind == BuildingKind::VehicleFactory)
    }));
    s.push(Point(home + RALLY));
    s.extend(click(Right));
    s.push(See("a right click moves its rally point", |w, _| {
        world_building(w).is_some_and(|b| b.rally.distance(BASES[0] + RALLY) < 3.0)
    }));
    // Workers.
    s.push(Point(home + vec2(-30.0, 14.0)));
    s.push(Press(Left));
    s.push(Point(home + vec2(38.0, 48.0)));
    s.push(Release(Left));
    s.push(See("a box selects workers", |w, m| {
        m.count = chosen(w).len();
        m.count > 0 && chosen(w).iter().all(|u| !u.0.fights())
    }));
    s.push(Point(home + MEETING));
    s.extend(click(Right));
    s.push(See("they stop working when they are sent away", |w, m| {
        battle(w).snapshot.economy.side[PLAYER as usize].crew.held as usize == m.count
    }));
    s.push(Await("and get there", |w, _| {
        let all = chosen(w);
        all.iter().all(|u| u.1.distance(BASES[0] + MEETING) < 25.0)
    }));
    s.push(Tap(KeyCode::KeyG));
    s.push(See("G sends them back to work", |w, _| {
        battle(w).snapshot.economy.side[PLAYER as usize].crew.held == 0
    }));
    // The army.
    s.push(Wheel(-2.0));
    s.push(See("the wheel zooms out", |w, _| rig(w).distance > 500.0));
    s.push(Point(army - vec2(75.0, 75.0)));
    s.push(Press(Left));
    s.push(Point(army + vec2(75.0, 75.0)));
    s.push(Release(Left));
    s.push(See("a box selects the army", |w, m| {
        m.count = chosen(w).len();
        m.count >= 70 && chosen(w).iter().all(|u| u.0.fights())
    }));
    s.extend([
        Down(KeyCode::ControlLeft),
        Tap(KeyCode::Digit1),
        Up(KeyCode::ControlLeft),
    ]);
    s.push(Tap(KeyCode::KeyQ));
    s.push(Point(home + ARMY));
    s.extend(click(Left));
    s.push(Await("Q and a click send it there", |w, _| {
        let all = chosen(w);
        let near = |u: &&(UnitKind, Vec2)| u.1.distance(BASES[0] + ARMY) < 45.0;
        !all.is_empty() && all.iter().filter(near).count() * 10 > all.len() * 9
    }));
    s.push(Point(home + vec2(-20.0, 180.0)));
    s.extend(click(Left));
    s.push(See("a click on empty ground selects nobody", |w, _| {
        chosen(w).is_empty()
    }));
    s.push(Tap(KeyCode::Digit1));
    s.push(See("1 brings the group back", |w, m| {
        chosen(w).len() == m.count
    }));
    // The map in the corner.
    s.push(PointMap(home + CORNER));
    s.extend(click(Right));
    s.push(Await("a right click on the map sends it there", |w, _| {
        let all = chosen(w);
        let near = |u: &&(UnitKind, Vec2)| u.1.distance(BASES[0] + CORNER) < 60.0;
        !all.is_empty() && all.iter().filter(near).count() * 10 > all.len() * 9
    }));
    s.push(PointMap(BASES[1]));
    s.extend(click(Left));
    s.push(See("a click on the map moves the camera", |w, _| {
        rig(w).focus.distance(BASES[1]) < 20.0
    }));
    // Buttons and orders that take longer.
    s.push(Tap(KeyCode::Home));
    s.push(See("Home shows the base", |w, _| {
        rig(w).focus.distance(BASES[0]) < 60.0
    }));
    s.push(PointOn(Named::Order(Order::Stop)));
    s.extend(click(Left));
    s.push(PointOn(Named::Order(Order::Patrol)));
    s.extend(click(Left));
    s.push(See("a click on Patrol waits for a place", |w, _| {
        pointer(w).armed == Some(Order::Patrol)
    }));
    s.push(Point(home + ARMY));
    s.extend(click(Left));
    s.push(See("they patrol", |w, m| {
        let plans = &battle(w).snapshot.plans.all;
        plans.len() == 1 && plans[0].units.len() == m.count
    }));
    s.push(Point(home + MEETING));
    s.extend(click(Right));
    s.push(See("another order ends the patrol", |w, _| {
        battle(w).snapshot.plans.all.is_empty()
    }));
    s.push(Down(KeyCode::ShiftLeft));
    for place in [RALLY, STORE] {
        s.push(Point(home + place));
        s.extend(click(Right));
    }
    s.push(Up(KeyCode::ShiftLeft));
    s.push(See("Shift adds two places to the way", |w, _| {
        let plans = &battle(w).snapshot.plans.all;
        plans.len() == 1 && matches!(&plans[0].aim, Aim::Way { stops, .. } if stops.len() == 3)
    }));
    s.push(Point(home + LINE[0]));
    s.push(Press(Right));
    s.push(Point(home + LINE[1]));
    s.push(Release(Right));
    s.push(Await("they form the line that was drawn", |w, _| {
        let all = chosen(w);
        let middle = BASES[0] + (LINE[0] + LINE[1]) * 0.5;
        let near = |u: &&(UnitKind, Vec2)| u.1.distance(middle) < 75.0;
        !all.is_empty() && all.iter().filter(near).count() * 10 > all.len() * 9
    }));
    s.push(PointOn(Named::Kind(UnitKind::TANK)));
    s.extend(click(Left));
    s.push(See("a click on the tanks leaves only tanks", |w, _| {
        let all = chosen(w);
        !all.is_empty() && all.iter().all(|u| u.0 == UnitKind::TANK)
    }));
    s.push(PointOn(Named::Group(1)));
    s.extend(click(Left));
    s.push(See("a click on the group selects all", |w, m| {
        chosen(w).len() == m.count
    }));
    s.push(Tap(KeyCode::F2));
    s.push(See("F2 selects the whole army", |w, _| {
        let units = battle(w).snapshot.units.iter();
        let army = units.filter(|u| u.unit.owner == PLAYER && u.unit.kind.is_soldier());
        chosen(w).len() == army.count()
    }));
    s.push(Tap(KeyCode::Escape));
    s.push(See("Escape opens the menu", |w, _| {
        *w.resource::<Over>() == Over::Menu
    }));
    s.push(PointOn(Named::Menu(Choice::Resume)));
    s.extend(click(Left));
    s.push(See("and a click goes on", |w, _| {
        *w.resource::<Over>() == Over::Nothing
    }));
    // Special weapons.
    s.push(Tap(KeyCode::KeyF));
    s.push(See("F changes the stance", |w, _| {
        ours(w).all(|u| u.stance == Stance::Return)
    }));
    s.push(Tap(KeyCode::KeyY));
    s.push(See("Y loads another kind of ammunition", |w, _| {
        ours(w).any(|u| u.ammo[0] != Ammo::Usual)
    }));
    s.push(Point(home + SPECIAL - vec2(12.0, 14.0)));
    s.push(Press(Left));
    s.push(Point(home + SPECIAL + vec2(38.0, 14.0)));
    s.push(Release(Left));
    s.push(See("a box takes specialists", |w, _| chosen(w).len() == 3));
    s.extend([
        Down(KeyCode::ControlLeft),
        Tap(KeyCode::KeyF),
        Up(KeyCode::ControlLeft),
    ]);
    s.push(See("Ctrl+F arms the pointer", |w, _| {
        pointer(w).armed == Some(Order::Shell)
    }));
    s.push(Point(home + SHELLED));
    s.push(Press(Left));
    s.push(Point(home + SHELLED + vec2(40.0, 0.0)));
    s.push(Release(Left));
    s.push(See("a drag has a circle of that size shelled", |w, _| {
        let mut all = battle(w).snapshot.arms.strikes.iter();
        all.any(|(_, s)| s.at.distance(BASES[0] + SHELLED) < 3.0 && (s.radius - 40.0).abs() < 3.0)
    }));
    s.push(Await("and shells fly there", |w, _| {
        !battle(w).snapshot.rounds.is_empty()
    }));
    s.push(PointOn(Named::More));
    s.extend(click(Left));
    s.push(PointOn(Named::Order(Order::LayMines)));
    s.extend(click(Left));
    s.push(See("a button does the same as a key", |w, _| {
        pointer(w).armed == Some(Order::LayMines) && chosen(w).len() == 3
    }));
    s.push(Point(home + SPECIAL + vec2(10.0, 20.0)));
    s.push(Press(Left));
    s.push(Point(home + SPECIAL + vec2(45.0, 20.0)));
    s.push(Release(Left));
    s.push(Await("a drag lays a row of mines", |w, _| {
        battle(w).snapshot.arms.mines.len() == 2
    }));
    s.push(Tap(KeyCode::KeyI));
    s.push(Point(home + SHELLED));
    s.extend(click(Left));
    s.push(See("I and a click launch an ICBM", |w, _| {
        let mut rounds = battle(w).snapshot.rounds.iter();
        rounds.any(|r| r.weapon == Weapon::Icbm)
    }));
    // The market, roads and walls.
    s.push(Tap(KeyCode::KeyM));
    s.push(See("M opens the market", |w, _| w.resource::<Open>().0));
    s.push(PointOn(Named::Works(works::Press::Trade(0, true))));
    s.extend(click(Left));
    s.push(See("a click there orders a truck of steel", |w, _| {
        let runs = &battle(w).snapshot.works.market.runs;
        runs.iter().any(|r| r.owner == PLAYER && r.buy)
    }));
    s.push(Tap(KeyCode::KeyM));
    s.extend([
        Tap(KeyCode::Space),
        Tap(KeyCode::Digit3),
        Tap(KeyCode::KeyT),
    ]);
    s.push(See("Space, 3 and T draw a road", |w, _| {
        pointer(w).drawing == Some(Tool::Road)
    }));
    s.push(Point(home + ROAD[0]));
    s.push(Press(Left));
    s.push(Point(home + ROAD[1]));
    s.push(Release(Left));
    s.push(See("a drag builds it", |w, _| {
        let middle = BASES[0] + (ROAD[0] + ROAD[1]) * 0.5;
        let mut roads = battle(w).snapshot.works.roads.iter();
        roads.any(|r| r.distance(middle) < 2.0)
    }));
    s.push(Tap(KeyCode::KeyW));
    s.push(Point(home + WALL[0]));
    s.extend(click(Left));
    s.push(Point(home + WALL[1]));
    s.extend(click(Left));
    s.push(See("two clicks set a concrete wall", |w, _| {
        walls(w) == 10 && pointer(w).drawing.is_some()
    }));
    s.extend(click(Right));
    s.push(Point(home + WALL[1]));
    s.extend(click(Right));
    s.push(See("two right clicks put the tool away", |w, _| {
        pointer(w).drawing.is_none()
    }));
    s.push(Tap(KeyCode::Space));
    s.push(Point(home + WALL[0] + vec2(20.0, 0.0)));
    s.extend(click(Left));
    s.push(See("a click selects a piece of it", |w, _| {
        world_building(w).is_some_and(|b| b.kind == BuildingKind::ConcreteWall)
    }));
    s.push(Tap(KeyCode::Delete));
    s.push(See("Delete takes the piece away", |w, _| walls(w) == 9));
    // Research, and the other players.
    s.push(Tap(KeyCode::KeyN));
    s.push(See("N opens the tree of research", |w, _| {
        w.resource::<nation::Open>().0 == Page::Research
    }));
    let perk = Named::Nation(Affair::Perk(Perk::GUERRILLA_CELLS));
    s.push(PointOn(perk));
    s.extend(click(Left));
    s.push(See("a click plans something and what it needs", |w, _| {
        let n = &battle(w).snapshot.nation.nations.side[PLAYER as usize];
        n.active == Some(Perk::UNDERGROUND) && n.queue == [Perk::GUERRILLA_CELLS]
    }));
    s.extend(click(Right));
    s.push(See("a right click takes it back", |w, _| {
        let n = &battle(w).snapshot.nation.nations.side[PLAYER as usize];
        n.active == Some(Perk::UNDERGROUND) && n.queue.is_empty()
    }));
    s.push(Await(
        "and after a while something is researched",
        |w, _| {
            let nations = &battle(w).snapshot.nation.nations;
            nations.side[PLAYER as usize].has(Perk::UNDERGROUND)
        },
    ));
    s.push(Tap(KeyCode::KeyU));
    s.push(See("U shows the players", |w, _| {
        w.resource::<nation::Open>().0 == Page::Players
    }));
    s.push(PointOn(Named::Nation(Affair::Stand(1, Stand::Peace))));
    s.extend(click(Left));
    s.push(See("a click there offers peace", |w, _| {
        let state = &battle(w).snapshot;
        let offers = &state.nation.nations;
        let answered = |n: &(u32, u8, News)| {
            let pact = Pact::Peace;
            n.1 == PLAYER && matches!(n.2, News::Refused { .. } | News::Agreed { .. })
                || n.2 == News::Offered { by: PLAYER, pact }
        };
        offers.offered(PLAYER, 1).is_some() || offers.news.iter().any(answered)
    }));
    s.push(Tap(KeyCode::Escape));
    s.push(See("Escape closes the sheet and no more", |w, _| {
        let closed = w.resource::<nation::Open>().0 == Page::None;
        closed && *w.resource::<Over>() == Over::Nothing
    }));
    space(&mut s);
    // A runway that lies across.
    s.push(Tap(KeyCode::Space));
    s.push(Tap(KeyCode::Digit1));
    s.push(See("remember the zoom", |w, m| {
        m.number = rig(w).wanted;
        true
    }));
    s.push(PointOn(Named::Panel(Act::Place(BuildingKind::Runway))));
    s.extend(click(Left));
    s.push(Point(home + RUNWAY));
    s.extend([
        Down(KeyCode::ControlLeft),
        Wheel(1.0),
        Up(KeyCode::ControlLeft),
    ]);
    s.push(See("Ctrl and the wheel turn a building", |w, m| {
        (pointer(w).angle.to_degrees() - 15.0).abs() < 0.1 && rig(w).wanted == m.number
    }));
    s.push(Press(Left));
    s.push(Point(home + RUNWAY + vec2(60.0, 60.0)));
    s.push(Release(Left));
    s.push(See("a drag builds it in that direction", |w, _| {
        let mut all = battle(w).snapshot.buildings.iter();
        all.any(|b| {
            let there = b.1.at.distance(BASES[0] + RUNWAY) < 3.0;
            b.1.kind == BuildingKind::Runway && there && (b.1.angle.to_degrees() - 45.0).abs() < 6.0
        })
    }));
    s.push(Tap(KeyCode::Space));
    s.extend(commanding(home));
    launch(&mut s);
    s
}

/// Groups, fronts, operations, layouts, own designs and what a factory makes.
fn commanding(home: Vec2) -> Vec<Do> {
    use Do::*;
    use MouseButton::{Left, Right};
    const FRONT: [Vec2; 2] = [vec2(110.0, 90.0), vec2(230.0, 90.0)];
    const WAY: [Vec2; 3] = [vec2(120.0, 40.0), vec2(180.0, 0.0), vec2(240.0, 40.0)];
    const PICKET: Vec2 = vec2(230.0, -160.0);
    let click = |button| [Press(button), Release(button)];
    let with_control = |key| {
        [
            Down(KeyCode::ControlLeft),
            Tap(key),
            Up(KeyCode::ControlLeft),
        ]
    };
    fn plan(w: &World) -> Option<&Operation> {
        battle(w).snapshot.operations.all.first()
    }
    let mut s = vec![Tap(KeyCode::Digit1), Tap(KeyCode::KeyT)];
    s.push(See("T keeps the group together", |w, _| {
        let group = battle(w).snapshot.groups.find(PLAYER, 1);
        group.is_some_and(|g| g.together)
    }));
    s.extend(with_control(KeyCode::KeyZ));
    s.push(Point(home + FRONT[0]));
    s.push(Press(Left));
    s.push(Point(home + FRONT[1]));
    s.push(Release(Left));
    s.push(See("Ctrl+Z and a drag make a front", |w, _| {
        let state = &battle(w).snapshot;
        // Some of them may have fallen since the group was made.
        let men = state.groups.find(PLAYER, 1).map(|g| g.units.len());
        let fronts = &state.fronts.all;
        fronts.len() == 1 && Some(fronts[0].posts.len()) == men && fronts[0].group == Some(1)
    }));
    s.extend(with_control(KeyCode::KeyQ));
    for place in WAY {
        s.push(Point(home + place));
        s.extend(click(Left));
    }
    s.extend(click(Right));
    s.push(See("Ctrl+Q and three clicks draw an arrow", |w, _| {
        let arrows = plan(w).map(|o| &o.arrows);
        battle(w).snapshot.fronts.all.is_empty()
            && arrows.is_some_and(|a| a.len() == 1 && a[0].places.len() == 3)
    }));
    s.push(Await("they gather", |w, _| {
        plan(w).is_some_and(|o| o.phase == Phase::Ready)
    }));
    s.push(PointOn(Named::Operation(0, Deed::Start)));
    s.extend(click(Left));
    s.push(See("GO starts the operation", |w, _| {
        plan(w).is_some_and(|o| o.phase == Phase::Going)
    }));
    s.push(PointOn(Named::Operation(0, Deed::Drop)));
    s.extend(click(Left));
    s.push(See("X forgets it", |w, _| plan(w).is_none()));
    s.extend(with_control(KeyCode::KeyT));
    s.push(Point(home + WAY[0]));
    s.extend(click(Left));
    s.push(See("Ctrl+T and a click call for transport", |w, _| {
        !battle(w).snapshot.ferries.rides.is_empty()
    }));
    s.extend([
        Tap(KeyCode::Space),
        Tap(KeyCode::Digit4),
        Tap(KeyCode::KeyQ),
    ]);
    s.push(See("Space, 4 and Q choose a layout", |w, _| {
        pointer(w).layout == Some(0)
    }));
    s.push(Point(home + PICKET));
    s.extend(click(Left));
    s.push(See("a click orders all its buildings", |w, _| {
        let open = battle(w).snapshot.layouts.open.iter();
        let near = |b: &Building| b.at.distance(BASES[0] + PICKET) < 60.0;
        let built = battle(w).snapshot.buildings.iter().filter(|b| near(&b.1));
        open.map(|o| o.left.len()).sum::<usize>() + built.count() == 4
    }));
    // A unit of the player's own making.
    let hull = Chassis::Ifv;
    let hulls = Category::Vehicles.rows();
    let weapon = |weapon| {
        let i = designs::weapons(hull).iter().position(|w| *w == weapon);
        Pick::Weapon(i.unwrap())
    };
    let mut modules = Module::ALL.into_iter().filter(|m| m.fits(hull));
    s.extend([Tap(KeyCode::Tab), Tap(KeyCode::Digit1), Tap(KeyCode::KeyN)]);
    s.push(See("Tab, 1 and N open the unit designer", |w, _| {
        w.resource::<Bench>().open && w.resource::<nation::Open>().0 == Page::None
    }));
    for pick in [
        Pick::Hull(hulls.iter().position(|c| *c == hull).unwrap()),
        weapon(Weapon::AntiAir),
        weapon(Weapon::MachineGun),
        Pick::Module(modules.position(|m| m == Module::Radar).unwrap()),
        Pick::Name,
    ] {
        s.push(PointOn(Named::Design(pick)));
        s.extend(click(Left));
    }
    s.push(Type("Fox 1"));
    s.push(Tap(KeyCode::Enter));
    s.push(Tap(KeyCode::Space));
    fn own(w: &World) -> Option<UnitKind> {
        let all = &battle(w).snapshot.designs.own[PLAYER as usize];
        all.first().copied()
    }
    s.push(See("some clicks and a name make a unit", |w, _| {
        let name = |k| battle(w).snapshot.designs.name(PLAYER, k);
        own(w).is_some_and(|k| {
            let def = k.def();
            let weapons = [Weapon::AntiAir, Weapon::MachineGun];
            def.radar > 0.0 && def.armed().eq(weapons) && name(k) == "Fox 1"
        })
    }));
    s.push(Tap(KeyCode::KeyZ));
    s.push(See("Z orders it", |w, _| {
        own(w).is_some_and(|k| ordered(w, k) > 0)
    }));
    // The same with keys: another weapon goes into the first slot.
    s.extend([Tap(KeyCode::KeyA), Tap(KeyCode::KeyB)]);
    s.extend([Tap(KeyCode::Digit1), Tap(KeyCode::KeyQ)]);
    s.push(Tap(KeyCode::Space));
    s.push(See("A, B and some keys change it", |w, _| {
        let first = designs::weapons(Chassis::Ifv)[0];
        let count = battle(w).snapshot.designs.own[PLAYER as usize].len();
        count == 1 && own(w).is_some_and(|k| k.def().weapons[0] == first)
    }));
    s.push(Tap(KeyCode::Tab));
    s.push(Point(home + FACTORY));
    s.extend(click(Left));
    s.extend([
        Tap(KeyCode::Tab),
        Down(KeyCode::ShiftLeft),
        Tap(KeyCode::KeyX),
        Up(KeyCode::ShiftLeft),
        Tap(KeyCode::KeyQ),
    ]);
    s.push(See(
        "Shift+X and Q: this factory only makes trucks",
        |w, _| world_building(w).is_some_and(|b| b.only == Some(UnitKind::TRUCK)),
    ));
    s.push(Tap(KeyCode::Tab));
    s
}

fn walls(world: &World) -> usize {
    let all = battle(world).snapshot.buildings.iter();
    all.filter(|b| b.1.owner == PLAYER && b.1.kind.is_wall())
        .count()
}

/// Ships and transports.
fn naval() -> Vec<Do> {
    use Do::*;
    use MouseButton::{Left, Right};
    let click = |button| [Press(button), Release(button)];
    fn boat(u: &UnitView) -> bool {
        u.unit.kind.def().domain == Domain::Deep
    }
    fn freighter(u: &UnitView) -> bool {
        u.unit.kind.def().chassis == Chassis::CargoShip
    }
    fn freight(w: &World) -> Option<&UnitView> {
        let mut units = battle(w).snapshot.units.iter();
        units.find(|u| u.unit.owner == PLAYER && u.aboard > 0)
    }
    /// Of the one that is selected.
    fn depth(w: &World) -> f32 {
        let selection = w.resource::<Selection>();
        let mut units = battle(w).snapshot.units.iter();
        units
            .find(|u| selection.units.contains(&u.id))
            .map_or(9.0, |u| u.height.now)
    }
    let army = SHORES[0] + vec2(230.0, 0.0);
    let mut s = vec![See("the first state", |w, _| {
        !battle(w).snapshot.units.is_empty()
    })];
    s.push(PointUnit(boat));
    s.extend(click(Left));
    s.push(See("a click selects a submarine under water", |w, _| {
        chosen(w).len() == 1 && chosen(w)[0].0.def().domain == Domain::Deep
    }));
    s.push(Tap(KeyCode::KeyJ));
    s.push(See("J brings it up", |w, _| depth(w) == 0.0));
    s.push(Tap(KeyCode::KeyJ));
    s.push(See("J sends it down again", |w, _| depth(w) < -3.0));
    s.push(Point(army - vec2(40.0, 40.0)));
    s.push(Press(Left));
    s.push(Point(army + vec2(40.0, 40.0)));
    s.push(Release(Left));
    s.push(See("a box selects the army", |w, _| chosen(w).len() > 20));
    s.push(PointUnit(freighter));
    s.extend(click(Right));
    s.push(Await(
        "a right click on a cargo ship gets them in",
        |w, m| {
            m.count = freight(w).map_or(0, |u| u.aboard.into());
            m.count > 4
        },
    ));
    s.push(PointUnit(|u| u.aboard > 0));
    s.extend(click(Left));
    s.push(See("a click selects the ship", |w, _| {
        chosen(w).len() == 1 && chosen(w)[0].0.def().chassis == Chassis::CargoShip
    }));
    s.push(Tap(KeyCode::KeyB));
    s.push(Point(army));
    s.extend(click(Left));
    s.push(Await("B lets everybody out", |w, _| freight(w).is_none()));
    s
}

/// The chosen units.
fn ours(world: &World) -> impl Iterator<Item = &UnitView> {
    let selection = world.resource::<Selection>();
    let units = battle(world).snapshot.units.iter();
    units.filter(|u| selection.units.contains(&u.id))
}

fn ordered(world: &World, kind: UnitKind) -> usize {
    let state = &battle(world).snapshot;
    let queue = &state.economy.side[PLAYER as usize].queue;
    let making = state.buildings.iter();
    queue.iter().filter(|k| **k == kind).count()
        + making
            .filter(|b| b.1.owner == PLAYER && b.1.making == Some(kind))
            .count()
}

fn world_building(world: &World) -> Option<lso_bevy::sim::Building> {
    let id = world.resource::<Selection>().building?;
    let mut all = battle(world).snapshot.buildings.iter();
    all.find(|b| b.0 == id).map(|b| b.1)
}

pub fn add(app: &mut App, at_sea: bool) {
    app.insert_resource(Script {
        steps: if at_sea { naval() } else { script() },
        at: 0,
        since: 0.0,
        memory: Memory::default(),
        failed: 0,
    })
    .add_systems(First, play);
}

/// One step per frame.
fn play(world: &mut World) {
    let dt = world.resource::<Time<Real>>().delta_secs();
    // Shaders and the first layout need some frames.
    if world.resource::<Time<Real>>().elapsed_secs() < 3.0 {
        return;
    }
    world.resource_scope(|world, mut script: Mut<Script>| {
        let script = &mut *script;
        let Some(step) = script.steps.get(script.at) else {
            println!("{} of the controls failed", script.failed);
            world.write_message(if script.failed == 0 {
                AppExit::Success
            } else {
                AppExit::error()
            });
            return;
        };
        script.since += dt;
        let mut windows = world.query_filtered::<Entity, With<PrimaryWindow>>();
        let window = windows.single(world).unwrap();
        let mut key = |code: KeyCode, state: ButtonState| {
            world.write_message(KeyboardInput {
                key_code: code,
                logical_key: Key::Dead(None),
                state,
                text: None,
                repeat: false,
                window,
            });
        };
        match step {
            Do::Down(code) => key(*code, ButtonState::Pressed),
            Do::Up(code) => key(*code, ButtonState::Released),
            Do::Tap(code) => {
                key(*code, ButtonState::Pressed);
                key(*code, ButtonState::Released);
            }
            Do::Point(at) => {
                let height = battle(world).terrain.top(*at);
                let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<Rig>>();
                let (camera, place) = cameras.single(world).unwrap();
                let seen = camera.world_to_viewport(place, vec3(at.x, height, at.y));
                let mut window = world.get_mut::<Window>(window).unwrap();
                window.set_cursor_position(Some(seen.expect("in the picture")));
            }
            Do::PointMap(at) => {
                let side = battle(world).terrain.steps as f32 * STEP as f32;
                let mut window = world.get_mut::<Window>(window).unwrap();
                let (corner, wide) = minimap::corner(&window, 1.0);
                window.set_cursor_position(Some(corner + *at / side * wide));
            }
            Do::PointUnit(like) => {
                let battle = battle(world);
                let mut units = battle.snapshot.units.iter();
                let unit = units.find(|u| u.unit.owner == PLAYER && like(u));
                let at = unit.expect("such a unit").at;
                let at = vec3(at.x, battle.terrain.top(at), at.y);
                let mut cameras = world.query_filtered::<(&Camera, &GlobalTransform), With<Rig>>();
                let (camera, place) = cameras.single(world).unwrap();
                let seen = camera.world_to_viewport(place, at);
                let mut window = world.get_mut::<Window>(window).unwrap();
                window.set_cursor_position(Some(seen.expect("in the picture")));
            }
            Do::Type(words) => {
                for letter in words.chars() {
                    for state in [ButtonState::Pressed, ButtonState::Released] {
                        world.write_message(KeyboardInput {
                            key_code: KeyCode::KeyN,
                            logical_key: Key::Character(letter.to_string().into()),
                            state,
                            text: Some(letter.to_string().into()),
                            repeat: false,
                            window,
                        });
                    }
                }
            }
            Do::PointOn(press) => {
                let mut buttons = world.query::<(&Button, &ComputedNode, &UiGlobalTransform)>();
                let mut shown = buttons.iter(world);
                let place = shown
                    .find(|b| b.0.press == *press && b.1.size().x > 0.0)
                    .map(|b| b.2.translation);
                if place.is_none() && script.since < 5.0 {
                    return;
                }
                let mut window = world.get_mut::<Window>(window).unwrap();
                window.set_cursor_position(place);
            }
            Do::Press(button) | Do::Release(button) => {
                let state = if matches!(step, Do::Press(_)) {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                world.write_message(MouseButtonInput {
                    button: *button,
                    state,
                    window,
                });
            }
            Do::Wheel(notches) => {
                world.write_message(MouseWheel {
                    unit: MouseScrollUnit::Line,
                    x: 0.0,
                    y: *notches,
                    window,
                    phase: TouchPhase::Moved,
                });
            }
            Do::See(what, check) | Do::Await(what, check) => {
                let seen = check(world, &mut script.memory);
                let patience = if matches!(step, Do::See(..)) {
                    5.0
                } else {
                    120.0
                };
                if !seen && script.since < patience {
                    return;
                }
                if !what.is_empty() {
                    println!("{} {what}", if seen { "ok    " } else { "FAILED" });
                    if !seen {
                        // Some steps fail once in many runs; this is to see why.
                        let (p, count) = (world.resource::<Pointer>(), chosen(world).len());
                        let (armed, at, panel, tick) =
                            (p.armed, p.ground, p.on_panel, battle(world).snapshot.tick);
                        println!(
                            "       {count} chosen, armed {armed:?}, at {at:?}, on a panel: {panel}, tick {tick}"
                        );
                    }
                }
                script.failed += u32::from(!seen);
            }
        }
        script.at += 1;
        script.since = 0.0;
    });
}
