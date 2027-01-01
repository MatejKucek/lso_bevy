//! What the player sees of the battle and does in it.

pub mod alerts;
pub mod arms;
pub mod atlas;
pub mod bar;
pub mod camera;
pub mod designer;
pub mod ferries;
pub mod flight;
pub mod gallery;
pub mod groups;
pub mod hud;
pub mod keys;
pub mod layouts;
pub mod lines;
pub mod menu;
pub mod minimap;
pub mod nation;
pub mod naval;
pub mod operations;
pub mod orbital;
pub mod others;
pub mod overlays;
pub mod paint;
pub mod panel;
pub mod party;
pub mod presets;
pub mod score;
pub mod select;
pub mod ui;
pub mod works;
pub mod world;

use crate::sim::runner::{Happened, Runner, Snapshot};
use crate::sim::terrain::Terrain;
use crate::sim::units::DT;
use bevy::prelude::*;
use std::sync::Arc;

/// Owner the player commands.
pub use crate::sim::runner::me;

/// Newest state of the simulation.
#[derive(Resource)]
pub struct Battle {
    pub snapshot: Snapshot,
    pub happened: Happened,
    /// How far the picture is from the state before the newest one to the newest.
    pub share: f32,
    pub terrain: Arc<Terrain>,
}

impl Battle {
    pub fn new(terrain: Arc<Terrain>) -> Self {
        Self {
            snapshot: Snapshot::default(),
            happened: Happened::default(),
            share: 1.0,
            terrain,
        }
    }
}

/// Setting up a match, or being in one.
#[derive(States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Stage {
    #[default]
    Menu,
    Match,
}

/// Input and everything that has to be known before the picture is made.
#[derive(SystemSet, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Controls;

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        let fresh = (menu::enter, camera::place);
        let panels = (
            hud::setup,
            panel::setup,
            minimap::setup,
            bar::setup,
            (groups::setup, operations::setup, designer::setup),
            alerts::setup,
            works::setup,
            overlays::setup,
            arms::setup,
            (nation::setup, world::setup),
            (orbital::setup, others::setup),
        );
        // Nothing gets through to the battle while a menu lies over it.
        let free = |over: Res<menu::Over>| *over == menu::Over::Nothing;
        app.init_state::<Stage>()
            .init_resource::<select::Selection>()
            .init_resource::<select::Pointer>()
            .init_resource::<select::Pings>()
            .init_resource::<ui::Taps>()
            .init_resource::<menu::Plan>()
            .init_resource::<paint::Paint>()
            .init_resource::<menu::Shown>()
            .init_resource::<menu::Coming>()
            .init_resource::<party::Party>()
            .init_resource::<menu::Over>()
            .init_resource::<menu::Options>()
            .init_resource::<alerts::Alerts>()
            .init_resource::<works::Draft>()
            .init_resource::<lines::Sketch>()
            .init_resource::<operations::Fresh>()
            .init_resource::<designer::Bench>()
            .init_resource::<gallery::Gallery>()
            .init_resource::<works::Open>()
            .init_resource::<overlays::Layers>()
            .init_resource::<nation::Open>()
            .init_resource::<orbital::Space>()
            .add_systems(Startup, (camera::setup, ui::load))
            .add_systems(
                PostUpdate,
                (
                    ui::scratch.before(bevy::ui::UiSystems::Prepare),
                    ui::cut.after(bevy::ui::UiSystems::PostLayout),
                    ui::skin.after(bevy::ui::UiSystems::PostLayout),
                    ui::hide_tags,
                ),
            )
            .add_systems(OnEnter(Stage::Match), (fresh, panels).chain())
            .add_systems(OnExit(Stage::Match), menu::leave)
            .add_systems(OnExit(Stage::Menu), menu::clear)
            .add_systems(
                Update,
                (
                    ui::touch,
                    menu::light,
                    (menu::apply, menu::fit),
                    (
                        party::keys,
                        menu::set_up,
                        party::listen,
                        menu::arrive,
                        paint::dye,
                        menu::setup_screen,
                    )
                        .chain()
                        .run_if(in_state(Stage::Menu)),
                    ui::ink.run_if(in_state(Stage::Menu)),
                )
                    .chain()
                    .before(Controls),
            )
            .add_systems(
                Update,
                (
                    receive,
                    (
                        designer::keys.run_if(free),
                        (designer::act, gallery::fetch),
                        keys::help,
                        menu::open,
                        menu::act,
                        paint::dye,
                    )
                        .chain(),
                    (
                        panel::choose,
                        works::press,
                        (nation::press, world::press, orbital::press).chain(),
                        keys::read,
                        bar::block,
                        camera::steer,
                        select::point,
                        minimap::point,
                        select::pick,
                        naval::command,
                        (flight::command, ferries::command, arms::command),
                        select::command,
                        (lines::draw, layouts::place),
                        (works::draw, orbital::aim).chain(),
                        bar::act,
                        (groups::act, operations::act),
                        select::seek,
                        alerts::jump,
                        overlays::press,
                    )
                        .chain()
                        .run_if(free),
                    (alerts::notice, nation::tell, world::tell, orbital::tell).chain(),
                    (
                        select::show_box,
                        select::show_pings,
                        select::show_places,
                        flight::show,
                        arms::show,
                        arms::warn,
                        panel::write,
                        works::show,
                        works::write,
                        (nation::write, world::write),
                        (orbital::show, orbital::write),
                        (hud::count, hud::hint, hud::write),
                        minimap::draw,
                        (bar::write, designer::write, operations::write),
                        (
                            groups::write,
                            groups::show,
                            lines::show,
                            layouts::show,
                            ferries::show,
                            operations::show,
                        ),
                        (alerts::show, others::write),
                        menu::show,
                    ),
                    ui::ink,
                )
                    .chain()
                    .in_set(Controls)
                    .run_if(in_state(Stage::Match)),
            );
    }
}

/// Fetches a new state, if there is one, and moves the picture on between the last two.
fn receive(time: Res<Time<Real>>, runner: Res<Runner>, mut battle: ResMut<Battle>) {
    let battle = &mut *battle;
    if !runner.is_paused() {
        battle.share += time.delta_secs() * runner.speed() / DT;
    }
    if runner.newer(&mut battle.snapshot, &mut battle.happened) {
        // A tick that comes a little early goes on where the picture is, so that nothing jerks.
        battle.share = (battle.share - 1.0).clamp(-0.4, 0.4);
        if let Some(terrain) = &battle.snapshot.terrain {
            battle.terrain = terrain.clone();
        }
    }
    battle.share = battle.share.min(1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two queries of a system that want to change the same thing are only found when it runs for the first time.
    #[test]
    fn no_system_gets_in_its_own_way() {
        let mut world = World::new();
        macro_rules! ready {
            ($($system:expr),* $(,)?) => {
                $(IntoSystem::into_system($system).initialize(&mut world);)*
            };
        }
        ready!(
            ui::scratch,
            ui::cut,
            ui::skin,
            ui::hide_tags,
            ui::touch,
            ui::ink,
            hud::count,
            hud::hint,
            hud::write,
            bar::write,
            groups::write,
            alerts::show,
            paint::dye,
            overlays::press,
            panel::choose,
            panel::write,
            designer::keys,
            designer::act,
            designer::write,
            gallery::fetch,
            works::press,
            works::write,
            nation::write,
            world::write,
            orbital::write,
            operations::write,
            minimap::point,
        );
    }
}
