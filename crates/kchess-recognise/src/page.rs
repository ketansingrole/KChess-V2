use image::DynamicImage;
use image::imageops::FilterType;

use crate::grid::MIN_SQUARE;
use crate::picture::Picture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    pub fn grown(&self, part: f32, width: u32, height: u32) -> Area {
        let dx = (self.width as f32 * part) as u32;
        let dy = (self.height as f32 * part) as u32;
        let x = self.x.saturating_sub(dx);
        let y = self.y.saturating_sub(dy);
        Area {
            x,
            y,
            width: (self.x + self.width + dx).min(width).saturating_sub(x),
            height: (self.y + self.height + dy).min(height).saturating_sub(y),
        }
    }

    fn contains(&self, other: &Area) -> bool {
        other.x >= self.x
            && other.y >= self.y
            && other.x + other.width <= self.x + self.width
            && other.y + other.height <= self.y + self.height
    }
}

const LONGEST_SEARCHED_SIDE: u32 = 1600;
const LEAST_BOARD_PART_OF_SHORTER_SIDE: f32 = 0.06;
const MOST_PATCH_SIDES_RATIO: f32 = 1.25;
const INK_BELOW_PAPER: u8 = 35;
const MARGIN_CHECKED_AROUND_PATCH: f32 = 0.08;

pub fn find_boards(page: &DynamicImage) -> Vec<Area> {
    let (width, height) = (page.width(), page.height());
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let scale = (LONGEST_SEARCHED_SIDE as f32 / width.max(height) as f32).min(1.);
    let scaled;
    let searched = if scale < 1. {
        scaled = page.resize(
            (width as f32 * scale) as u32,
            (height as f32 * scale) as u32,
            FilterType::Triangle,
        );
        &scaled
    } else {
        page
    };
    let grey = searched.to_luma8();
    let (w, h) = (grey.width() as usize, grey.height() as usize);
    let paper = paper_brightness(grey.as_raw());
    let ink: Vec<bool> = grey
        .as_raw()
        .iter()
        .map(|&v| v < paper.saturating_sub(INK_BELOW_PAPER))
        .collect();
    let least = (LEAST_BOARD_PART_OF_SHORTER_SIDE * w.min(h) as f32).max(8. * MIN_SQUARE) as u32;
    let patches: Vec<Area> = ink_patch_bounds(&ink, w, h)
        .into_iter()
        .filter(|patch| {
            let (long, short) = (
                patch.width.max(patch.height) as f32,
                patch.width.min(patch.height) as f32,
            );
            short >= least as f32 && long <= MOST_PATCH_SIDES_RATIO * short
        })
        .collect();
    let patches = outermost(patches);
    let back = 1. / scale;
    let mut boards: Vec<Area> = patches
        .into_iter()
        .map(|patch| Area {
            x: (patch.x as f32 * back) as u32,
            y: (patch.y as f32 * back) as u32,
            width: ((patch.width as f32 * back) as u32).min(width),
            height: ((patch.height as f32 * back) as u32).min(height),
        })
        .filter_map(|patch| squares_located_alone(page, patch))
        .collect();
    reading_order(&mut boards);
    boards
}

fn squares_located_alone(page: &DynamicImage, patch: Area) -> Option<Area> {
    let checked = patch.grown(MARGIN_CHECKED_AROUND_PATCH, page.width(), page.height());
    let picture = Picture::of(&page.crop_imm(checked.x, checked.y, checked.width, checked.height));
    let grid = crate::locate(&picture)?.grid;
    let scale = checked.width as f32 / picture.width as f32;
    let at = |start: f32, origin: u32| origin + (start.max(0.) * scale).round() as u32;
    Some(Area {
        x: at(grid.x, checked.x),
        y: at(grid.y, checked.y),
        width: (8. * grid.width * scale).round() as u32,
        height: (8. * grid.height * scale).round() as u32,
    })
}

fn outermost(mut patches: Vec<Area>) -> Vec<Area> {
    let all = patches.clone();
    patches.retain(|patch| {
        !all.iter()
            .any(|other| other != patch && other.contains(patch))
    });
    patches
}

fn paper_brightness(grey: &[u8]) -> u8 {
    let mut counts = [0usize; 256];
    for &v in grey {
        counts[usize::from(v)] += 1;
    }
    let wanted = grey.len() * 9 / 10;
    let mut seen = 0;
    for (value, count) in counts.iter().enumerate() {
        seen += count;
        if seen >= wanted {
            return value as u8;
        }
    }
    255
}

fn ink_patch_bounds(ink: &[bool], width: usize, height: usize) -> Vec<Area> {
    let mut seen = vec![false; ink.len()];
    let mut stack = Vec::new();
    let mut found = Vec::new();
    for start in 0..ink.len() {
        if !ink[start] || seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut left, mut top, mut right, mut bottom) = (width, height, 0, 0);
        while let Some(at) = stack.pop() {
            let (x, y) = (at % width, at / width);
            left = left.min(x);
            right = right.max(x);
            top = top.min(y);
            bottom = bottom.max(y);
            for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                    let next = ny * width + nx;
                    if ink[next] && !seen[next] {
                        seen[next] = true;
                        stack.push(next);
                    }
                }
            }
        }
        found.push(Area {
            x: left as u32,
            y: top as u32,
            width: (right - left + 1) as u32,
            height: (bottom - top + 1) as u32,
        });
    }
    found
}

fn reading_order(boards: &mut Vec<Area>) {
    boards.sort_by_key(|board| board.y);
    let mut rows: Vec<Vec<Area>> = Vec::new();
    for board in boards.drain(..) {
        let middle = board.y + board.height / 2;
        match rows.last_mut() {
            Some(row)
                if row
                    .first()
                    .is_some_and(|first| middle < first.y + first.height) =>
            {
                row.push(board);
            }
            _ => rows.push(vec![board]),
        }
    }
    for mut row in rows {
        row.sort_by_key(|board| board.x);
        boards.extend(row);
    }
}
