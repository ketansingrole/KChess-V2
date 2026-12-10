use gpui_kit::{BoxShadow, Hsla, Pixels, Styled, hsla, point, px};

use super::Palette;

const INK: f32 = 0.1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Elevation {
    Raised,
    Overlay,
}

impl Elevation {
    pub fn shadows(self) -> Vec<BoxShadow> {
        let layer = |y: f32, blur: f32, spread: f32| BoxShadow {
            color: hsla(0., 0., 0., INK),
            offset: point(px(0.), px(y)),
            blur_radius: px(blur),
            spread_radius: px(spread),
            inset: false,
        };
        match self {
            Elevation::Raised => vec![layer(4., 3., -1.), layer(2., 2., -2.)],
            Elevation::Overlay => vec![layer(10., 7.5, -3.), layer(4., 3., -4.)],
        }
    }
}

pub trait Elevate: Styled + Sized {
    fn elevate(self, level: Elevation, palette: &Palette) -> Self {
        if palette.high_contrast {
            self.border_1().border_color(palette.text)
        } else {
            self.shadow(level.shadows())
        }
    }
}

impl<E: Styled> Elevate for E {}

pub fn ring(color: Hsla, width: Pixels) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: width,
        inset: false,
    }]
}

pub fn inner_edge(color: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(1.),
        inset: true,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reach(level: Elevation) -> Pixels {
        level
            .shadows()
            .iter()
            .map(|shadow| shadow.offset.y + shadow.blur_radius + shadow.spread_radius)
            .fold(px(0.), |deepest, layer| deepest.max(layer))
    }

    #[test]
    fn an_overlay_casts_a_longer_shadow_than_a_raised_surface() {
        assert!(reach(Elevation::Overlay) > reach(Elevation::Raised));
    }

    #[test]
    fn every_level_is_ink_of_the_same_strength_so_only_its_reach_differs() {
        for level in [Elevation::Raised, Elevation::Overlay] {
            assert!(level.shadows().iter().all(|shadow| shadow.color.a == INK));
        }
    }
}
