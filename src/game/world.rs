//! The sheet on which one deals with the other states of the world (U): who there is and what they think of one, what
//! one can say to the chosen one, and what has happened lately. In other matches `nation` shows its list of players.

use super::camera::Rig;
use super::nation::{self, Act, Open, Page, Swatch};
use super::ui::{
    self, AMBER, Button, DIM, FAINT, LIVELY, Press, TEXT, Taps, Tip, WARM, bold, button, card,
    put, text, view,
};
use super::{Battle, me};
use crate::render::colors;
use crate::sim::nation::Job;
use crate::sim::nation::perks::Perk;
use crate::sim::nation::regard::{self, Ask, FEARED, Regards, each};
use crate::sim::nation::relations::{Pact, Stance, possible};
use crate::sim::orders::Command;
use crate::sim::runner::{Runner, Snapshot};
use crate::sim::units::{Good, TICKS};
use bevy::prelude::*;

/// Which states are listed.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Filter {
    /// The nearest first.
    #[default]
    Near,
    Friends,
    Enemies,
    /// The strongest first.
    Powers,
}

impl Filter {
    const ALL: [Self; 4] = [Self::Near, Self::Friends, Self::Enemies, Self::Powers];

    fn name(self) -> &'static str {
        ["Nearest", "Friendliest", "Most hostile", "Strongest"][self as usize]
    }
}

/// What one can do on the sheet; to the state that is chosen, unless it says something else.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Deed {
    Row(u8),
    Filter(Filter),
    Leaf(bool),
    Money(i32),
    Goods(Good),
    Demand,
    Threaten,
    Swap,
    Buy,
    Peace,
    Alliance,
    War,
    Reply(bool),
    Look,
}

/// What the sheet shows.
#[derive(Resource, Default)]
pub struct Desk {
    filter: Filter,
    leaf: usize,
    pub picked: Option<u8>,
    /// The states of the lines there are now.
    rows: Vec<u8>,
}

const LINES: usize = 15;
const NEWS: usize = 9;
const LEFT: f32 = 430.0;
const RIGHT: f32 = 456.0;
const GIFTS: [i32; 2] = [300, 1000];
const GOODS: [&str; 3] = ["steel", "oil", "chips"];

#[derive(Component)]
pub struct Frame;

#[derive(Component)]
pub struct Row(u8);

/// The filled part of the bar of the tension.
#[derive(Component)]
pub struct Bar;

/// The buttons that answer a request.
#[derive(Component)]
pub struct Answers;

#[derive(Component, Clone, Copy, PartialEq)]
pub enum Words {
    Tension,
    Name(u8),
    Thinks(u8),
    Power(u8),
    Which,
    Title,
    Facts,
    Request,
    On(Deed),
    News(u8),
}

fn press_of(deed: Deed) -> Press {
    Press::Nation(Act::World(deed))
}

pub fn setup(mut commands: Commands) {
    commands.insert_resource(Desk::default());
    let node = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: px(58),
        padding: UiRect::right(px(108)),
        justify_content: JustifyContent::Center,
        display: Display::None,
        ..default()
    };
    commands
        .spawn((Frame, node, GlobalZIndex(5)))
        .with_children(|frame| {
            frame.spawn(ui::sheet()).with_children(|sheet| {
                head(sheet);
                sheet
                    .spawn(Node {
                        column_gap: px(10),
                        ..default()
                    })
                    .with_children(|both| {
                        both.spawn(ui::column(0.0)).with_children(list);
                        both.spawn(ui::column(2.0)).with_children(chosen);
                    });
            });
        });
}

fn head(sheet: &mut ChildSpawnerCommands) {
    sheet.spawn(ui::row(8.0)).with_children(|line| {
        line.spawn(card(LEFT, 26.0))
            .with_child(text("The world   (U closes it)", 15.0, TEXT));
        let tip = "How tense the whole world is. Threats, incidents and wars raise it, and the higher it is, the \
            sooner somebody goes to war.";
        line.spawn((card(210.0, 24.0), Tip(tip.into())))
            .with_child((Words::Tension, text("", 13.0, TEXT)));
        let whole = Node {
            width: px(230),
            height: px(10),
            ..default()
        };
        line.spawn((whole, BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.5))))
            .with_children(|whole| {
                let part = Node {
                    width: percent(0),
                    height: percent(100),
                    ..default()
                };
                whole.spawn((Bar, part, BackgroundColor(AMBER)));
            });
    });
}

