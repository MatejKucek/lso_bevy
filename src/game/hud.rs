//! Numbers over the picture.

use super::arms;
use super::flight;
use super::keys::Order;
use super::minimap::{MARGIN, SIDE};
use super::orbital;
use super::select::{Pointer, Selection};
use super::works::Draft;
use super::{Battle, PLAYER};
use crate::render::mass::Mass;
use crate::sim::OWNERS;
use crate::sim::buildings::BuildingKind;
use crate::sim::nation::{perks::Stat, relations::Stance};
use crate::sim::runner::Runner;
use crate::sim::units::Good;
use bevy::prelude::*;

#[derive(Component)]
pub struct Status;

#[derive(Component)]
pub struct Chosen;

const KEYS: &str = "F1 all keys   Tab make units   Space build";

/// Texts below begin to the right of the map.
const LEFT: f32 = SIDE as f32 + 2.0 * MARGIN + 6.0;

/// Money, people, goods and workers.
#[derive(Component)]
pub struct Wealth;

pub fn setup(mut commands: Commands) {
    let text = |size: f32| {
        (
            Text::default(),
            TextFont {
                font_size: FontSize::Px(size),
                ..default()
            },
            TextColor(Color::srgb(0.92, 0.95, 0.96)),
            TextShadow {
                offset: Vec2::splat(1.0),
                color: Color::BLACK,
            },
        )
    };
    let corner = |left: Val, top: Val, bottom: Val| Node {
        position_type: PositionType::Absolute,
        left,
        top,
        bottom,
        ..default()
    };
    commands.spawn((Status, text(13.0), corner(px(12), px(10), Val::Auto)));
    let bar = Node {
        position_type: PositionType::Absolute,
        width: percent(100),
        top: px(8),
        // The buttons at the right take more room than the numbers at the left.
        padding: UiRect::right(px(150)),
        justify_content: JustifyContent::Center,
        ..default()
    };
    let card = Node {
        padding: UiRect::axes(px(16), px(7)),
        border_radius: BorderRadius::all(px(4)),
        ..default()
    };
    let shade = BackgroundColor(Color::srgba(0.06, 0.08, 0.10, 0.75));
    commands
        .spawn(bar)
        .with_child((Wealth, text(16.0), card, shade));
    commands.spawn((Chosen, text(17.0), corner(px(LEFT), Val::Auto, px(44))));
    let mut keys = commands.spawn((text(13.0), corner(px(12), px(80), Val::Auto)));
    keys.insert(Text::new(KEYS));
}

