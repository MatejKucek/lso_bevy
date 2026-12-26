//! The colour in which each owner is shown at the moment: his own, or a shade of that of his team. Everything that
//! draws asks here. It is kept in atomics and not in a resource, since helpers far from any system need it and the
//! units are listed by many threads.

use super::units::COLORS;
use crate::sim::OWNERS;
use bevy::math::Vec3;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

static SHOWN: [[AtomicU32; 3]; OWNERS] = {
    let mut all = [const { [const { AtomicU32::new(0) }; 3] }; OWNERS];
    let mut o = 0;
    while o < OWNERS {
        let c = COLORS[o];
        all[o] = [
            AtomicU32::new(c.x.to_bits()),
            AtomicU32::new(c.y.to_bits()),
            AtomicU32::new(c.z.to_bits()),
        ];
        o += 1;
    }
    all
};
static CHANGES: AtomicU32 = AtomicU32::new(0);

/// The colour of an owner, linear.
pub fn of(owner: usize) -> Vec3 {
    let [x, y, z] = &SHOWN[owner];
    Vec3::new(
        f32::from_bits(x.load(Relaxed)),
        f32::from_bits(y.load(Relaxed)),
        f32::from_bits(z.load(Relaxed)),
    )
}

/// Counts up with every change, for what is only drawn anew when something has changed.
pub fn changes() -> u32 {
    CHANGES.load(Relaxed)
}

pub fn set(colors: &[Vec3; OWNERS]) {
    if (0..OWNERS).all(|o| of(o) == colors[o]) {
        return;
    }
    for (shown, color) in SHOWN.iter().zip(colors) {
        for (cell, part) in shown.iter().zip(color.to_array()) {
            cell.store(part.to_bits(), Relaxed);
        }
    }
    CHANGES.fetch_add(1, Relaxed);
}
