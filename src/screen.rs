//! A copy of the Mac's screen that knows what the phone hasn't seen yet.

use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use tokio::time::Instant;

use crate::pace::SHARP;

/// The screen is compared and sent in squares of this many pixels. JPEG works in blocks of 16, so
/// this keeps every block inside one square.
const TILE: usize = 64;
/// Red, green, blue and an unused byte.
pub const PIXEL: usize = 4;
/// With more parts than this, joining them costs the phone less than drawing each one.
const MANY_PARTS: usize = 32;
/// An update of at most this many tiles is probably an answer to a key or a tap.
const FEW: usize = 24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
}

#[derive(Clone, Copy)]
struct Tile {
    /// The phone has an older picture of this tile.
    changed: bool,
    /// It changed in the update that's arriving now, or last arrived.
    fresh: bool,
    /// It goes before other changes.
    urgent: bool,
    changed_at: Instant,
    /// The phone has this picture, but not a sharp one.
    rough: bool,
}

pub struct Screen {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
    tiles: Vec<Tile>,
    /// Where to go on when not all changes fit into one picture, so every part gets its turn.
    turn: usize,
}

impl Screen {
    /// Starts black, as the phone's does.
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            pixels: vec![0; width * height * PIXEL],
            tiles: vec![
                Tile {
                    changed: false,
                    fresh: false,
                    urgent: false,
                    changed_at: Instant::now(),
                    rough: false,
                };
                width.div_ceil(TILE) * height.div_ceil(TILE)
            ],
            turn: 0,
        }
    }

    /// Takes on a new size. The phone keeps some of its old picture, so all of it counts as changed.
    pub fn resize(&mut self, width: usize, height: usize) {
        *self = Self::new(width, height);
        self.tiles.iter_mut().for_each(|tile| tile.changed = true);
    }

    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }

    /// Writes part of a row of pixels, which must fit on the screen.
    pub fn write(&mut self, left: usize, row: usize, new: &[u8]) {
        let first_tile = row / TILE * self.columns();
        let start = (row * self.width + left) * PIXEL;
        let old = &mut self.pixels[start..start + new.len()];
        if old == new {
            return;
        }
        let right = left + new.len() / PIXEL;
        for column in left / TILE..right.div_ceil(TILE) {
            let from = (column * TILE).max(left) - left;
            let to = ((column + 1) * TILE).min(right) - left;
            let part = from * PIXEL..to * PIXEL;
            if old[part.clone()] != new[part.clone()] {
                old[part.clone()].copy_from_slice(&new[part]);
                let tile = &mut self.tiles[first_tile + column];
                (tile.changed, tile.fresh) = (true, true);
            }
        }
    }

    /// Call this when one update from the Mac is complete.
    pub fn finish_update(&mut self, now: Instant) {
        let is_small = self.tiles.iter().filter(|tile| tile.fresh).count() <= FEW;
        for tile in self.tiles.iter_mut().filter(|tile| tile.fresh) {
            tile.fresh = false;
            tile.changed_at = now;
            tile.urgent |= is_small;
        }
    }

    /// How many pixels the phone hasn't seen.
    pub fn changed(&self) -> usize {
        self.tiles.iter().filter(|tile| tile.changed).count() * TILE * TILE
    }

    /// When the phone's oldest rough part last changed.
    pub fn rough_since(&self) -> Option<Instant> {
        let rough = self.tiles.iter().filter(|tile| tile.rough && !tile.changed);
        rough.map(|tile| tile.changed_at).min()
    }

    /// Takes up to about `limit` pixels that the phone hasn't seen, urgent ones first.
    pub fn take_changes(&mut self, limit: usize) -> Vec<Area> {
        self.take(limit, |tile| tile.changed)
    }

    /// Takes up to about `limit` pixels that the phone has only seen roughly, and that haven't
    /// changed since `still_since`.
    pub fn take_rough(&mut self, limit: usize, still_since: Instant) -> Vec<Area> {
        self.take(limit, |tile| tile.rough && !tile.changed && tile.changed_at <= still_since)
    }

    /// Notes that the phone got these areas, but not sharply.
    pub fn mark_rough(&mut self, areas: &[Area]) {
        let columns = self.columns();
        for area in areas {
            for row in area.top / TILE..(area.top + area.height).div_ceil(TILE) {
                for column in area.left / TILE..(area.left + area.width).div_ceil(TILE) {
                    self.tiles[row * columns + column].rough = true;
                }
            }
        }
    }

    /// Copies the pixels of an area, row by row.
    pub fn copy(&self, area: Area) -> Vec<u8> {
        let mut copy = Vec::with_capacity(area.width * area.height * PIXEL);
        for row in area.top..area.top + area.height {
            let start = (row * self.width + area.left) * PIXEL;
            copy.extend_from_slice(&self.pixels[start..start + area.width * PIXEL]);
        }
        copy
    }

    fn columns(&self) -> usize {
        self.width.div_ceil(TILE)
    }

    fn take(&mut self, limit: usize, wanted: impl Fn(&Tile) -> bool) -> Vec<Area> {
        let columns = self.columns();
        let mut chosen: Vec<usize> =
            (0..self.tiles.len()).filter(|&index| wanted(&self.tiles[index])).collect();
        let limit = (limit / (TILE * TILE)).max(1);
        if chosen.len() > limit {
            // Urgent ones first, then the others from where the last picture ended.
            chosen.sort_by_key(|&index| (!self.tiles[index].urgent, index < self.turn, index));
            chosen.truncate(limit);
            self.turn = chosen.last().map_or(0, |last| last + 1);
            chosen.sort();
        }
        // Every run of neighbors in a row, as (row, first column, column after the last).
        let mut runs: Vec<(usize, usize, usize)> = Vec::new();
        for index in chosen {
            let tile = &mut self.tiles[index];
            (tile.changed, tile.urgent, tile.rough) = (false, false, false);
            let (row, column) = (index / columns, index % columns);
            match runs.last_mut() {
                Some((last_row, _, end)) if *last_row == row && *end == column => *end += 1,
                _ => runs.push((row, column, column + 1)),
            }
        }
        if runs.len() > MANY_PARTS {
            runs.dedup_by(|next, run| {
                let same_row = next.0 == run.0;
                if same_row {
                    run.2 = next.2;
                }
                same_row
            });
        }

        // Join runs with the same columns in neighboring rows.
        let mut blocks: Vec<(usize, usize, usize, usize)> = Vec::new();
        for (row, start, end) in runs {
            let above = blocks.iter_mut().find(|b| (b.1, b.2, b.3) == (row, start, end));
            match above {
                Some(block) => block.1 += 1,
                None => blocks.push((row, row + 1, start, end)),
            }
        }
        blocks
            .into_iter()
            .map(|(top, bottom, start, end)| {
                let (left, top) = (start * TILE, top * TILE);
                Area {
                    left,
                    top,
                    width: (end * TILE).min(self.width) - left,
                    height: (bottom * TILE).min(self.height) - top,
                }
            })
            .collect()
    }
}

