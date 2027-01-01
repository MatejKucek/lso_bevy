//! Airfields: runways, the taxiways that join parking places, hangars and factories to them, and who may use
//! what. Ports the rules of `RunwayField` and `TaxiwayField`, but nobody has to draw taxiways: each runway has
//! a line along either side, and whatever stands near enough gets a straight way to it.
//!
//! All traffic of a runway goes round in one direction, starts and landings alike, so nobody meets head on.

use super::air::{Flight, Phase};
use super::buildings::BuildingKind;
use super::frame::Frame;
use super::terrain::{FLATTEN_REACH, Terrain};
use super::units::{Class, UnitKind};
use super::{Building, Land, Unit};
use crate::nav::{Nav, NavMap, Shape};
use crate::same::{self, SameAngle};
use bevy::math::{Vec2, vec2};
use bevy::prelude::*;
use std::sync::Arc;

/// Distance of the line for taxiing from the middle of the runway, and half the width of a taxiway.
pub const ASIDE: f32 = 40.0;
pub const HALF_WIDTH: f32 = 10.0;
/// The lines meet the runway this far before its ends.
pub const END: f32 = 8.0;
/// Longest way from a parking place to the line.
const LINK: f32 = 220.0;
/// Most that is dug away or filled up to make a place level.
const EARTHWORK: f32 = 12.0;
/// Ticks between two starts and between two landings, and how long either side may keep the other waiting.
const GAP: [u32; 2] = [4, 60];
const TURN: u32 = 160;

pub const OUT: usize = 0;
pub const IN: usize = 1;

/// How a place is joined to a runway: from its gate straight to the foot on the line.
#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Link {
    pub strip: Entity,
    pub gate: Vec2,
    pub foot: Vec2,
    /// Of the runway, as the sign across it.
    pub side: f32,
}

#[derive(serde::Serialize)]
pub struct Strip {
    pub id: Entity,
    pub owner: u8,
    pub frame: Frame,
    /// Everybody starts and lands in this direction along the runway. It only changes when nobody is there.
    pub way: f32,
    /// Whose turn it is, and since when.
    turn: usize,
    since: u32,
    last: [u32; 2],
    /// Aircraft on the runway or cleared for it, those that waited for that in the last tick and those that
    /// do so far in this one.
    pub active: [u16; 2],
    waiting: [u16; 2],
    pub asks: [u16; 2],
    /// Everybody who relies on `way`.
    pub users: u16,
}

impl Strip {
    /// Direction in which everybody goes.
    pub fn ahead(&self) -> Vec2 {
        same::from_angle(self.frame.angle) * self.way
    }

    /// Where the line at this side meets the runway: at the end where starts begin, or at the other one.
    pub fn corner(&self, start: bool, side: f32) -> Vec2 {
        let along = (self.frame.half.x - END) * if start { -self.way } else { self.way };
        self.frame.outer(vec2(along, side * ASIDE))
    }

    pub fn threshold(&self) -> Vec2 {
        let along = (self.frame.half.x - END) * -self.way;
        self.frame.outer(vec2(along, 0.0))
    }

    /// Begins a tick.
    pub fn count_anew(&mut self) {
        (self.waiting, self.asks) = (self.asks, [0; 2]);
        self.active = [0; 2];
        self.users = 0;
    }

    /// Joins those who go round here. The first one chooses the direction.
    pub fn join(&mut self, way: f32) {
        if self.users == 0 {
            self.way = way;
        }
        self.users += 1;
    }

    /// Somebody stands where all starts begin.
    pub fn hold(&mut self, tick: u32) {
        self.last[OUT] = tick;
    }

    /// Asks for the runway, to be there in this many ticks. Starts and landings take turns when both want it.
    pub fn clear_for(&mut self, what: usize, tick: u32, after: u32) -> bool {
        self.asks[what] += 1;
        let other = 1 - what;
        if self.active[other] > 0 || tick + after < self.last[what] + GAP[what] {
            return false;
        }
        let over = tick >= self.since + TURN;
        if self.turn != what {
            if self.waiting[other] > 0 && !over {
                return false;
            }
            (self.turn, self.since) = (what, tick);
        } else if self.waiting[other] > 0 && over {
            return false;
        }
        self.last[what] = tick + after;
        self.active[what] += 1;
        true
    }
}

