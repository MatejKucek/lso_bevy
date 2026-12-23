//! The page of the grid of units on which a player puts together units of his own: a chassis, weapons and
//! equipment. Above it are those he has saved, which are ordered like all others.

use super::panel::{self, Shown};
use super::select::Pointer;
use super::ui::{Button, FAINT, LIVELY, Press, TEXT, Taps, WARM, Wall, button, card, text, view};
use super::{Battle, PLAYER};
use crate::sim::designs::{self, Design, Module};
use crate::sim::orders::Command;
use crate::sim::runner::Runner;
use crate::sim::units::{Category, Chassis, UnitDef, UnitKind};
use crate::sim::weapons::Weapon;
use bevy::prelude::*;

/// What a button of this page stands for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Pick {
    Chassis(Chassis),
    Weapon(Weapon),
    Module(Module),
    Save,
    /// Takes the design off the list.
    Forget,
    /// Orders one of the saved ones, or takes it to pieces to change it.
    Make(usize),
    Change(usize),
}

/// The design that is being put together.
#[derive(Resource)]
pub struct Bench(pub Design);

impl Default for Bench {
    fn default() -> Self {
        Self(Design::bare(Chassis::Tank))
    }
}

/// Texts of the page.
#[derive(Component, Clone, Copy)]
pub enum Words {
    Saved(usize),
    Count(usize),
    Weapon(Weapon),
    Result,
}

/// A saved design; those that do not exist are not shown.
#[derive(Component)]
pub struct Place(usize);

const WIDE: f32 = 1130.0;

fn row() -> Node {
    Node {
        flex_wrap: FlexWrap::Wrap,
        max_width: px(WIDE),
        align_items: AlignItems::Center,
        ..default()
    }
}

/// The keys of the saved ones.
fn keys() -> impl Iterator<Item = (KeyCode, &'static str)> {
    let lines = [&panel::TOP[..8], &panel::MIDDLE[..8]];
    lines.into_iter().flatten().copied()
}

pub fn build(page: &mut ChildSpawnerCommands) {
    let column = Node {
        flex_direction: FlexDirection::Column,
        ..default()
    };
    page.spawn((column, Wall)).with_children(|page| {
        page.spawn(row()).with_children(|saved| {
            for (i, (_, key)) in keys().take(designs::MOST).enumerate() {
                let node = Node {
                    flex_direction: FlexDirection::Column,
                    align_items: AlignItems::Start,
                    display: Display::None,
                    ..card(276.0, 0.0)
                };
                saved
                    .spawn((Place(i), node, button(Press::Design(Pick::Make(i)))))
                    .with_children(|card| {
                        card.spawn((Words::Saved(i), text(key, 12.0, TEXT)));
                        card.spawn(row()).with_children(|line| {
                            line.spawn((
                                Node {
                                    padding: UiRect::axes(px(6), px(1)),
                                    margin: UiRect::right(px(8)),
                                    ..default()
                                },
                                button(Press::Design(Pick::Change(i))),
                            ))
                            .with_child(text("change", 11.0, FAINT));
                            line.spawn((Words::Count(i), text("", 12.0, LIVELY)));
                        });
                    });
            }
        });
        for category in Category::ALL {
            page.spawn(row()).with_children(|line| {
                line.spawn(card(112.0, 20.0))
                    .with_child(text(category.name(), 12.0, FAINT));
                for chassis in category.rows() {
                    if *chassis == Chassis::Worker {
                        continue;
                    }
                    let press = Press::Design(Pick::Chassis(*chassis));
                    line.spawn((card(0.0, 20.0), button(press)))
                        .with_child(text(chassis.def().name, 12.0, TEXT));
                }
            });
        }
        page.spawn(row()).with_children(|line| {
            line.spawn(card(112.0, 20.0))
                .with_child(text("Weapons", 12.0, FAINT));
            for weapon in Weapon::ALL {
                let press = Press::Design(Pick::Weapon(weapon));
                line.spawn((card(0.0, 24.0), button(press)))
                    .with_child((Words::Weapon(weapon), text("", 12.0, TEXT)));
            }
        });
        page.spawn(row()).with_children(|line| {
            line.spawn(card(112.0, 20.0))
                .with_child(text("Equipment", 12.0, FAINT));
            for module in Module::ALL {
                let press = Press::Design(Pick::Module(module));
                let words = format!("{}  {:.0} t", module.name(), module.mass());
                line.spawn((card(0.0, 24.0), button(press)))
                    .with_child(text(words, 12.0, TEXT));
            }
        });
        page.spawn(row()).with_children(|line| {
            for (pick, name) in [(Pick::Save, "Save"), (Pick::Forget, "Forget")] {
                line.spawn((card(80.0, 28.0), button(Press::Design(pick))))
                    .with_child(text(name, 14.0, TEXT));
            }
            let node = Node {
                margin: UiRect::left(px(8)),
                max_width: px(WIDE - 200.0),
                ..default()
            };
            line.spawn(node)
                .with_child((Words::Result, text("", 13.0, TEXT)));
        });
    });
}