/// Compresses the pixels of one area.
pub fn compress(pixels: &[u8], width: usize, height: usize, quality: u8) -> Vec<u8> {
    let mut file = Vec::new();
    let mut encoder = Encoder::new(&mut file, quality);
    // Storing color at half the detail saves a lot, but blurs small colored text.
    let detail = if quality >= SHARP { SamplingFactor::F_1_1 } else { SamplingFactor::F_2_2 };
    encoder.set_sampling_factor(detail);
    encoder
        .encode(pixels, width as u16, height as u16, ColorType::Rgba)
        .expect("areas aren't empty, and their size fits in 16 bits");
    file
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: usize = usize::MAX;

    fn area(left: usize, top: usize, width: usize, height: usize) -> Area {
        Area { left, top, width, height }
    }

    #[test]
    fn joins_neighboring_changes_and_stays_on_the_screen() {
        let mut screen = Screen::new(200, 150);
        for row in 60..150 {
            screen.write(70, row, &[9; 130 * PIXEL]);
        }
        assert_eq!(screen.take_changes(ALL), [area(64, 0, 136, 150)]);
        assert_eq!(screen.take_changes(ALL), []);
    }

    #[test]
    fn keeps_distant_changes_apart() {
        let mut screen = Screen::new(640, 384);
        screen.write(0, 0, &[9; PIXEL]);
        screen.write(639, 383, &[9; PIXEL]);
        assert_eq!(screen.take_changes(ALL), [area(0, 0, 64, 64), area(576, 320, 64, 64)]);
    }

    #[test]
    fn many_scattered_changes_become_a_few_areas() {
        let mut screen = Screen::new(1920, 1080);
        for row in (0..1080).step_by(TILE) {
            for left in (0..1920).step_by(TILE * 2) {
                screen.write(left, row, &[9; PIXEL]);
            }
        }
        assert_eq!(screen.take_changes(ALL), [area(0, 0, 1856, 1080)]);
    }

    #[test]
    fn takes_rough_areas_in_portions_but_never_changed_ones() {
        let mut screen = Screen::new(256, 64);
        let now = Instant::now();
        screen.mark_rough(&[area(0, 0, 256, 64)]);
        screen.write(0, 0, &[9; PIXEL]);
        assert_eq!(screen.take_rough(2 * TILE * TILE, now), [area(64, 0, 128, 64)]);
        assert_eq!(screen.take_rough(2 * TILE * TILE, now), [area(192, 0, 64, 64)]);
        assert_eq!(screen.take_rough(2 * TILE * TILE, now), []);
        assert_eq!(screen.take_changes(ALL), [area(0, 0, 64, 64)]);
    }

    #[test]
    fn a_part_that_still_moves_is_not_sharpened_but_the_rest_is() {
        let mut screen = Screen::new(256, 64);
        let now = Instant::now();
        let later = now + std::time::Duration::from_secs(1);
        screen.mark_rough(&[area(0, 0, 256, 64)]);
        screen.write(0, 0, &[9; PIXEL]);
        screen.finish_update(later);
        let changes = screen.take_changes(ALL);
        screen.mark_rough(&changes);
        assert!(screen.rough_since().is_some_and(|since| since <= now));
        assert_eq!(screen.take_rough(ALL, now), [area(64, 0, 192, 64)]);
        assert_eq!(screen.rough_since(), Some(later));
        assert_eq!(screen.take_rough(ALL, later), [area(0, 0, 64, 64)]);
    }

    #[test]
    fn a_letter_goes_before_the_rest_of_a_large_change() {
        let mut screen = Screen::new(1920, 1080);
        for row in 0..1080 {
            screen.write(0, row, &[9; 1920 * PIXEL]);
        }
        screen.finish_update(Instant::now());
        assert_eq!(screen.take_changes(30 * TILE * TILE), [area(0, 0, 1920, 64)]);
        screen.write(700, 900, &[70; PIXEL]);
        screen.finish_update(Instant::now());
        let next = screen.take_changes(30 * TILE * TILE);
        assert!(next.contains(&area(640, 896, 64, 64)), "{next:?}");
    }

    #[test]
    fn every_part_of_a_moving_screen_gets_its_turn() {
        let mut screen = Screen::new(640, 640);
        let mut seen = [false; 10];
        for shade in 1..=5 {
            for row in 0..640 {
                screen.write(0, row, &[shade; 640 * PIXEL]);
            }
            screen.finish_update(Instant::now());
            for part in screen.take_changes(20 * TILE * TILE) {
                seen[part.top / 64..(part.top + part.height) / 64].fill(true);
            }
        }
        assert_eq!(seen, [true; 10]);
    }
}