/// A parking place or hangar. An aircraft keeps it for as long as it lives.
#[derive(serde::Serialize)]
pub struct Spot {
    pub id: Entity,
    pub owner: u8,
    pub kind: BuildingKind,
    pub frame: Frame,
    pub link: Option<Link>,
    pub taken: Option<Entity>,
}

impl Spot {
    /// The direction in which one leaves.
    pub fn exit(&self) -> f32 {
        self.link.map_or(self.frame.angle, |l| {
            (l.gate - self.frame.at).same_to_angle()
        })
    }
}

/// An aerial factory, whose planes roll out of it.
#[derive(serde::Serialize)]
pub struct Work {
    pub id: Entity,
    pub owner: u8,
    pub frame: Frame,
    pub link: Option<Link>,
}

/// Slots on the deck of an aircraft carrier.
pub const SLOTS: usize = 8;

/// Height of a carrier's deck above the water, and where between its islands aircraft stand, in halves of its length.
const CARRIER_DECK: f32 = 12.43;
const BESIDE_ISLANDS: [f32; 4] = [-0.83, -0.60, 0.0, 0.59];

#[derive(serde::Serialize)]
pub struct Deck {
    pub id: Entity,
    pub owner: u8,
    pub at: Vec2,
    pub angle: f32,
    pub velocity: Vec2,
    /// Of the deck above the water.
    pub height: f32,
    half: Vec2,
    /// Its bridge and chimneys stand on the right side.
    islands: bool,
    pub slots: [Option<Entity>; SLOTS],
    /// When somebody started or landed last.
    pub last: u32,
}

impl Deck {
    pub fn new(
        id: Entity,
        owner: u8,
        kind: UnitKind,
        at: Vec2,
        angle: f32,
        velocity: Vec2,
    ) -> Self {
        let def = kind.def();
        let islands = def.chassis == super::units::Chassis::Carrier;
        Self {
            id,
            owner,
            at,
            angle,
            velocity,
            height: if islands {
                CARRIER_DECK
            } else {
                (def.beam * 0.55).max(1.5)
            },
            half: vec2(def.radius, def.beam),
            islands,
            slots: [None; SLOTS],
            last: 0,
        }
    }

    /// Two rows of four.
    pub fn place(&self, slot: u8) -> Vec2 {
        let row = f32::from(slot / 2) - 1.5;
        let side = if slot.is_multiple_of(2) { -1.0 } else { 1.0 };
        let along = if self.islands && side > 0.0 {
            BESIDE_ISLANDS[usize::from(slot / 2) % 4]
        } else {
            row * 1.35 / 4.0
        };
        let p = vec2(along * self.half.x, side * self.half.y * 0.22);
        self.at + same::from_angle(self.angle).rotate(p)
    }

    /// Decks only have room for one at a time.
    pub fn clear(&mut self, tick: u32) -> bool {
        let free = tick >= self.last + 20;
        if free {
            self.last = tick;
        }
        free
    }
}

/// Where an aircraft lives: a spot, or a slot of a deck.
#[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Serialize)]
pub struct Home {
    pub id: Entity,
    pub slot: u8,
}

#[derive(Resource, Default, serde::Serialize)]
pub struct Airfields {
    pub strips: Vec<Strip>,
    pub spots: Vec<Spot>,
    pub works: Vec<Work>,
    pub decks: Vec<Deck>,
    /// Taxiways, for the picture and to keep them free.
    pub ways: Arc<Vec<Frame>>,
    /// Changes whenever a building does.
    stamp: u64,
}

/// Buildings that belong to an airfield; they need level ground.
pub fn belongs(kind: BuildingKind) -> bool {
    use BuildingKind::*;
    matches!(kind, Runway | Parking | Hangar | AerialFactory)
}