fn key(line: &mut ChildSpawnerCommands, deed: Deed, words: &str, width: f32, tip: &str) {
    let mut key = line.spawn((button(press_of(deed)), card(width, 28.0)));
    if !tip.is_empty() {
        key.insert(Tip(tip.to_string().into()));
    }
    key.with_child((Words::On(deed), text(words, 13.0, TEXT)));
}

fn list(side: &mut ChildSpawnerCommands) {
    side.spawn(Node::default()).with_children(|line| {
        for filter in Filter::ALL {
            key(line, Deed::Filter(filter), filter.name(), 103.0, "");
        }
    });
    for i in 0..LINES as u8 {
        let node = Node {
            justify_content: JustifyContent::Start,
            padding: UiRect::ZERO,
            ..card(LEFT - 4.0, 25.0)
        };
        side.spawn((Row(i), button(press_of(Deed::Row(i))), node))
            .with_children(|line| {
                line.spawn((Swatch(me()), Node { width: px(12), height: px(21), ..default() }))
                    .insert(BackgroundColor(Color::BLACK));
                let cell = |width: f32| Node {
                    width: px(width),
                    margin: UiRect::left(px(7)),
                    ..default()
                };
                line.spawn(cell(118.0))
                    .with_child((Words::Name(i), text("", 14.0, TEXT)));
                line.spawn(cell(180.0))
                    .with_child((Words::Thinks(i), text("", 13.0, FAINT)));
                line.spawn(cell(80.0))
                    .with_child((Words::Power(i), text("", 13.0, FAINT)));
            });
    }
    side.spawn(Node::default()).with_children(|line| {
        key(line, Deed::Leaf(false), "Before", 76.0, "");
        key(line, Deed::Leaf(true), "Next", 76.0, "");
        line.spawn(card(200.0, 28.0))
            .with_child((Words::Which, text("", 13.0, FAINT)));
    });
}

fn chosen(side: &mut ChildSpawnerCommands) {
    let wide = |high: f32| Node {
        width: px(RIGHT),
        min_height: px(high),
        margin: UiRect::axes(px(4), px(1)),
        ..default()
    };
    side.spawn(Node::default()).with_children(|line| {
        line.spawn(card(RIGHT - 84.0, 28.0))
            .with_child((Words::Title, bold("", 17.0, TEXT)));
        key(line, Deed::Look, "Look", 74.0, "Moves the view to their capital");
    });
    side.spawn(wide(86.0))
        .with_child((Words::Facts, text("", 13.0, FAINT)));
    side.spawn((Answers, ui::row(0.0))).with_children(|line| {
        line.spawn(card(RIGHT - 156.0, 28.0))
            .with_child((Words::Request, text("", 13.0, AMBER)));
        key(line, Deed::Reply(true), "Accept", 70.0, "");
        key(line, Deed::Reply(false), "Refuse", 70.0, "");
    });
    side.spawn(Node::default()).with_children(|line| {
        for money in GIFTS {
            let words = format!("Give ${money}");
            let tip = "They think better of you. A second gift soon after the first counts less";
            key(line, Deed::Money(money), &words, 90.0, tip);
        }
        for good in Good::ALL {
            let words = format!("Send {}", GOODS[good as usize]);
            let tip = "A truck, helicopter or plane takes a load from your stores to theirs";
            key(line, Deed::Goods(good), &words, 86.0, tip);
        }
    });
    side.spawn(Node::default()).with_children(|line| {
        let half = RIGHT / 2.0 - 2.0;
        let tip = "Whoever fears you pays. If they refuse, you have a reason for war that the others accept; they \
            like you less either way";
        key(line, Deed::Demand, "", half, tip);
        let tip = "Whoever is much weaker gives way and will not attack you for some minutes. Others arm against \
            you, and have a reason for war";
        key(line, Deed::Threaten, "Threaten", half, tip);
    });
    let tip = "Both learn something the other knows, about equally dear";
    side.spawn(Node::default())
        .with_children(|line| key(line, Deed::Swap, "", RIGHT, tip));
    let tip = "They teach you what they know for money. Friends get it for less";
    side.spawn(Node::default())
        .with_children(|line| key(line, Deed::Buy, "", RIGHT, tip));
    side.spawn(Node::default()).with_children(|line| {
        let third = RIGHT / 3.0 - 3.0;
        let tip = "Offers peace, or leaves the alliance";
        key(line, Deed::Peace, "", third, tip);
        let tip = "Allies share what they see and defend each other. They have to like you, or to fear the same enemy";
        key(line, Deed::Alliance, "Offer alliance", third, tip);
        let tip = "Begins at once, and their allies join them. Without a reason the whole world thinks worse of you";
        key(line, Deed::War, "Declare war", third, tip);
    });
    side.spawn(wide(20.0))
        .with_child(text("WORLD NEWS", 12.0, FAINT));
    for i in 0..NEWS as u8 {
        side.spawn(wide(18.0))
            .with_child((Words::News(i), text("", 13.0, FAINT)));
    }
}

