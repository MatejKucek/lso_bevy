//! Launch pads build what has been ordered. The goods are used up bit by bit as the work goes on, and it waits when
//! one of them is missing.

use super::super::nation::{perks::Stat, powers::Powers};
use super::super::units::DT;
use super::*;

/// So close to the end it is done: many small steps do not add up to exactly 1.
const NEARLY: f32 = 1.0 - 1e-4;

pub(super) fn build(
    orbit: &mut Orbit,
    powers: &Powers,
    buildings: &mut Query<(Entity, &mut Building)>,
) {
    let mut ready: Vec<(u8, Payload, Vec2)> = Vec::new();
    orbit.pads.retain_mut(|pad| {
        let Ok((_, mut b)) = buildings.get_mut(pad.id) else {
            return false;
        };
        if pad.is_ready() {
            return true;
        }
        let price = pad.payload.price();
        let seconds = price.seconds * powers.of(pad.owner, Stat::Time);
        let share = pad.share + DT / seconds;
        let share = if share > NEARLY { 1.0 } else { share };
        let used = price.goods.map(|g| (g as f32 * share).ceil() as i32);
        if (0..3).any(|g| b.stock[g] < used[g] - pad.used[g]) {
            return true;
        }
        for (g, used) in used.into_iter().enumerate() {
            b.stock[g] -= used - pad.used[g];
            b.owes[g] = price.goods[g] - used;
        }
        (pad.used, pad.share) = (used, share);
        if pad.is_ready() {
            ready.push((pad.owner, pad.payload, b.at));
        }
        true
    });
    for (owner, payload, at) in ready {
        orbit.tell(owner, News::Ready(payload), Some(at));
    }
}