/// The shortest straight way from the building to a runway's line, if nothing stands in it.
pub fn link(
    map: &NavMap,
    strips: impl Iterator<Item = (Entity, Frame)>,
    parking: &[Frame],
    kind: BuildingKind,
    frame: &Frame,
) -> Option<Link> {
    let half = frame.half;
    let (deep, wide) = (half.y + 4.0, half.x + 1.0);
    // Hangars and factories have a door at either end, a parking place is open all around.
    let gates = [
        vec2(0.0, deep),
        vec2(0.0, -deep),
        vec2(wide, 0.0),
        vec2(-wide, 0.0),
    ];
    let gates = &gates[..if kind == BuildingKind::Parking { 4 } else { 2 }];
    let mut best: Option<(f32, Link)> = None;
    for (id, strip) in strips {
        let q = strip.inner(frame.at);
        let side = if q.y < 0.0 { -1.0 } else { 1.0 };
        let last = strip.half.x - END;
        let foot = strip.outer(vec2(q.x.clamp(-last, last), side * ASIDE));
        let gate = gates.iter().map(|g| frame.outer(*g)).min_by(|a, b| {
            a.distance_squared(foot)
                .total_cmp(&b.distance_squared(foot))
        });
        let Some(gate) = gate else { continue };
        let far = gate.distance(foot);
        if far > LINK || best.as_ref().is_some_and(|b| b.0 <= far) {
            continue;
        }
        let way = Frame::between(gate, foot, 4.0);
        let in_the_way = |p: &Frame| p.at.distance_squared(frame.at) > 1.0 && p.overlaps(&way);
        if map.clear(gate, foot) && !parking.iter().any(in_the_way) {
            let link = Link {
                strip: id,
                gate,
                foot,
                side,
            };
            best = Some((far, link));
        }
    }
    best.map(|b| b.1)
}

/// Digs away and fills up until the building stands level. Tells where the ground has changed.
pub fn level(land: &mut Land, kind: BuildingKind, frame: Frame) -> Option<(Vec2, Vec2)> {
    if !belongs(kind) || land.terrain.is_level() {
        return None;
    }
    let height = land.terrain.relief(&frame)[1].max(1.0);
    let built = land.built.iter().filter_map(|(_, shape)| match *shape {
        Shape::Box {
            middle,
            half,
            angle,
        } => Some(Frame {
            at: middle,
            half,
            angle,
        }),
        _ => None,
    });
    let near = frame.grown(FLATTEN_REACH);
    let keep: Vec<Frame> = built
        .chain(land.flat.iter().map(|f| f.1))
        .filter(|f| f.overlaps(&near))
        .collect();
    Arc::make_mut(&mut land.terrain).flatten(&frame, height, &keep);
    Some(near.grown(4.0).bounds())
}

/// Ground that can be made level for it.
pub fn levels(terrain: &Terrain, frame: &Frame) -> bool {
    let [low, mean, high] = terrain.relief(frame);
    mean.max(1.0) - low < EARTHWORK && high - mean < EARTHWORK
}