fn swap_with(state: &Snapshot, other: u8) -> Option<(Perk, Perk)> {
    let side = &state.nation.nations.side;
    regard::fair_swap(&side[me() as usize], &side[other as usize])
}

fn sale_of(state: &Snapshot, regards: &Regards, other: u8) -> Option<(Perk, i32)> {
    let side = &state.nation.nations.side;
    let value = regards.value(me(), other);
    regard::for_sale(&side[me() as usize], &side[other as usize], value)
}

/// Whether somebody waits for an answer.
fn waits(state: &Snapshot, regards: &Regards, by: u8) -> bool {
    regards.asked(by, me()).is_some() || state.nation.nations.offered(by, me()).is_some()
}

/// The buttons on the sheet.
pub fn press(
    taps: Res<Taps>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    mut desk: ResMut<Desk>,
    mut open: ResMut<Open>,
    mut rig: Single<&mut Rig>,
) {
    let state = &battle.snapshot;
    let Some(regards) = &state.nation.regards else {
        return;
    };
    let owner = me();
    for tap in &taps.list {
        let Press::Nation(Act::World(deed)) = tap.press else {
            continue;
        };
        match deed {
            Deed::Row(i) => {
                desk.picked = desk.rows.get(usize::from(i)).copied();
                continue;
            }
            Deed::Filter(filter) => {
                (desk.filter, desk.leaf) = (filter, 0);
                continue;
            }
            Deed::Leaf(on) => {
                desk.leaf = if on {
                    desk.leaf + 1
                } else {
                    desk.leaf.saturating_sub(1)
                };
                continue;
            }
            _ => {}
        }
        let Some(to) = desk.picked else { continue };
        let ask = |ask| Job::Ask { owner, to, ask };
        let job = match deed {
            Deed::Look => {
                rig.focus = regards.home(to);
                rig.wanted = rig.wanted.max(700.0);
                open.0 = Page::None;
                continue;
            }
            Deed::Money(money) => Job::Give {
                owner,
                to,
                money,
                people: 0,
            },
            Deed::Goods(good) => Job::Load { owner, to, good },
            Deed::Demand => ask(Ask::Pay {
                money: regards.tribute(to),
            }),
            Deed::Threaten => Job::Threaten { owner, to },
            Deed::Swap => match swap_with(state, to) {
                Some((give, take)) => ask(Ask::Swap { give, take }),
                None => continue,
            },
            Deed::Buy => match sale_of(state, regards, to) {
                Some((perk, money)) => ask(Ask::Buy { perk, money }),
                None => continue,
            },
            Deed::Peace if state.relations.stance(owner, to) == Stance::Allied => {
                Job::Leave { owner, ally: to }
            }
            Deed::Peace => Job::Offer {
                owner,
                to,
                pact: Pact::Peace,
            },
            Deed::Alliance => Job::Offer {
                owner,
                to,
                pact: Pact::Alliance,
            },
            Deed::War => Job::War { owner, on: to },
            // A request comes before an offer, if there are both.
            Deed::Reply(yes) if regards.asked(to, owner).is_some() => {
                Job::Reply { owner, by: to, yes }
            }
            Deed::Reply(yes) => Job::Answer { owner, by: to, yes },
            Deed::Row(_) | Deed::Filter(_) | Deed::Leaf(_) => continue,
        };
        runner.send(Command::Nation(job));
    }
}

/// How one stands with somebody, in a word or two and with the number.
fn thinks(state: &Snapshot, regards: &Regards, who: u8) -> (String, Color) {
    let value = regards.value(me(), who);
    let color = match value {
        v if v < regard::HOSTILE => WARM,
        v if v < regard::TENSE => AMBER,
        v if v < regard::FRIENDLY => FAINT,
        _ => LIVELY,
    };
    if waits(state, regards, who) {
        return ("waits for an answer".into(), AMBER);
    }
    match state.relations.stance(me(), who) {
        Stance::War => ("at war with you".into(), WARM),
        Stance::Allied => (format!("ally {value:+.0}"), LIVELY),
        Stance::Peace => (format!("{} {value:+.0}", Regards::word(value)), color),
    }
}