fn is_open(pointer: &Pointer, shown: &Shown) -> bool {
    pointer.grid == Some(panel::Grid::Units) && shown.page(panel::Grid::Units) == panel::DESIGNS
}

pub fn act(
    keyboard: Res<ButtonInput<KeyCode>>,
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    pointer: Res<Pointer>,
    mut shown: ResMut<Shown>,
    mut bench: ResMut<Bench>,
) {
    if !is_open(&pointer, &shown) {
        return;
    }
    let own = &battle.snapshot.designs.own[PLAYER as usize];
    let control = keyboard.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight]);
    let shift = keyboard.any_pressed([KeyCode::ShiftLeft, KeyCode::ShiftRight]);
    let mut make = |i: usize, back: bool| {
        if let Some(kind) = own.get(i) {
            panel::order(&runner, &battle, &mut shown, *kind, back, shift);
        }
    };
    let pressed = keys().position(|k| keyboard.just_pressed(k.0));
    if let Some(i) = pressed {
        make(i, control);
    }
    let picks = taps.list.iter().filter_map(|t| match t.press {
        Press::Design(pick) => Some((pick, t.right)),
        _ => None,
    });
    for (pick, right) in picks {
        match pick {
            Pick::Make(i) => make(i, right),
            Pick::Change(i) => {
                if let Some(design) = own.get(i).and_then(|k| k.design()) {
                    bench.0 = *design;
                }
            }
            Pick::Chassis(chassis) => bench.0 = moved(&bench.0, chassis),
            Pick::Weapon(weapon) if right => bench.0.disarm(weapon),
            Pick::Weapon(weapon) => bench.0.arm(weapon),
            Pick::Module(module) => bench.0.switch(module),
            Pick::Save => runner.send(Command::Design(designs::Job::Keep {
                owner: PLAYER,
                design: bench.0,
            })),
            Pick::Forget => {
                if let Some(kind) = saved(own, &bench.0) {
                    runner.send(Command::Design(designs::Job::Drop {
                        owner: PLAYER,
                        kind,
                    }));
                }
            }
        }
    }
}

/// The same on another chassis, as far as it fits there.
fn moved(design: &Design, chassis: Chassis) -> Design {
    let mut new = Design::bare(chassis);
    design.armed().for_each(|w| new.arm(w));
    let fits = design.equipped().filter(|m| m.fits(chassis));
    fits.for_each(|m| new.switch(m));
    new
}

fn saved(own: &[UnitKind], design: &Design) -> Option<UnitKind> {
    own.iter().copied().find(|k| k.design() == Some(design))
}

