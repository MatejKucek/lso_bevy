//! The machine that plays a side. It gives the same `Command`s as a player, and it knows what a player knows: its
//! own things, what its side sees now, and what it remembers of what it has seen (`senses`).
//!
//! Every side has a mind of its own. In each tick a mind does one part of its thinking at most, and the minds take
//! turns, so that eight of them cost no more in any tick than one or two.

pub mod affairs;
pub mod air;
pub mod drops;
pub mod economy;
pub mod envoy;
pub mod forts;
pub mod navy;
pub mod orbit;
pub mod power;
pub mod production;
pub mod raid;
pub mod repair;
pub mod sea;
pub mod senses;
pub mod sites;
pub mod traits;
pub mod war;

#[cfg(test)]
mod tests;

use super::air::Flight;
use super::airfield::Airfields;
use super::arms::Tasks;
use super::base::Rules;
use super::fight::Gun;
use super::mines::Mines;
use super::nation::{Nations, powers::Powers, regard::Regards};
use super::orbital::Orbit;
use super::orders::{Command, Inbox};
use super::outcome::Outcome;
use super::pit::Pits;
use super::transport::{Lift, Passenger};
use super::travel::{Order, Route};
use super::vision::Vision;
use super::work::Work;
use super::works::barter::Barter;
use super::works::market::Market;
use super::works::territory::Territory;
use super::works::trench::Trenches;
use super::{Building, Health, Height, Land, OWNERS, Pos, Relations, Sea, Seen, Stats, Unit};
use crate::nav::Nav;
use bevy::ecs::system::SystemParam;
use bevy::math::Vec2;
use bevy::prelude::*;
use senses::Senses;
use traits::Traits;

/// Everything a mind can look at. What of it belongs to others is only for `Senses` to read.
#[derive(SystemParam)]
pub struct View<'w, 's> {
    pub nav: Res<'w, Nav>,
    pub sea: Res<'w, Sea>,
    pub land: Res<'w, Land>,
    pub rules: Res<'w, Rules>,
    pub pits: Res<'w, Pits>,
    pub sides: Res<'w, super::economy::Economy>,
    pub territory: Res<'w, Territory>,
    pub relations: Res<'w, Relations>,
    pub powers: Res<'w, Powers>,
    pub nations: Res<'w, Nations>,
    pub vision: Res<'w, Vision>,
    pub market: Res<'w, Market>,
    pub convoys: Res<'w, super::convoy::Convoys>,
    pub fields: Res<'w, Airfields>,
    pub tasks: Res<'w, Tasks>,
    pub outcome: Res<'w, Outcome>,
    pub lift: Res<'w, Lift>,
    pub orbit: Res<'w, Orbit>,
    pub stats: Res<'w, Stats>,
    pub trenches: Res<'w, Trenches>,
    pub mines: Res<'w, Mines>,
    /// Only in the world.
    pub regards: Option<Res<'w, Regards>>,
    pub barter: Option<Res<'w, Barter>>,
    pub buildings: Query<'w, 's, (Entity, &'static Building, &'static Health), Without<Unit>>,
    pub units: Query<'w, 's, Seenable>,
    pub passengers: Query<'w, 's, (Entity, &'static Passenger)>,
}

type Seenable = (
    Entity,
    &'static Unit,
    &'static Pos,
    &'static Height,
    &'static Health,
    &'static Order,
    &'static Route,
    &'static Gun,
    &'static Seen,
    &'static Work,
    &'static Flight,
);

/// What one side thinks.
#[derive(serde::Serialize)]
pub struct Mind {
    pub owner: u8,
    pub traits: Traits,
    /// Where its base was at the start.
    pub home: Vec2,
    pub senses: Senses,
    pub economy: economy::Planner,
    pub production: production::Planner,
    pub war: war::Planner,
    pub raid: raid::Planner,
    pub air: air::Planner,
    pub sea: sea::Planner,
    pub navy: navy::Planner,
    pub forts: forts::Planner,
    pub drops: drops::Planner,
    pub envoy: envoy::Planner,
    /// How it goes for it, and whether that is the end.
    pub fate: affairs::Fate,
    /// Tick in which it last thought about making friends.
    asked: u32,
    /// Tick up to which it keeps the peace with each side; 0 while there is none.
    truce: super::Each<u32>,
    /// Where its rockets and warheads come down, and the tick after which it looks at the place anew.
    strikes: Vec<(Vec2, u32)>,
    /// Grows with every choice that is left to chance.
    dice: u32,
}

impl Mind {
    fn new(owner: u8, view: &View) -> Self {
        let rules = &view.rules;
        let traits = Traits::of(rules.level[owner as usize], rules.character[owner as usize]);
        Self {
            owner,
            traits,
            home: Vec2::ZERO,
            senses: Senses::default(),
            economy: economy::Planner::default(),
            production: production::Planner::default(),
            war: war::Planner::default(),
            raid: raid::Planner::default(),
            air: air::Planner::default(),
            sea: sea::Planner::default(),
            navy: navy::Planner::default(),
            forts: forts::Planner::default(),
            drops: drops::Planner::default(),
            envoy: envoy::Planner::new(view.regards.is_some()),
            fate: affairs::Fate::default(),
            asked: 0,
            truce: super::Each::default(),
            strikes: Vec::new(),
            dice: u32::from(owner) * 7919 + 1,
        }
    }

    /// Between 0 and 1. The same match always throws the same.
    fn chance(&mut self) -> f32 {
        self.dice = self
            .dice
            .wrapping_mul(1_664_525)
            .wrapping_add(1_013_904_223);
        (self.dice >> 8) as f32 / (1 << 24) as f32
    }
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Machine {
    pub minds: super::Each<Option<Box<Mind>>>,
}

/// Lets every mind take its next step.
pub fn think(mut machine: ResMut<Machine>, view: View, mut inbox: ResMut<Inbox>) {
    let tick = view.nav.tick;
    for (owner, place) in machine.minds.iter_mut().enumerate() {
        let plays = view.rules.machine[owner] && !view.rules.is_old(owner);
        if !plays || !view.outcome.is_in(owner as u8) {
            continue;
        }
        let mind = place.get_or_insert_with(|| Box::new(Mind::new(owner as u8, &view)));
        let every = mind.traits.every;
        // The first look comes at once, so that nobody loses the start to where he sits.
        // Neighbours in the list are far apart in time, so that few players take turns as evenly as many.
        let turn = (owner as u32).reverse_bits() >> (32 - OWNERS.ilog2());
        let step = (tick + turn * every / OWNERS as u32) % every;
        if mind.senses.tick == 0 {
            mind.look(&view);
            continue;
        }
        let orders = &mut inbox.0;
        match step {
            0 => mind.look(&view),
            1 => mind.trade(&view, orders),
            2 => mind.build(&view, orders),
            3 => mind.produce(&view, orders),
            4 => mind.command(&view, orders),
            5 => {
                mind.keep_up(&view, orders);
                mind.mend(&view, orders);
                mind.spend_on_convoys(&view, orders);
            }
            6 => mind.study(&view, orders),
            7 => mind.fly(orders),
            8 => mind.sail(&view, orders),
            9 => mind.launch(&view, orders),
            10 => mind.orbit(&view, orders),
            11 => mind.fortify(&view, orders),
            12 => mind.jump(&view, orders),
            13 => mind.dive(&view, orders),
            14 => mind.give_up(&view, orders),
            _ => {}
        }
    }
}

/// Orders of a mind.
pub type Orders = Vec<Command>;
