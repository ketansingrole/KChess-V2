use gpui_kit::{Pixels, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogSize {
    Small,
    Medium,
    Large,
}

impl DialogSize {
    pub const ALL: [DialogSize; 3] = [DialogSize::Small, DialogSize::Medium, DialogSize::Large];

    pub const fn width(self) -> Pixels {
        match self {
            DialogSize::Small => px(460.),
            DialogSize::Medium => px(540.),
            DialogSize::Large => px(640.),
        }
    }
}

impl From<DialogSize> for Pixels {
    fn from(size: DialogSize) -> Pixels {
        size.width()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_size_is_wider_than_the_one_before_on_the_four_point_grid() {
        let widths = DialogSize::ALL.map(DialogSize::width);
        assert!(widths.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(widths.iter().all(|width| f32::from(*width) % 4. == 0.));
    }
}
