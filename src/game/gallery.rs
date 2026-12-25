//! Pictures of units for the panels, which `render/portrait.rs` paints.

use super::presets;
use super::ui::Picture;
use super::{Battle, PLAYER};
use crate::render::portrait::{Size, Studio, Wish};
use crate::sim::designs::{self, Design};
use crate::sim::units::Category;
use bevy::prelude::*;

/// The large picture of the unit that is being put together.
#[derive(Default)]
pub struct Large {
    pub image: Handle<Image>,
    /// Where the number of each slot belongs, as shares of the picture.
    pub spots: Vec<Vec2>,
    pub waiting: bool,
}

#[derive(Resource, Default)]
pub struct Gallery {
    /// Without a picture as long as it is being painted.
    small: Vec<(Design, Option<Picture>)>,
    pub large: Large,
}

impl Gallery {
    /// The picture of a unit, if it has been painted.
    pub fn of(&self, design: &Design) -> Option<Picture> {
        self.small.iter().find(|s| s.0 == *design)?.1.clone()
    }

    fn want(&mut self, studio: &Studio, design: Design) {
        if self.small.iter().any(|s| s.0 == design) {
            return;
        }
        self.small.push((design, None));
        let person = designs::category(design.chassis) == Category::Infantry;
        studio.ask(Wish {
            design,
            size: Size::Small,
            yaw: if person { 1.0 } else { 0.6 },
            slots: 0,
        });
    }
}

/// Orders what is missing and hangs up what has been painted.
pub fn fetch(
    battle: Res<Battle>,
    studio: Res<Studio>,
    mut gallery: ResMut<Gallery>,
    mut images: ResMut<Assets<Image>>,
) {
    let gallery = gallery.bypass_change_detection();
    if gallery.small.is_empty() {
        for category in Category::ALL {
            let kinds = presets::of(category).iter();
            kinds.for_each(|kind| gallery.want(&studio, presets::parts(*kind)));
            let hulls = category.rows().iter();
            hulls.for_each(|hull| gallery.want(&studio, presets::hull(*hull)));
        }
    }
    if battle.is_changed() {
        let own = &battle.snapshot.designs.own[PLAYER as usize];
        own.iter()
            .for_each(|kind| gallery.want(&studio, presets::parts(*kind)));
    }
    while let Some(portrait) = studio.next() {
        match portrait.wish.size {
            Size::Small => {
                let size = portrait.wish.size.pixels().as_vec2();
                let image = images.add(portrait.image);
                let design = portrait.wish.design;
                if let Some(place) = gallery.small.iter_mut().find(|s| s.0 == design) {
                    place.1 = Some(Picture::cell(image, size, 0, 0));
                }
            }
            Size::Large => {
                let large = &mut gallery.large;
                if large.image == Handle::default() {
                    large.image = images.add(portrait.image);
                } else {
                    images.insert(&large.image, portrait.image).ok();
                }
                large.spots = portrait.spots;
                large.waiting = false;
            }
        }
    }
}
