//! Remote-first title rows with a stationary, wide selection window.
use super::{
    render::{
        Canvas,
        Face::{Body, Bold, Display, Normal},
        rect, rgb, rgba,
    },
    ui::{Action, App, Tab},
};
use open_player_core::{Item, Row, Shelf, shelves};
use std::time::{Duration, Instant};

#[derive(Default)]
pub struct Browser {
    shelves: Vec<Shelf>,
    cursor: Vec<usize>,
    row: Option<usize>,
    slide: Option<(Instant, usize, usize)>,
}

impl Browser {
    pub fn new(items: &[Item], rows: &[Row]) -> Self {
        let shelves = shelves(items, rows);
        Self {
            cursor: vec![0; shelves.len()],
            shelves,
            ..Default::default()
        }
    }
    pub fn rebuild(&mut self, items: &[Item], rows: &[Row], selected: Option<i64>) {
        let name = self.row.map(|i| self.shelves[i].title);
        let mut next = Self::new(items, rows);
        if let Some(title) = name
            && !next.shelves.is_empty()
        {
            let row = next
                .shelves
                .iter()
                .position(|s| s.title == title)
                .unwrap_or(0);
            let at = next.shelves[row]
                .rows
                .iter()
                .position(|&n| {
                    rows[n]
                        .entries
                        .iter()
                        .any(|&i| Some(items[i].id) == selected)
                })
                .unwrap_or(0);
            next.row = Some(row);
            next.cursor[row] = at;
        }
        *self = next;
    }
    pub fn position(&self) -> Option<(usize, usize)> {
        self.row.map(|r| (r, self.cursor[r]))
    }
    pub fn first(&self, row: usize) -> usize {
        self.cursor.get(row).copied().unwrap_or_default()
    }
    pub fn reset(&mut self) {
        self.row = None;
        self.slide = None;
    }
    pub fn live(&mut self) -> bool {
        if let Some((start, r, _)) = self.slide {
            let length = if self.row == Some(r) { 530 } else { 690 };
            if start.elapsed() < Duration::from_millis(length) {
                return true;
            }
            self.slide = None;
            return true;
        }
        false
    }
    fn index(&self, r: usize, c: usize) -> Option<usize> {
        self.shelves.get(r)?.rows.get(c).copied()
    }
}

use super::theme::{self, TEXT as WHITE};

impl App {
    pub fn go_tile(&mut self, r: usize, col: usize) {
        let Some(index) = self.browser.index(r, col) else {
            return;
        };
        let previous = self.browser.position();
        if previous != Some((r, col)) {
            self.browser.slide = Some(if let Some((old, pos)) = previous {
                (Instant::now(), old, pos)
            } else {
                (Instant::now(), usize::MAX, 0)
            });
        }
        self.browser.row = Some(r);
        self.browser.cursor[r] = col;
        self.selected = self.rows[index].current;
        self.focus = Action::Tile(r, col);
    }

    pub fn leave_collection(&mut self) {
        self.browser.reset();
        self.focus = Action::Primary;
        self.selected = self.rows.first().map_or(0, |r| r.current);
    }

    pub fn move_title(&mut self, dx: i32, dy: i32) -> bool {
        if self.tab != Tab::Home
            || self.detail
            || self.settings.is_some()
            || self.active.is_some()
            || self.browser.shelves.is_empty()
        {
            return false;
        }
        let Some((r, col)) = self.browser.position() else {
            if dy > 0
                && matches!(
                    self.focus,
                    Action::Primary | Action::Details | Action::Card(_) | Action::Tile(..)
                )
            {
                self.go_tile(0, self.browser.first(0));
                return true;
            }
            return false;
        };
        if !matches!(self.focus, Action::Tile(..)) {
            if dy > 0 {
                self.focus = Action::Tile(r, col);
                return true;
            }
            return false;
        }
        if dy < 0 && r == 0 {
            self.leave_collection();
        } else if dy != 0 {
            let target = r
                .saturating_add_signed(dy as isize)
                .min(self.browser.shelves.len() - 1);
            self.go_tile(target, self.browser.first(target));
        } else {
            let column = col
                .saturating_add_signed(dx as isize)
                .min(self.browser.shelves[r].rows.len() - 1);
            self.go_tile(r, column);
        }
        true
    }