/// Finds out what is joined to what, whenever something has been put up or torn down.
pub fn survey(
    nav: Res<Nav>,
    land: Res<Land>,
    mut fields: ResMut<Airfields>,
    buildings: Query<(Entity, &Building)>,
) {
    let own = || buildings.iter().filter(|(_, b)| b.done && belongs(b.kind));
    let mut stamp = land.built.len() as u64;
    let mut any = false;
    for (id, _) in own() {
        any = true;
        stamp = stamp.rotate_left(7) ^ id.to_bits();
    }
    if !any {
        stamp = 0;
    }
    let fields = &mut *fields;
    if stamp == fields.stamp {
        return;
    }
    fields.stamp = stamp;
    let old = std::mem::take(&mut fields.strips);
    for (id, b) in own().filter(|(_, b)| b.kind == BuildingKind::Runway) {
        let before = old.iter().find(|s| s.id == id);
        fields.strips.push(Strip {
            id,
            owner: b.owner,
            frame: b.frame(),
            way: before.map_or(1.0, |s| s.way),
            turn: before.map_or(OUT, |s| s.turn),
            since: before.map_or(0, |s| s.since),
            last: before.map_or([0; 2], |s| s.last),
            active: [0; 2],
            waiting: [0; 2],
            asks: [0; 2],
            users: 0,
        });
    }
    let parking: Vec<Frame> = own()
        .filter(|(_, b)| b.kind == BuildingKind::Parking)
        .map(|(_, b)| b.frame())
        .collect();
    let mut ways = Vec::new();
    let mut sides = vec![[false; 2]; fields.strips.len()];
    fields.spots.clear();
    fields.works.clear();
    for (id, b) in own().filter(|(_, b)| b.kind != BuildingKind::Runway) {
        let frame = b.frame();
        let strips = fields.strips.iter().filter(|s| s.owner == b.owner);
        let strips = strips.map(|s| (s.id, s.frame));
        let link = link(&nav.map, strips, &parking, b.kind, &frame);
        if let Some(link) = &link {
            let edge = frame.near(link.gate);
            ways.push(Frame::between(edge, link.foot, HALF_WIDTH * 0.8));
            let strip = fields.strips.iter().position(|s| s.id == link.strip);
            sides[strip.expect("a runway")][usize::from(link.side > 0.0)] = true;
        }
        if b.kind == BuildingKind::AerialFactory {
            fields.works.push(Work {
                id,
                owner: b.owner,
                frame,
                link,
            });
        } else {
            fields.spots.push(Spot {
                id,
                owner: b.owner,
                kind: b.kind,
                frame,
                link,
                taken: None,
            });
        }
    }
    for (strip, sides) in fields.strips.iter().zip(sides) {
        for (side, _) in [-1.0, 1.0].into_iter().zip(sides).filter(|s| s.1) {
            let ends = [true, false].map(|start| strip.corner(start, side));
            let way = (ends[1] - ends[0]).normalize_or_zero() * HALF_WIDTH;
            ways.push(Frame::between(ends[0] - way, ends[1] + way, HALF_WIDTH));
            for end in ends {
                let edge = strip.frame.near(end);
                ways.push(Frame::between(end, edge, HALF_WIDTH));
            }
        }
    }
    fields.ways = Arc::new(ways);
}

impl Airfields {
    pub fn spot(&self, id: Entity) -> Option<&Spot> {
        self.spots.iter().find(|s| s.id == id)
    }

    pub fn deck(&self, id: Entity) -> Option<&Deck> {
        self.decks.iter().find(|d| d.id == id)
    }

    pub fn strip(&mut self, id: Entity) -> Option<&mut Strip> {
        self.strips.iter_mut().find(|s| s.id == id)
    }

    /// The free place for this aircraft that is nearest to `near`. Planes need one with a way to a runway.
    pub fn free_home(&self, kind: UnitKind, owner: u8, near: Vec2) -> Option<Home> {
        let def = kind.def();
        let spots = self.spots.iter().filter(|s| {
            s.owner == owner
                && s.taken.is_none()
                && s.kind.houses(def.class)
                && (s.link.is_some() || def.hovers())
        });
        let spots = spots.map(|s| (s.frame.at, Home { id: s.id, slot: 0 }));
        let decks = self.decks.iter().filter(|d| d.owner == owner);
        let decks = decks.filter_map(|d| {
            let slot = d.slots.iter().position(Option::is_none)? as u8;
            Some((d.at, Home { id: d.id, slot }))
        });
        spots
            .chain(decks)
            .min_by(|a, b| {
                let far = |p: Vec2| p.distance_squared(near);
                far(a.0).total_cmp(&far(b.0))
            })
            .map(|h| h.1)
    }

    /// The own building nearest to `p` where craft that hover get ammunition.
    pub fn supply(&self, owner: u8, p: Vec2) -> Option<Frame> {
        let spots = self.spots.iter().map(|s| (s.owner, s.frame));
        let works = self.works.iter().map(|w| (w.owner, w.frame));
        spots
            .chain(works)
            .filter(|s| s.0 == owner)
            .map(|s| s.1)
            .min_by(|a, b| {
                let far = |f: &Frame| f.at.distance_squared(p);
                far(a).total_cmp(&far(b))
            })
    }

