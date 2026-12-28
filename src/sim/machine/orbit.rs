//! Satellites: first one that looks, then those that burn and strike what is known of the enemy, and hunters as soon
//! as he has something up there himself.

use super::{Mind, Orders, View};
use crate::sim::buildings::BuildingKind;
use crate::sim::orbital::{Job, Payload, Phase, REACH, SatKind, Task, suits};
use crate::sim::orders::Command;
use bevy::math::Vec2;

/// What an explosion of a warhead and a laser reach.
const WARHEAD: f32 = 250.0;
const LASER: f32 = 45.0;
/// Seconds in which a warhead is down for certain.
const FALLS: f32 = 30.0;
/// Harm below which it does not waste anything.
const LEAST: f32 = 250.0;

impl Mind {
    /// Every few looks one thought about what is up there.
    pub fn orbit(&mut self, view: &View, orders: &mut Orders) {
        let orbit = &*view.orbit;
        let owner = self.owner;
        let pads = self.senses.own(BuildingKind::LaunchPad);
        let Some(pad) = pads.filter(|h| h.b.done).map(|h| h.id).next() else {
            return;
        };
        let enemies = view.relations.enemies(owner);
        let own = || orbit.sats.iter().filter(|s| s.owner == owner);
        // With a pad of its own everybody can follow what flies up there.
        let hostile = || {
            orbit
                .sats
                .iter()
                .filter(|s| enemies >> s.owner & 1 != 0 && s.is_up())
        };
        let count = |kind| own().filter(|s| s.kind == kind).count();
        let mut give = |job| orders.push(Command::Orbital(job));

        match orbit.pad(pad) {
            None => {
                let empty = own().any(|s| s.kind == SatKind::Platform && s.ammo == 0);
                let next = if count(SatKind::Recon) == 0 {
                    Payload::Sat(SatKind::Recon)
                } else if hostile().count() > 0 && count(SatKind::Hunter) == 0 {
                    Payload::Sat(SatKind::Hunter)
                } else if empty {
                    Payload::Ammo(SatKind::Platform)
                } else if count(SatKind::Platform) == 0 {
                    Payload::Sat(SatKind::Platform)
                } else if count(SatKind::Laser) < 2 {
                    Payload::Sat(SatKind::Laser)
                } else {
                    return;
                };
                let cost = f64::from(next.price().money);
                if view.sides.side[owner as usize].money > cost * 1.3 {
                    self.economy.spent[1] += cost as f32;
                    give(Job::Build {
                        owner,
                        pad,
                        payload: next,
                    });
                }
            }
            Some(there) if there.is_ready() => match there.payload {
                Payload::Sat(_) => {
                    // Over the middle of what is known of him, or of where he probably is, on the shortest way.
                    let marks = self.senses.marks.iter().map(|m| m.at);
                    let known = marks.clone().count() as f32;
                    let middle = (known > 0.0).then(|| marks.sum::<Vec2>() / known);
                    let over = middle.or_else(|| self.suspect());
                    let over = over.unwrap_or(view.nav.map.size() * 0.5);
                    let way = (over - self.senses.home).normalize_or(Vec2::X);
                    let across = way.perp();
                    give(Job::Launch {
                        owner,
                        pad,
                        from: over - across * REACH,
                        to: over + across * REACH,
                    });
                }
                payload => {
                    let fits = orbit
                        .sats
                        .iter()
                        .find(|s| suits(payload, s, owner, enemies));
                    if let Some(sat) = fits {
                        give(Job::LaunchAt {
                            owner,
                            pad,
                            target: sat.id,
                        });
                    }
                }
            },
            Some(_) => {}
        }
        for sat in own().filter(|s| s.is_up()) {
            match sat.kind {
                SatKind::Hunter if !sat.auto => give(Job::Auto {
                    owner,
                    sat: sat.id,
                    on: true,
                }),
                SatKind::Platform if sat.ammo > 0 && !matches!(sat.task, Some(Task::Strike(_))) => {
                    let over = matches!(sat.phase, Phase::Pass(_));
                    let aim = over.then(|| self.crowded(WARHEAD, true)).flatten();
                    if let Some((at, _)) = aim.filter(|c| c.1 > LEAST) {
                        self.strikes_at(at, FALLS);
                        give(Job::Strike {
                            owner,
                            sat: sat.id,
                            at,
                        });
                    }
                }
                SatKind::Laser if sat.task.is_none() && !sat.spent => {
                    let best = self.crowded(LASER, false);
                    if let Some((at, _)) = best {
                        give(Job::Burn {
                            owner,
                            sat: sat.id,
                            at,
                            to: None,
                        });
                    }
                }
                _ => {}
            }
        }
    }
}
