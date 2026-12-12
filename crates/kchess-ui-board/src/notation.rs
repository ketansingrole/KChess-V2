use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use kchess_ui::space;

pub type Figurine = Option<Figurines>;

#[derive(Clone)]
pub struct Figurines {
    set: SharedString,
    color: Hsla,
}

impl Figurines {
    pub(crate) fn in_color(&self, color: Hsla) -> Figurines {
        Figurines {
            set: self.set.clone(),
            color,
        }
    }
}

pub fn figurine(cx: &App) -> Figurine {
    let frontend = &crate::settings::frontend(cx);
    frontend.figurine_notation.then(|| Figurines {
        set: crate::board::looks::piece_set(&frontend.piece_set)
            .to_string()
            .into(),
        color: cx.global::<crate::theme::Palette>().text,
    })
}

const FIGURINE_SIDE: Pixels = px(15.);

pub fn shown(san: &str, figurine: &Figurine) -> AnyElement {
    let Some(Figurines { set, color }) = figurine else {
        return san.to_string().into_any_element();
    };
    let mut parts: Vec<AnyElement> = Vec::new();
    let mut text = String::new();
    for part in split_piece_letters(san) {
        match part {
            Part::Text(c) => text.push(c),
            Part::Piece(letter) => {
                if !text.is_empty() {
                    parts.push(std::mem::take(&mut text).into_any_element());
                }
                parts.push(
                    svg()
                        .path(SharedString::from(format!("pieces/{set}/b{letter}.svg")))
                        .flex_none()
                        .size(FIGURINE_SIDE)
                        .text_color(*color)
                        .into_any_element(),
                );
            }
        }
    }
    if !text.is_empty() {
        parts.push(text.into_any_element());
    }
    div()
        .flex()
        .flex_row()
        .justify_center()
        .items_center()
        .when(parts.len() > 1, |row| row.gap(space::HAIRLINE))
        .children(parts)
        .into_any_element()
}

#[derive(Debug, PartialEq)]
enum Part {
    Text(char),
    Piece(char),
}

fn split_piece_letters(san: &str) -> Vec<Part> {
    san.chars()
        .map(|c| match c {
            'K' | 'Q' | 'R' | 'B' | 'N' => Part::Piece(c),
            c => Part::Text(c),
        })
        .collect()
}