    pub fn collections(&mut self, c: &Canvas) {
        let Some((row, column)) = self.browser.position() else {
            return;
        };
        let (w, h) = (c.width, c.height);
        let x = w * 0.034;
        let large = (w * 0.469).min(h * 0.89);
        let height = large * 9. / 16.;
        let small = height * 0.615;
        let gap = (w * 0.009).clamp(10., 18.);
        let top = 0.181 * h;
        let heading = top - 0.077 * h;
        let stride = h * 0.76;
        c.fill(rect(0., 0., w, h), 0., rgb(theme::BLACK));
        let mut dy = 0.;
        let mut dx = 0.;
        let mut previous = None;
        let mut blend = 1.;
        let mut text_alpha = 1.;
        if let Some((start, old, pos)) = self.browser.slide {
            let dt = start.elapsed().as_secs_f32();
            if old == row {
                let fraction = (1. - dt / 0.50).clamp(0., 1.).powi(3);
                dx = (column as f32 - pos as f32).clamp(-1., 1.) * (small + gap) * fraction;
                previous = self
                    .browser
                    .index(old, pos)
                    .map(|idx| self.rows[idx].current);
                blend = 1. - (1. - dt / 0.32).clamp(0., 1.).powi(3);
                text_alpha = ((dt - 0.09) / 0.32).clamp(0., 1.);
            } else {
                let fraction = (1. - dt / 0.68).clamp(0., 1.).powi(4);
                dy = if old == usize::MAX {
                    h * 0.38 * fraction
                } else if row > old {
                    stride * fraction
                } else {
                    -stride * fraction
                };
                text_alpha = (dt / 0.38).clamp(0., 1.);
            }
        }
        let max = (w / (small + gap)).ceil() as usize + 1;
        for r in row.saturating_sub(1)..=(row + 1).min(self.browser.shelves.len() - 1) {
            let shift = (r as f32 - row as f32) * stride + dy;
            let y = top + shift;
            if y + height + 132. < 0. || heading + shift >= h {
                continue;
            }
            c.text(
                self.browser.shelves[r].title,
                rect(x, heading + shift, w - x * 2., 48.),
                Bold,
                24,
                false,
                rgb(WHITE),
            );
            let watching = self.browser.shelves[r].title == "Continue Watching";
            let active = r == row;
            let pos = self.browser.first(r);
            let first = if active { pos.saturating_sub(2) } else { pos };
            let end = (pos + max).min(self.browser.shelves[r].rows.len());
            for i in first..end {
                if active && i == pos {
                    continue;
                }
                let relative = i as f32 - pos as f32;
                let left = x
                    + relative * (small + gap)
                    + if active {
                        dx + if i > pos { large - small } else { 0. }
                    } else {
                        0.
                    };
                let area = rect(left, y, small, height);
                if area.right < 0. || area.left >= w {
                    continue;
                }
                let index = self.rows[self.browser.shelves[r].rows[i]].current;
                self.fetch(index);
                let hover = self.hit_area(Action::Tile(r, i), area);
                let item = &self.items[index];
                if let Some(image) = self.images.get(&item.id) {
                    c.image(image, area, 8., 1.);
                } else {
                    c.fill(area, 8., rgb(theme::CARD));
                }
                c.shaded_surface(area, false, 8., rgba(0, 0.), rgba(0, 0.81));
                let size = if item.title.chars().count() <= 11 {
                    23
                } else {
                    17
                };
                c.text(
                    &item.title.to_uppercase(),
                    rect(left + 7., y + height * 0.60, small - 14., 65.),
                    Display,
                    size,
                    true,
                    rgb(WHITE),
                );
                if watching {
                    Self::timeline(c, item, rect(left + 7., area.bottom - 11., small - 14., 5.));
                }
                if hover {
                    c.border(area, 8., 2., rgb(WHITE));
                }
            }
            if !active {
                continue;
            }
            let idx = self.rows[self.browser.shelves[r].rows[pos]].current;
            self.fetch(idx);
            let area = rect(x, y, large, height);
            self.hit_area(Action::Tile(row, column), area);
            c.fill(area, 8., rgb(theme::CARD));
            if let Some(i) = previous
                && blend < 1.
                && let Some(image) = self.images.get(&self.items[i].id)
            {
                c.image(image, area, 8., 1.);
            }
            let item = &self.items[idx];
            c.image(
                self.images.get(&item.id).unwrap_or(&c.backdrop),
                area,
                8.,
                blend,
            );
            c.shaded_surface(area, false, 8., rgba(0, 0.), rgba(0, 0.58));
            let font = match item.title.chars().count() {
                0..=10 => 53,
                11..=15 => 43,
                16..=22 => 33,
                _ => 26,
            };
            c.text(
                &item.title.to_uppercase(),
                rect(x + 23., y + height - 109., large - 50., 84.),
                Display,
                font,
                false,
                rgba(WHITE, blend),
            );
            if watching && item.position > 0 {
                Self::timeline(c, item, rect(x + 10., area.bottom - 15., large - 20., 5.));
            }
            c.border(area, 8., 2.6, rgb(WHITE));
            let meta = if watching && item.position > 0 {
                format!(
                    "{}   •   {} watched",
                    self.meta(idx),
                    super::view::clock(item.position)
                )
            } else {
                self.meta(idx)
            };
            c.text(
                &meta,
                rect(x + 9., area.bottom + 8., large + 45., 33.),
                Bold,
                17,
                false,
                rgba(WHITE, text_alpha),
            );
            if let Some(info) = &self.online.details {
                c.text(
                    &info.description,
                    rect(x + 9., area.bottom + 43., large - 7., 79.),
                    Body,
                    19,
                    false,
                    rgba(theme::TEXT_DIM, text_alpha),
                );
            } else if watching && item.position > 0 {
                let left = (item.duration - item.position).max(0);
                c.text(
                    &format!("{} remaining", super::view::clock(left)),
                    rect(x + 9., area.bottom + 47., large, 30.),
                    Normal,
                    18,
                    false,
                    rgba(theme::TEXT_DIM, text_alpha),
                );
            }
        }
        // Navigation stays above the moving rows and never changes hit targets mid-scroll.
        c.fill(rect(0., 0., w, heading + 3.), 0., rgb(theme::BLACK));
        self.header(c);
    }
}