fn power(regards: &Regards, who: u8) -> f32 {
    regards.power[who as usize] / 100.0
}

/// What there is to know about the chosen one.
fn facts(state: &Snapshot, regards: &Regards, who: u8) -> String {
    let tick = state.tick;
    let name = |o: u8| nation::name(state, o);
    let names = |all: Vec<u8>| {
        if all.is_empty() {
            return "nobody".into();
        }
        let list: Vec<String> = all.iter().take(5).map(|o| name(*o)).collect();
        let more = all.len().saturating_sub(5);
        let more = if more > 0 {
            format!(" and {more} more")
        } else {
            String::new()
        };
        list.join(", ") + &more
    };
    let relations = &state.relations;
    let others = regards.all & !(1 << who);
    let allies = each(relations.friends[who as usize] & others).collect();
    let wars = each(relations.enemies(who) & others).collect();
    let far = regards.distance(me(), who) / 1000.0;
    let (own, his) = (power(regards, me()), power(regards, who));
    let value = regards.value(me(), who);
    let goes = regards.nature(me(), who) - value;
    let tends = match goes {
        g if g > 6.0 => "it gets better by itself",
        g if g < -6.0 => "it gets worse by itself",
        _ => "it stays like this by itself",
    };
    let mut lines = vec![
        format!(
            "{far:.1} km away, power {his:.0} against your {own:.0}. {} {value:+.0}: {tends}.",
            {
                let word = Regards::word(value);
                word[..1].to_uppercase() + &word[1..]
            }
        ),
        format!("Allies: {}. At war with: {}.", names(allies), names(wars)),
    ];
    let minutes = |ticks: u32| (ticks as f32 / TICKS / 60.0).ceil();
    let stance = relations.stance(me(), who);
    let says = match stance {
        Stance::War => format!(
            "At war for {:.0} minutes.",
            minutes(regards.war_of(me(), who, tick))
        ),
        _ if regards.called(me(), who).is_some() => {
            let ally = regards.called(me(), who).map_or(String::new(), name);
            format!("They attack your ally {ally}, who leaves you if you do not declare war on them.")
        }
        _ if regards.is_cowed(who, me(), tick) => {
            "They are afraid of you: they will pay, and not attack.".into()
        }
        Stance::Peace if regards.has_reason(me(), who, tick) => {
            "You have a reason for war that the others accept.".into()
        }
        Stance::Peace if regards.has_reason(who, me(), tick) => {
            "They have a reason for war against you.".into()
        }
        Stance::Peace if !regards.is_person(who) && regards.fear(relations, me(), who) > FEARED => {
            "They would give way to a threat.".into()
        }
        Stance::Peace if regards.fear(relations, who, me()) > FEARED => {
            "They are much stronger than you and not far away.".into()
        }
        _ => String::new(),
    };
    lines.push(says);
    if regards.is_person(who) {
        lines.push("A person plays this state.".into());
    }
    lines.join("\n")
}

fn wave(tension: f32) -> &'static str {
    match tension {
        t if t < 12.0 => "calm",
        t if t < 28.0 => "uneasy",
        t if t < 50.0 => "tense",
        t if t < 75.0 => "on the brink",
        _ => "in flames",
    }
}

/// The states in the order in which they are listed: whoever waits for an answer comes first.
fn order(state: &Snapshot, regards: &Regards, filter: Filter) -> Vec<u8> {
    let mut all: Vec<u8> = each(regards.all & !(1 << me())).collect();
    let key = |o: u8| match filter {
        Filter::Near => regards.distance(me(), o),
        Filter::Friends => match state.relations.stance(me(), o) {
            Stance::Allied => -200.0,
            _ => -regards.value(me(), o),
        },
        Filter::Enemies => match state.relations.stance(me(), o) {
            Stance::War => -200.0,
            _ => regards.value(me(), o),
        },
        Filter::Powers => -regards.power[o as usize],
    };
    all.sort_by(|a, b| {
        let first = |o: u8| !waits(state, regards, o);
        first(*a)
            .cmp(&first(*b))
            .then(key(*a).total_cmp(&key(*b)))
            .then(a.cmp(b))
    });
    all
}