    /// Notes that the aircraft lives there. Fails if somebody else does.
    pub fn claim(&mut self, who: Entity, home: Home) -> bool {
        let place = if let Some(spot) = self.spots.iter_mut().find(|s| s.id == home.id) {
            &mut spot.taken
        } else if let Some(deck) = self.decks.iter_mut().find(|d| d.id == home.id) {
            &mut deck.slots[home.slot as usize]
        } else {
            return false;
        };
        *place.get_or_insert(who) == who
    }

    /// Where this building or carrier of an airfield is.
    pub fn place_of(&self, id: Entity) -> Option<Vec2> {
        let spots = self.spots.iter().map(|s| (s.id, s.frame.at));
        let strips = self.strips.iter().map(|s| (s.id, s.frame.at));
        let works = self.works.iter().map(|w| (w.id, w.frame.at));
        let decks = self.decks.iter().map(|d| (d.id, d.at));
        let mut all = spots.chain(strips).chain(works).chain(decks);
        all.find(|p| p.0 == id).map(|p| p.1)
    }

    /// Lets the aircraft move to the free place nearest to `near`. If there is none, it keeps its own.
    pub fn settle(&mut self, who: Entity, unit: &Unit, flight: &mut Flight, near: Vec2) {
        let own = flight.home.and_then(|h| self.place_of(h.id));
        let free = self.free_home(unit.kind, unit.owner, near);
        let place = free.and_then(|h| Some((h, self.place_of(h.id)?)));
        if let Some((home, at)) = place
            && own.is_none_or(|own| at.distance(near) < own.distance(near))
            && self.claim(who, home)
            && let Some(old) = flight.home.replace(home)
        {
            self.leave(who, old);
            let strip = |id| self.way_out(id).map(|l| l.strip);
            if flight.phase == Phase::Parked && strip(old.id) != strip(home.id) {
                flight.from = Some(old.id);
            }
        }
    }

    fn leave(&mut self, who: Entity, home: Home) {
        let spot = self.spots.iter_mut().find(|s| s.id == home.id);
        let deck = self.decks.iter_mut().find(|d| d.id == home.id);
        let place = spot
            .map(|s| &mut s.taken)
            .or(deck.map(|d| &mut d.slots[home.slot as usize]));
        if let Some(place) = place.filter(|p| **p == Some(who)) {
            *place = None;
        }
    }

    /// Finds the aircraft a place to live and notes it.
    pub fn book(&mut self, who: Entity, kind: UnitKind, owner: u8, near: Vec2) -> Option<Home> {
        let home = self.free_home(kind, owner, near)?;
        self.claim(who, home).then_some(home)
    }

    /// Planes for which there is still a place at the factory's runway; only those roll out of it.
    pub fn room_at(&self, factory: Entity, class: Class) -> usize {
        self.homes_at(factory, class).count()
    }

    fn homes_at(&self, factory: Entity, class: Class) -> impl Iterator<Item = &Spot> {
        let strip = self.way_out(factory).map(|l| l.strip);
        self.spots
            .iter()
            .filter(move |s| s.taken.is_none() && s.kind.houses(class))
            .filter(move |s| strip.is_some() && s.link.map(|l| l.strip) == strip)
    }

    /// The one of these places that is nearest to the factory.
    pub fn home_at(&self, factory: Entity, class: Class) -> Option<Home> {
        let from = self.works.iter().find(|w| w.id == factory)?.frame.at;
        self.homes_at(factory, class)
            .min_by(|a, b| {
                let far = |s: &Spot| s.frame.at.distance_squared(from);
                far(a).total_cmp(&far(b))
            })
            .map(|s| Home { id: s.id, slot: 0 })
    }

    /// The way from this factory or parking place to its runway.
    pub fn way_out(&self, id: Entity) -> Option<Link> {
        let works = self.works.iter().map(|w| (w.id, w.link));
        let mut all = works.chain(self.spots.iter().map(|s| (s.id, s.link)));
        all.find(|p| p.0 == id)?.1
    }
}
