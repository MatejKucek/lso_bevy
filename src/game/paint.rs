//! Whether owners are shown in their own colours or in those of their teams, and which colour a team has.

use super::menu::Plan;
use super::nation::Swatch;
use crate::render::colors;
use crate::render::units::COLORS;
use crate::sim::OWNERS;
use crate::sim::outcome::Setup;
use bevy::prelude::*;

/// Teams that can be given a colour.
pub const TEAMS: usize = 8;
/// Steps of each of red, green and blue; the last one is full.
pub const STEPS: u8 = 16;

#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Paint {
    pub by_team: bool,
    /// Red, green and blue of each team, each below `STEPS`.
    pub teams: [[u8; 3]; TEAMS],
}

impl Default for Paint {
    fn default() -> Self {
        Self {
            by_team: false,
            teams: [
                [4, 8, 14],
                [14, 4, 3],
                [4, 11, 6],
                [14, 11, 2],
                [10, 5, 12],
                [2, 12, 12],
                [13, 13, 13],
                [13, 6, 10],
            ],
        }
    }
}

/// One step of red, green or blue as it is seen on the screen.
pub fn level(step: u8) -> f32 {
    f32::from(step) / f32::from(STEPS - 1)
}

/// The colour of a team as it was chosen.
pub fn team_color([r, g, b]: [u8; 3]) -> Color {
    Color::srgb(level(r), level(g), level(b))
}

impl Paint {
    /// The colour of every owner. Those of one team have shades of its colour, the darkest first; who is alone keeps
    /// his own.
    pub fn colors(&self, setup: &Setup) -> [Vec3; OWNERS] {
        let mut all = COLORS;
        if !self.by_team {
            return all;
        }
        for (team, steps) in self.teams.iter().enumerate() {
            let members: Vec<usize> = setup
                .owners()
                .filter(|o| usize::from(setup.teams[*o]) == team + 1)
                .collect();
            let base = team_color(*steps).to_linear();
            let base = Vec3::new(base.red, base.green, base.blue);
            for (i, owner) in members.iter().enumerate() {
                let t = match members.len() {
                    1 => 0.5,
                    n => i as f32 / (n - 1) as f32,
                };
                all[*owner] = if t < 0.5 {
                    base * (0.35 + 1.3 * t)
                } else {
                    base.lerp(Vec3::splat(0.85), (t - 0.5) * 0.9)
                };
            }
        }
        all
    }
}

/// Puts the chosen colours into effect.
pub fn dye(
    paint: Res<Paint>,
    plan: Res<Plan>,
    mut swatches: Query<(&Swatch, &mut BackgroundColor)>,
) {
    if !paint.is_changed() && !plan.is_changed() {
        return;
    }
    colors::set(&paint.colors(&plan.0));
    for (swatch, mut color) in &mut swatches {
        let c = colors::of(usize::from(swatch.0));
        color.0 = Color::linear_rgb(c.x, c.y, c.z);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_has_shades_of_its_colour() {
        let mut setup = Setup::default();
        setup.teams[..2].fill(2);
        let mut paint = Paint::default();
        assert_eq!(paint.colors(&setup), COLORS);
        paint.by_team = true;
        let shown = paint.colors(&setup);
        // Both red, one darker.
        assert!(shown[0].x > shown[0].z && shown[1].x > shown[1].z);
        assert!(shown[0].x < shown[1].x);
        assert_eq!(shown[2], COLORS[2]);
    }
}