pub fn write(
    battle: Res<Battle>,
    open: Res<Open>,
    mut desk: ResMut<Desk>,
    mut boxes: ParamSet<(
        Query<&mut Node, With<Frame>>,
        Query<(&Row, &mut Node, &Children)>,
        Query<&mut Node, With<Answers>>,
        Query<(&mut Node, &mut BackgroundColor), With<Bar>>,
    )>,
    mut swatches: Query<(&mut Swatch, &mut BackgroundColor), Without<Bar>>,
    mut buttons: Query<&mut Button>,
    mut texts: Query<(&Words, &mut Text, &mut TextColor)>,
) {
    let state = &battle.snapshot;
    let regards = state.nation.regards.as_ref();
    let on = open.0 == Page::Players && regards.is_some();
    for mut node in &mut boxes.p0() {
        view(&mut node, on);
    }
    let Some(regards) = regards.filter(|_| on) else {
        return;
    };
    let desk = &mut *desk;
    let all = order(state, regards, desk.filter);
    let last = all.len().saturating_sub(1) / LINES;
    desk.leaf = desk.leaf.min(last);
    let from = desk.leaf * LINES;
    desk.rows = all[from.min(all.len())..all.len().min(from + LINES)].to_vec();
    if desk.picked.is_none_or(|p| regards.all >> p & 1 == 0) {
        desk.picked = desk.rows.first().copied();
    }
    for (row, mut node, children) in &mut boxes.p1() {
        let who = desk.rows.get(usize::from(row.0));
        view(&mut node, who.is_some());
        let Some(who) = who else { continue };
        for child in children.iter() {
            if let Ok((mut swatch, mut back)) = swatches.get_mut(child)
                && swatch.0 != *who
            {
                swatch.0 = *who;
                let c = colors::of(usize::from(*who));
                back.0 = Color::linear_rgb(c.x, c.y, c.z);
            }
        }
    }
    for (mut node, mut color) in &mut boxes.p3() {
        node.width = percent(regards.tension.max(1.0));
        color.set_if_neq(BackgroundColor(if regards.tension > 50.0 {
            WARM
        } else {
            AMBER
        }));
    }
    let Some(picked) = desk.picked else { return };
    let offer = state.nation.nations.offered(picked, me());
    let asked = regards.asked(picked, me());
    for mut node in &mut boxes.p2() {
        view(&mut node, offer.is_some() || asked.is_some());
    }
    let stance = state.relations.stance(me(), picked);
    let side = &state.economy.side[me() as usize];
    let (swap, sale) = (
        swap_with(state, picked),
        sale_of(state, regards, picked),
    );
    let waiting = regards.asked(me(), picked).is_some();
    let wait = regards.waits(me(), picked, state.tick);
    let peace = stance == Stance::Peace;
    // Whether a button is on, and whether it can be pressed at all.
    let now = |deed: Deed| {
        let can = |pact| {
            let sent = state.nation.nations.offered(me(), picked) == Some(pact);
            !sent && possible(&state.outcome, &state.relations, me(), picked, pact)
        };
        let off = match deed {
            Deed::Money(money) => stance == Stance::War || !side.can_pay(money, 0),
            Deed::Goods(good) => stance == Stance::War || side.stock[good as usize] < 20,
            Deed::Demand => !peace || waiting || wait > 0,
            Deed::Threaten => !peace || wait > 0,
            Deed::Swap => stance == Stance::War || waiting || swap.is_none(),
            Deed::Buy => {
                let dear = sale.is_none_or(|s| !side.can_pay(s.1, 0));
                stance == Stance::War || waiting || dear
            }
            Deed::Peace => stance != Stance::Allied && !can(Pact::Peace),
            Deed::Alliance => !can(Pact::Alliance),
            Deed::War => stance == Stance::War,
            Deed::Leaf(on) => {
                if on {
                    desk.leaf == last
                } else {
                    desk.leaf == 0
                }
            }
            _ => false,
        };
        let on = match deed {
            Deed::Row(i) => desk.rows.get(usize::from(i)) == Some(&picked),
            Deed::Filter(filter) => filter == desk.filter,
            _ => false,
        };
        (on, off)
    };
    for mut button in &mut buttons {
        let Press::Nation(Act::World(deed)) = button.press else {
            continue;
        };
        let (on, off) = now(deed);
        if (button.on, button.off) != (on, off) {
            (button.on, button.off) = (on, off);
        }
    }
    let name = |o: u8| nation::name(state, o);
    let of_row = |i: u8| desk.rows.get(usize::from(i)).copied();
    for (what, mut words, mut color) in &mut texts {
        let (line, shade) = match *what {
            Words::Tension => (
                format!(
                    "Tension {:.0} %, {}",
                    regards.tension,
                    wave(regards.tension)
                ),
                TEXT,
            ),
            Words::Name(i) => (of_row(i).map_or(String::new(), name), TEXT),
            Words::Thinks(i) => {
                of_row(i).map_or((String::new(), FAINT), |o| thinks(state, regards, o))
            }
            Words::Power(i) => {
                let line = |o| format!("power {:.0}", power(regards, o));
                (of_row(i).map_or(String::new(), line), FAINT)
            }
            Words::Which => (
                format!("{} to {} of {}", from + 1, from + desk.rows.len(), all.len()),
                FAINT,
            ),
            Words::Title => {
                let tier = regards.state(picked).map_or("", |s| s.tier.name());
                (format!("{}, a {tier}", name(picked)), TEXT)
            }
            Words::Facts => (facts(state, regards, picked), FAINT),
            Words::Request => {
                let line = match (asked, offer) {
                    (Some(ask), _) => nation::wants(ask),
                    (_, Some(Pact::Peace)) => "offers peace".into(),
                    (_, Some(Pact::Alliance)) => "offers an alliance".into(),
                    _ => String::new(),
                };
                let line = format!("{} {line}", name(picked));
                (line, AMBER)
            }
            Words::On(deed) => {
                let (_, off) = now(deed);
                let shade = if off { DIM } else { TEXT };
                let line = match deed {
                    Deed::Demand => {
                        let money = regards.tribute(picked);
                        match wait as f32 / TICKS {
                            s if s > 0.0 && peace => format!("Demand ${money}  ({s:.0} s)"),
                            _ => format!("Demand ${money}"),
                        }
                    }
                    Deed::Swap => match swap {
                        Some((give, take)) => {
                            format!("Swap {} for {}", give.def().name, take.def().name)
                        }
                        None => "Nothing to swap research for".into(),
                    },
                    Deed::Buy => match sale {
                        Some((perk, money)) => format!("Buy {} for ${money}", perk.def().name),
                        None => "They know nothing you could learn now".into(),
                    },
                    Deed::Peace if stance == Stance::Allied => "Leave alliance".into(),
                    Deed::Peace => "Offer peace".into(),
                    _ => {
                        color.set_if_neq(TextColor(shade));
                        continue;
                    }
                };
                (line, shade)
            }
            Words::News(i) => match regards.events.iter().rev().nth(usize::from(i)) {
                Some((tick, event)) => {
                    let second = (*tick as f32 / TICKS) as u32;
                    let line = event.words(|o| regards.name(o).into());
                    let line = line[..1].to_uppercase() + &line[1..];
                    let own = event.who().contains(&me());
                    (
                        format!("{}:{:02}  {line}", second / 60, second % 60),
                        if own { AMBER } else { FAINT },
                    )
                }
                None => (String::new(), FAINT),
            },
        };
        put(&mut words, line);
        color.set_if_neq(TextColor(shade));
    }
}

/// Wars and falls anywhere are told where the other news are. `nation::tell` has what is for the player alone.
pub fn tell(
    battle: Res<Battle>,
    mut alerts: ResMut<super::alerts::Alerts>,
    mut last: Local<u32>,
) {
    use regard::Event;
    let state = &battle.snapshot;
    let Some(regards) = &state.nation.regards else {
        return;
    };
    if state.tick < *last {
        *last = 0;
    }
    let near = |o: u8| {
        regards.are_neighbours(me(), o)
            || state.relations.stance(me(), o) != Stance::Peace
            || regards
                .state(o)
                .is_some_and(|s| s.tier == crate::sim::states::Tier::Great)
    };
    for (_, event) in regards.events.iter().filter(|e| e.0 > *last) {
        let who = event.who();
        let own = who.contains(&me());
        let told = match event {
            Event::War { .. } | Event::Out { .. } => !own && who.iter().any(|o| near(*o)),
            Event::Incident { .. } => own,
            _ => false,
        };
        if told {
            let words = event.words(|o| regards.name(o).into());
            alerts.tell(&words, regards.home(who[1]), own);
        }
    }
    *last = state.tick;
}
