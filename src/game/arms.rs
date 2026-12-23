//! What the player can tell units to do with their weapons besides attacking: stances, ammunition, shelling a
//! place, mines and ICBMs. The keys and buttons are those of `keys.rs`.

use super::alerts::Alerts;
use super::keys::Order;
use super::select::{ATTACK, MOVE, Pings, Pointer, Selection, WORK};
use super::ui::{Press, Taps, WARM, text};
use super::{Battle, PLAYER};
use crate::sim::ammo::Ammo;
use crate::sim::arms::{Act, Stance, shells_to};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, UnitView};
use crate::sim::weapons::Weapon;
use bevy::math::vec3;
use bevy::prelude::*;

/// What some units can do with their weapons.
#[derive(Clone, Copy, Default, PartialEq)]
pub struct Abilities {
    stance: Option<Stance>,
    /// Kinds of ammunition that at least one of them can load, and what the first of those has.
    takes: [bool; Ammo::ALL.len()],
    loaded: Ammo,
    shells: bool,
    sappers: bool,
    /// ICBMs of the player that are ready, and ticks until the next one is, whoever is selected.
    pub icbms: (u32, u32),
}

impl Abilities {
    pub fn add(&mut self, unit: &UnitView) {
        if !unit.unit.kind.is_soldier() {
            return;
        }
        let def = unit.unit.kind.def();
        self.stance.get_or_insert(unit.stance);
        self.shells |= shells_to(unit.unit.kind, false).is_some();
        self.sappers |= def.has(Weapon::MineLayer);
        for (slot, weapon) in def.armed().enumerate().filter(|w| w.1.has_choice()) {
            if !self.takes[0] {
                self.loaded = unit.ammo[slot];
            }
            for (takes, ammo) in self.takes.iter_mut().zip(Ammo::ALL) {
                *takes |= weapon.takes(ammo);
            }
        }
    }

    pub fn allows(&self, order: Order) -> bool {
        match order {
            Order::Stance => self.stance.is_some(),
            Order::Ammo => self.takes[0],
            Order::Shell => self.shells,
            Order::LayMines => self.sappers,
            Order::ClearMines => self.sappers || self.shells,
            Order::Launch => self.icbms != (0, u32::MAX),
            _ => false,
        }
    }

    /// Buttons that show how things are.
    pub fn label(&self, order: Order) -> Option<String> {
        match order {
            Order::Stance => Some(self.stance?.name().into()),
            Order::Ammo => Some(self.loaded.name().into()),
            Order::Launch => Some(match self.icbms {
                (0, wait) => format!("ICBM {}s", wait.div_ceil(20)),
                (ready, _) => format!("ICBM: {ready}"),
            }),
            _ => None,
        }
    }

    /// The kind that comes after the loaded one.
    fn next_ammo(&self) -> Ammo {
        let now = self.loaded as usize;
        let count = Ammo::ALL.len();
        let next = (1..count).map(|i| (now + i) % count);
        next.map(|i| Ammo::ALL[i])
            .find(|ammo| self.takes[*ammo as usize])
            .unwrap_or_default()
    }
}

/// The line that warns of ICBMs.
#[derive(Component)]
pub struct Warning;

pub fn setup(mut commands: Commands) {
    let bar = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: px(52),
        justify_content: JustifyContent::Center,
        ..default()
    };
    let shadow = TextShadow {
        offset: Vec2::splat(1.0),
        color: Color::BLACK,
    };
    commands
        .spawn(bar)
        .with_child((Warning, text("", 20.0, WARM), shadow));
}

/// Radius of the circle that a drag from `from` to `to` means; a click is one point.
fn radius(from: Vec2, to: Vec2) -> f32 {
    let far = from.distance(to);
    if far < 15.0 {
        0.0
    } else {
        far.clamp(30.0, 1200.0)
    }
}

/// Buttons and keys, and the click or drag on the ground that says where.
pub fn command(
    taps: Res<Taps>,
    mouse: Res<ButtonInput<MouseButton>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    mut pointer: ResMut<Pointer>,
    mut pings: ResMut<Pings>,
) {
    let tapped = taps.list.iter().find_map(|t| match t.press {
        Press::Order(order) if order as u8 >= Order::Stance as u8 => Some(order),
        _ => None,
    });
    if tapped.is_none() && !pointer.armed.is_some_and(Order::is_drawn) {
        return;
    }
    let units = || selection.units.iter().copied().collect::<Vec<_>>();
    let order = |act: Act| {
        runner.send(Command::Arms {
            units: units(),
            act,
        })
    };
    if let Some(tapped) = tapped {
        let mut can = Abilities {
            icbms: battle.snapshot.arms.icbms[PLAYER as usize],
            ..default()
        };
        let all = battle.snapshot.units.iter();
        all.filter(|u| selection.units.contains(&u.id))
            .for_each(|u| can.add(u));
        if can.allows(tapped) {
            match tapped {
                Order::Stance => order(Act::Stance(can.stance.unwrap_or_default().next())),
                Order::Ammo => order(Act::Load(can.next_ammo())),
                _ => {
                    pointer.disarm();
                    pointer.armed = Some(tapped);
                }
            }
        }
        return;
    }
    if mouse.just_pressed(MouseButton::Left) && !pointer.on_panel {
        pointer.edge = pointer.ground;
    }
    if !mouse.just_released(MouseButton::Left) {
        return;
    }
    let (Some(from), Some(to), Some(armed)) = (pointer.edge, pointer.ground, pointer.armed) else {
        return;
    };
    match armed {
        Order::Shell => order(Act::Shell {
            at: from,
            radius: radius(from, to),
        }),
        Order::LayMines => order(Act::LayMines { from, to }),
        Order::ClearMines => order(Act::ClearMines(to)),
        _ => runner.send(Command::Launch {
            owner: PLAYER,
            at: to,
        }),
    }
    let at = if armed == Order::Launch { to } else { from };
    pings.show(at, ATTACK);
    pointer.disarm();
}