pub fn write(
    time: Res<Time<Real>>,
    battle: Res<Battle>,
    runner: Res<Runner>,
    selection: Res<Selection>,
    pointer: Res<Pointer>,
    draft: Res<Draft>,
    space: Res<orbital::Space>,
    mass: Option<Res<Mass>>,
    mut frame: Local<(f32, f32)>,
    mut status: Single<&mut Text, (With<Status>, Without<Chosen>)>,
    mut chosen: Single<&mut Text, (With<Chosen>, Without<Status>)>,
    mut wealth: Single<&mut Text, (With<Wealth>, Without<Status>, Without<Chosen>)>,
) {
    let (average, since) = &mut *frame;
    *average += (time.delta_secs() - *average) * 0.05;
    *since += time.delta_secs();
    if *since < 0.2 {
        return;
    }
    *since = 0.0;
    let s = &battle.snapshot;
    let foes = s.relations.enemies(PLAYER);
    let all = |count: &[u32; OWNERS]| -> u32 {
        let list = count.iter().enumerate();
        list.filter(|(o, _)| foes >> o & 1 != 0).map(|n| n.1).sum()
    };
    let (enemies, lost) = (all(&s.stats.units), all(&s.stats.lost));
    status.0 = format!(
        "{:.0} FPS   tick {:.1} ms{}\nown {}  lost {}\nenemy {}  lost {}\nmoving {}  awake {}  routes waiting {}  drawn {}",
        1.0 / average.max(1e-4),
        s.timing.total(),
        if runner.is_paused() { "   PAUSED" } else { "" },
        s.stats.units[PLAYER as usize],
        s.stats.lost[PLAYER as usize],
        enemies,
        lost,
        s.stats.moving,
        s.stats.awake,
        s.nav_waiting,
        mass.map_or(0, |m| m.drawn),
    );
    let side = &s.economy.side[PLAYER as usize];
    let crew = &side.crew;
    wealth.0 = format!(
        "${:.0} (+{:.1}/s)    men {:.0} (+{:.1}/s)    steel {}    oil {}    chips {}    carriers {}: {} dig, {} haul, {} build, {} idle, {} held",
        side.money,
        side.income[0],
        side.people,
        side.income[1],
        side.stock[0],
        side.stock[1],
        side.stock[2],
        crew.all(),
        crew.digging,
        crew.hauling,
        crew.building,
        crew.idle,
        crew.held,
    );
    let next = match (pointer.building, pointer.armed) {
        _ if pointer.drawing.is_some() => draft.words.clone(),
        _ if pointer.orbital.is_some() => space.words.clone(),
        _ if pointer.staking => "Pit: drag from one edge to the other".into(),
        (Some(kind), _) => format!(
            "Place: {}   (Shift: several, drag or Ctrl+wheel: turn){}",
            kind.def().name,
            flight::hint(&battle, &pointer)
        ),
        _ if pointer.layout.is_some() => {
            "Place the layout   (Shift: several, drag or Ctrl+wheel: turn)".into()
        }
        (_, Some(Order::Attack)) => "Attack: click a place".into(),
        (_, Some(Order::Patrol)) => "Patrol: click a place".into(),
        (_, Some(Order::Unload)) => "Unload: click a place".into(),
        (_, Some(Order::Front)) => "Front: drag a line, or click its corners and end it with a right click".into(),
        (_, Some(Order::Plan)) => "Operation: click where they gather, then the places on their way, and end it with a right click".into(),
        (_, Some(Order::Ferry)) => "By transport: click where to, or an own factory whose units these shall carry".into(),
        (_, Some(Order::Follow)) => "Guard: click an own unit".into(),
        (_, Some(order)) => arms::hint(order).unwrap_or("Move: click a place").into(),
        _ => String::new(),
    };
    chosen.0 = if next.is_empty() {
        match selection.building {
            Some(id) => about(&battle, id),
            None => {
                aboard(&battle, &selection)
                    + &flight::about(&battle, &selection)
                    + &arms::ranks(&battle, &selection)
            }
        }
    } else {
        next
    };
}

/// How many ride with the selected units.
fn aboard(battle: &Battle, selection: &Selection) -> String {
    if selection.units.is_empty() {
        return String::new();
    }
    let units = battle.snapshot.units.iter();
    let chosen = units.filter(|u| u.aboard > 0 && selection.units.contains(&u.id));
    match chosen.map(|u| u32::from(u.aboard)).sum::<u32>() {
        0 => String::new(),
        n => format!("{n} aboard"),
    }
}

/// What there is to know about a building.
fn about(battle: &Battle, id: Entity) -> String {
    let mut list = battle.snapshot.buildings.iter();
    let Some((_, b, health)) = list.find(|b| b.0 == id) else {
        return String::new();
    };
    let def = b.kind.def();
    let mut line = format!("{}   {:.0} % intact", def.name, health.min(1.0) * 100.0);
    if b.owner != PLAYER {
        return line
            + match battle.snapshot.relations.stance(PLAYER, b.owner) {
                Stance::War => "   enemy",
                Stance::Peace => "   at peace",
                Stance::Allied => "   ally",
            };
    }
    for good in Good::ALL {
        let g = good as usize;
        let most = if b.done {
            def.room[g]
        } else {
            def.cost.goods[g]
        };
        if most > 0 {
            line += &format!("   {} {}/{most}", ["steel", "oil", "chips"][g], b.stock[g]);
        }
    }
    if !b.done {
        return format!("Site: {line}");
    }
    if b.ore > 0.0 {
        line += &format!("   ore {:.0} m³", b.ore);
    }
    if let Some(kind) = b.making {
        let time = battle.snapshot.nation.powers.of(PLAYER, Stat::Time);
        let share = b.progress / (kind.def().build * time) * 100.0;
        line += &format!("   makes {} {:.0} %", kind.def().name, share.min(100.0));
    }
    if b.kind == BuildingKind::LaunchPad {
        line += &orbital::about(&battle.snapshot, id);
    }
    if let Some(kind) = b.only {
        line += &format!("   only makes {}", kind.def().name);
    }
    if b.kind.is_factory() {
        line += &match battle.snapshot.groups.feed(id) {
            Some(feed) => format!("   for group {}", crate::sim::groups::name(feed.number)),
            None => "   (right click: rally point)".into(),
        };
    }
    line
}