pub fn write(
    battle: Res<Battle>,
    pointer: Res<Pointer>,
    shown: Res<Shown>,
    bench: Res<Bench>,
    mut buttons: Query<(&mut Button, &mut Node, Option<&Place>)>,
    mut texts: Query<(&Words, &mut Text, &mut TextColor)>,
) {
    let changed = battle.is_changed() || bench.is_changed() || pointer.is_changed();
    if !is_open(&pointer, &shown) || !changed {
        return;
    }
    let design = &bench.0;
    let own = &battle.snapshot.designs.own[PLAYER as usize];
    let side = &battle.snapshot.economy.side[PLAYER as usize];
    let nation = &battle.snapshot.nation;
    let lacks = |chassis: Chassis| nation.nations.lacks_for_chassis(PLAYER, chassis);
    let count = |w: Weapon| design.armed().filter(|a| *a == w).count();
    let fault = design.fault();
    let known = saved(own, design).is_some();
    let fit = designs::weapons(design.chassis);
    let (mounts, extras) = design.room();
    for (mut button, mut node, place) in &mut buttons {
        let Press::Design(pick) = button.press else {
            continue;
        };
        let (on, off, there) = match pick {
            Pick::Chassis(c) => (c == design.chassis, false, true),
            Pick::Weapon(w) => {
                let full = design.armed().count() >= mounts;
                (count(w) > 0, full && count(w) == 0, fit.contains(&w))
            }
            Pick::Module(m) => {
                let on = design.equipped().any(|e| e == m);
                let full = design.equipped().count() >= extras;
                (on, full && !on, m.fits(design.chassis) && extras > 0)
            }
            Pick::Save => (
                false,
                fault.is_some() || known || own.len() >= designs::MOST,
                true,
            ),
            Pick::Forget => (false, !known, true),
            Pick::Make(i) => (
                own.get(i).is_some_and(|k| k.design() == Some(design)),
                false,
                true,
            ),
            Pick::Change(_) => (false, false, true),
        };
        let there = there && place.is_none_or(|p| p.0 < own.len());
        view(&mut node, there);
        if (button.on, button.off) != (on, off) {
            (button.on, button.off) = (on, off);
        }
    }
    let state = &battle.snapshot;
    for (words, mut text, mut color) in &mut texts {
        let mut shade = TEXT;
        let line = match *words {
            Words::Saved(i) => {
                let Some(kind) = own.get(i) else { continue };
                let key = keys().nth(i).map_or("", |k| k.1);
                let price = match lacks(kind.def().chassis) {
                    Some(perk) => format!("research {} first (N)", perk.def().name),
                    None => panel::short_price(&panel::today(&kind.def().cost, nation)),
                };
                format!("{key}  {}\n{price}", kind.def().name)
            }
            Words::Count(i) => {
                let Some(kind) = own.get(i) else { continue };
                shade = LIVELY;
                match panel::ordered(state, *kind) {
                    0 => String::new(),
                    n => format!("x{n}"),
                }
            }
            Words::Weapon(w) => {
                let times = match count(w) {
                    0 | 1 => String::new(),
                    n => format!("{n} x "),
                };
                format!("{times}{}  {:.1} t", w.def().name, w.def().mass)
            }
            Words::Result => {
                let def = UnitDef::of(design, "");
                let cost = panel::today(&def.cost, nation);
                let short = !side.can_pay(cost.money, cost.people)
                    || (0..3).any(|g| side.stock[g] < cost.goods[g]);
                shade = if fault.is_some() || short { WARM } else { TEXT };
                let locked = lacks(design.chassis).map_or(String::new(), |p| {
                    format!("  Research {} first (N)", p.def().name)
                });
                let load = design.mass() / design.chassis.def().class.load();
                format!(
                    "{}{locked}\n{} of {mounts} weapons, {} of {extras} equipment, {:.1} t, {:.0} % of what it can carry\n{}",
                    fault.map_or_else(|| design.name(), String::from),
                    design.armed().count(),
                    design.equipped().count(),
                    design.mass(),
                    load * 100.0,
                    panel::about(&def, nation),
                )
            }
        };
        if text.0 != line {
            text.0 = line;
        }
        color.set_if_neq(TextColor(shade));
    }
}