/// Says what the next click does.
pub fn hint(order: Order) -> Option<&'static str> {
    Some(match order {
        Order::Shell => "Shell: click a place, or drag for a whole circle",
        Order::LayMines => "Lay mines: drag a line",
        Order::ClearMines => "Clear mines: click a place",
        Order::Launch => "ICBM: click its target",
        _ => return None,
    })
}

/// Warns of every ICBM in the air.
pub fn warn(
    battle: Res<Battle>,
    mut line: Single<&mut Text, With<Warning>>,
    mut alerts: ResMut<Alerts>,
    mut told: Local<Vec<Vec2>>,
) {
    let enemies = battle.snapshot.relations.enemies(PLAYER);
    let flying = || {
        let rounds = battle.snapshot.rounds.iter();
        rounds.filter(|r| r.weapon == Weapon::Icbm)
    };
    let first = |hostile: bool| {
        flying()
            .filter(|r| (enemies >> r.owner & 1 != 0) == hostile)
            .map(|r| r.left)
            .min_by(f32::total_cmp)
    };
    let words = match (first(true), first(false)) {
        (Some(s), _) => format!("ENEMY ICBM LAUNCHED - impact in {:.0} s", s.ceil()),
        (_, Some(s)) => format!("Our ICBM hits in {:.0} s", s.ceil()),
        _ => String::new(),
    };
    if line.0 != words {
        line.0 = words;
    }
    // Each is in the list of news once, with the place where it comes down.
    told.retain(|at| flying().any(|r| r.goal == *at));
    for round in flying().filter(|r| enemies >> r.owner & 1 != 0) {
        if !told.contains(&round.goal) {
            told.push(round.goal);
            alerts.tell("Enemy ICBM", round.goal, true);
        }
    }
}

/// Outlines: what is about to be aimed, what the chosen units shell, own mines and where ICBMs come down.
pub fn show(
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    selection: Res<Selection>,
    mut gizmos: Gizmos,
) {
    let state = &battle.snapshot;
    let flat = |p: Vec2| vec3(p.x, battle.terrain.top(p) + 0.6, p.y);
    let mut ring = |at: Vec2, radius: f32, color: Color| {
        let step = std::f32::consts::TAU / 64.0;
        let circle = (0..=64).map(|i| at + Vec2::from_angle(i as f32 * step) * radius);
        gizmos.linestrip(circle.map(flat), color);
    };
    for (id, strike) in &state.arms.strikes {
        if selection.units.contains(id) {
            ring(strike.at, strike.radius.max(6.0), ATTACK);
        }
    }
    let beat = time.elapsed_secs().fract();
    for round in state.rounds.iter().filter(|r| r.weapon == Weapon::Icbm) {
        let blast = Weapon::Icbm.def().blast();
        ring(round.goal, blast, ATTACK);
        ring(round.goal, blast * (1.0 - beat), ATTACK);
    }
    let (Some(aim), Some(to)) = (pointer.armed, pointer.ground) else {
        return;
    };
    let from = pointer.edge.unwrap_or(to);
    match aim {
        Order::Shell => {
            let radius = radius(from, to);
            ring(from, radius.max(Weapon::Howitzer.def().blast()), ATTACK);
            // How far each of the first few can reach.
            let chosen = state.units.iter();
            let chosen = chosen.filter(|u| selection.units.contains(&u.id));
            let reach = chosen.filter_map(|u| Some((u.at, shells_to(u.unit.kind, false)?)));
            for (at, reach) in reach.take(6) {
                ring(at, reach, MOVE);
            }
        }
        Order::ClearMines => ring(to, 12.0, WORK),
        Order::Launch => ring(to, Weapon::Icbm.def().blast(), ATTACK),
        Order::LayMines => {
            let count = (from.distance(to) / crate::sim::mines::SPACING) as usize;
            let step = (to - from).normalize_or_zero() * crate::sim::mines::SPACING;
            for i in 0..=count.min(200) {
                ring(from + step * i as f32, 3.0, WORK);
            }
        }
        _ => {}
    }
}

/// What there is to say of the ranks of the chosen units.
pub fn ranks(battle: &Battle, selection: &Selection) -> String {
    let mut count = [0; 4];
    let units = battle.snapshot.units.iter();
    for unit in units.filter(|u| u.rank > 0 && selection.units.contains(&u.id)) {
        count[unit.rank as usize] += 1;
    }
    let names = ["", "veteran", "elite", "heroic"];
    (1..4)
        .filter(|r| count[*r] > 0)
        .map(|r| format!("   {} {}", count[r], names[r]))
        .collect()
}
