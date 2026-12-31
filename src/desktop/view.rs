use super::{
    render::{
        Canvas,
        Face::{Body, Bold, Display, Icon, Normal},
        Rect, rect, rgb, rgba,
    },
    settings::PAGES,
    ui::{Action, App, COLUMNS, Hit, Menu, Tab},
};

use super::theme::{
    self, BG as INK, BLACK, CARD, CARD_HOVER, OFF_WHITE as PAPER, RED, TEXT as WHITE,
    TEXT_DIM as MUTED, TRACK,
};
const PLAY: &str = "\u{e768}";
const PAUSE: &str = "\u{e769}";
const BACK: &str = "\u{e72b}";
const ADD: &str = "\u{e710}";
const VOLUME: &str = "\u{e767}";
const MUTED_ICON: &str = "\u{e74f}";
const FULLSCREEN: &str = "\u{e740}";
const CAPTIONS: &str = "\u{e7f0}";
const AUDIO: &str = "\u{e7f6}";
const INFO: &str = "\u{e946}";
const FILM: &str = "\u{e8b2}";

pub(super) fn clock(ms: i64) -> String {
    let sec = ms.max(0) / 1000;
    if sec < 3600 {
        format!("{}:{:02}", sec / 60, sec % 60)
    } else {
        format!("{}:{:02}:{:02}", sec / 3600, (sec / 60) % 60, sec % 60)
    }
}

fn inset(r: Rect, p: f32) -> Rect {
    Rect {
        left: r.left + p,
        top: r.top + p,
        right: r.right - p,
        bottom: r.bottom - p,
    }
}

fn blend(from: Rect, to: Rect, t: f32) -> Rect {
    Rect {
        left: from.left + (to.left - from.left) * t,
        top: from.top + (to.top - from.top) * t,
        right: from.right + (to.right - from.right) * t,
        bottom: from.bottom + (to.bottom - from.bottom) * t,
    }
}

impl App {
    pub(super) fn hit_area(&mut self, action: Action, bounds: Rect) -> bool {
        self.hits.push(Hit { action, bounds });
        self.focus == action
    }

    fn button(
        &mut self,
        c: &Canvas,
        action: Action,
        bounds: Rect,
        text: &str,
        icon: &str,
        primary: bool,
    ) {
        let focus = self.hit_area(action, bounds);
        let fg = if primary { rgb(INK) } else { rgb(WHITE) };
        c.fill(
            bounds,
            15.,
            if primary {
                rgb(PAPER)
            } else {
                rgba(if focus { CARD_HOVER } else { CARD }, 0.9)
            },
        );
        c.border(bounds, 15., 1., rgba(WHITE, 0.23));
        if focus {
            c.border(inset(bounds, -4.), 18., 2.4, rgb(WHITE));
        }
        let mut label = bounds;
        if !icon.is_empty() {
            let mark = Rect {
                left: bounds.left + 16.,
                right: bounds.left + 52.,
                ..bounds
            };
            if icon == PLAY {
                c.transport(mark, 21., false, fg);
            } else {
                c.text(icon, mark, Icon, 21, true, fg);
            }
            label.left += 33.;
        }
        c.text(text, label, Bold, 20, true, fg);
    }

    fn icon(&mut self, c: &Canvas, action: Action, bounds: Rect, icon: &str, alpha: f32) {
        if self.hit_area(action, bounds) {
            c.fill(bounds, 28., rgba(WHITE, alpha * 0.14));
            c.border(bounds, 28., 2.4, rgba(WHITE, alpha));
        }
        if icon == PLAY || icon == PAUSE {
            c.transport(bounds, 24., icon == PAUSE, rgba(WHITE, alpha));
        } else {
            c.text(icon, bounds, Icon, 24, true, rgba(WHITE, alpha));
        }
    }

    pub(super) fn header(&mut self, c: &Canvas) {
        let w = c.width;
        let row = rect(0., 0., w, 95.);
        self.icon(
            c,
            Action::Tab(Tab::Library),
            rect(28., 20., 53., 53.),
            "\u{e8f1}",
            1.,
        );
        self.icon(c, Action::Open, rect(86., 20., 53., 53.), ADD, 1.);
        if self.tab == Tab::Library {
            self.icon(c, Action::Folder, rect(145., 20., 53., 53.), "\u{e838}", 1.);
        }
        let mut x = w * 0.5 - 201.5;
        self.icon(
            c,
            Action::Tab(Tab::Search),
            rect(x, 19., 55., 55.),
            "\u{e721}",
            1.,
        );
        x += 63.;
        for (tab, text, width) in [
            (Tab::Home, "Home", 102.),
            (Tab::Shows, "Shows", 106.),
            (Tab::Movies, "Movies", 116.),
        ] {
            let area = rect(x, 22., width, 48.);
            let focus = self.hit_area(Action::Tab(tab), area);
            let on = self.tab == tab;
            let browsing = self.browser.position().is_some() && !focus;
            if on || focus {
                c.fill(
                    area,
                    25.,
                    if on && !browsing {
                        rgb(WHITE)
                    } else {
                        rgba(WHITE, 0.16)
                    },
                );
            }
            if focus {
                c.border(inset(area, -4.), 28., 2., rgba(WHITE, 0.85));
            }
            c.text(
                text,
                area,
                Bold,
                20,
                true,
                rgb(if on && !browsing { INK } else { WHITE }),
            );
            x += width + 8.;
        }
        self.icon(
            c,
            Action::Settings,
            rect(row.right - 84., 20., 53., 53.),
            "\u{e713}",
            1.,
        );
    }

    fn artwork(&self, c: &Canvas, area: Rect, radius: f32, index: Option<usize>) {
        let image = index
            .and_then(|i| self.images.get(&self.items[i].id))
            .unwrap_or(&c.backdrop);
        c.image(image, area, radius, 1.);
        c.shaded_surface(area, true, radius, rgba(BLACK, 0.92), rgba(BLACK, 0.));
        c.shaded_surface(area, false, radius, rgba(BLACK, 0.), rgba(BLACK, 0.60));
    }

    pub(super) fn meta(&self, index: usize) -> String {
        let item = &self.items[index];
        let mut parts = Vec::new();
        if let Some(facts) = &self.online.details
            && !facts.year.is_empty()
        {
            parts.push(facts.year.clone());
        }
        if let (Some(s), Some(e)) = (item.season, item.episode) {
            parts.push(format!("S{s}  E{e}"));
            let count = self.row().map_or(0, |r| r.entries.len());
            parts.push(format!(
                "{count} episode{}",
                if count == 1 { "" } else { "s" }
            ));
        } else {
            parts.push("Movie".into());
        }
        if item.duration > 0 {
            parts.push(clock(item.duration));
        }
        if let Some(facts) = &self.online.details {
            if !facts.genres.is_empty() {
                parts.push(facts.genres.clone());
            }
            if !facts.rating.is_empty() {
                parts.push(format!("IMDb  {}", facts.rating));
            }
        }
        parts.join("    •    ")
    }

    fn home(&mut self, c: &Canvas) {
        let (w, h) = (c.width, c.height);
        c.shade(rect(0., 0., w, h), false, rgb(theme::BRAND_BLACK), rgb(INK));
        self.header(c);
        let empty = self.items.is_empty();
        let recent = !self.filtered.is_empty()
            && self
                .filtered
                .iter()
                .all(|&row| self.items[self.rows[row].current].position > 0);
        let shelf = !empty;
        let bottom = if shelf {
            (h * 0.615).max(425.)
        } else {
            h - 28.
        };
        let bounds = rect(29., 95., w - 58., bottom - 95.);
        if !empty {
            self.fetch(self.selected);
            self.hit_area(Action::Details, bounds);
        }
        self.artwork(c, bounds, 22., (!empty).then_some(self.selected));
        c.border(bounds, 22., 1., rgba(WHITE, 0.1));
        let x = 60.;
        let y = bottom - 91.;
        if empty {
            let mid = bounds.bottom - 222.;
            c.text(
                "Open Player",
                rect(x, mid - 44., w - 130., 105.),
                Display,
                78,
                false,
                rgb(WHITE),
            );
            c.text(
                "Your movies and shows, on this device",
                rect(x + 3., mid + 68., 780., 44.),
                Normal,
                24,
                false,
                rgb(WHITE),
            );
            self.button(
                c,
                Action::Primary,
                rect(x, y, 187., 57.),
                "Open video",
                PLAY,
                true,
            );
            self.button(
                c,
                Action::Folder,
                rect(x + 207., y, 177., 57.),
                "Add folder",
                ADD,
                false,
            );
            self.button(
                c,
                Action::Scan,
                rect(x + 405., y, 236., 57.),
                "Find movies & shows",
                "",
                false,
            );
            return;
        }
        let index = self.selected;
        let item = &self.items[index];
        let resume = item.position > 0;
        let title = item.title.to_uppercase();
        let sp = match title.chars().count() {
            0..=11 => 78,
            12..=17 => 65,
            18..=24 => 49,
            _ => 40,
        };
        c.transport(rect(x, y - 190., 23., 25.), 18., false, rgb(RED));
        c.text(
            if item.episode.is_some() {
                "S E R I E S"
            } else {
                "M O V I E"
            },
            rect(x + 31., y - 192., 230., 29.),
            Bold,
            15,
            false,
            rgb(WHITE),
        );
        c.text(
            &title,
            rect(x - 2., y - 164., w * 0.72, 96.),
            Display,
            sp,
            false,
            rgb(WHITE),
        );
        c.text(
            &self.meta(index),
            rect(x + 2., y - 65., w - 134., 36.),
            Bold,
            18,
            false,
            rgb(WHITE),
        );
        self.button(
            c,
            Action::Primary,
            rect(x, y, 165., 56.),
            if resume { "Resume" } else { "Play" },
            PLAY,
            true,
        );
        self.button(
            c,
            Action::Details,
            rect(x + 184., y, 178., 56.),
            "More Info",
            INFO,
            false,
        );
        if let Some(facts) = &self.online.details
            && !facts.cast.is_empty()
        {
            c.text(
                &format!("Starring   {}", facts.cast),
                rect(w - 597., y + 7., 535., 50.),
                Normal,
                17,
                true,
                rgb(WHITE),
            );
        }
        if shelf {
            let focus = self.hit_area(
                Action::Tab(Tab::Library),
                rect(44., bottom + 10., 300., 44.),
            );
            c.text(
                if recent {
                    "Continue Watching"
                } else {
                    "Recommended"
                },
                rect(51., bottom + 8., 480., 51.),
                Bold,
                26,
                false,
                rgb(WHITE),
            );
            if focus {
                c.fill(rect(52., bottom + 54., 84., 3.), 1., rgb(WHITE));
            }
            self.pages(c, bottom + 12.);
            self.posters(c, bottom + 66., recent);
        }
    }

    pub(super) fn timeline(c: &Canvas, item: &open_player_core::Item, line: Rect) {
        if item.duration <= 0 || item.position <= 0 {
            return;
        }
        c.fill(line, 2., rgb(TRACK));
        c.fill(
            Rect {
                right: line.left
                    + (line.right - line.left)
                        * (item.position as f32 / item.duration as f32).clamp(0., 1.),
                ..line
            },
            2.,
            rgb(RED),
        );
    }

    fn pages(&mut self, c: &Canvas, y: f32) {
        let size = self.page_size();
        if self.filtered.len() <= size {
            return;
        }
        c.text(
            &format!(
                "{} – {}   /   {}",
                self.offset + 1,
                (self.offset + size).min(self.filtered.len()),
                self.filtered.len()
            ),
            rect(c.width - 321., y, 165., 44.),
            Normal,
            17,
            true,
            rgb(MUTED),
        );
        if self.offset > 0 {
            self.icon(
                c,
                Action::Page(-1),
                rect(c.width - 145., y, 44., 44.),
                "\u{e76b}",
                1.,
            );
        }
        if self.offset + size < self.filtered.len() {
            self.icon(
                c,
                Action::Page(1),
                rect(c.width - 90., y, 44., 44.),
                "\u{e76c}",
                1.,
            );
        }
    }

    fn grid(&mut self, c: &Canvas) {
        let w = c.width;
        self.header(c);
        let title = match self.tab {
            Tab::Movies => "Movies".into(),
            Tab::Shows => "Shows".into(),
            Tab::Recent => "Continue Watching".into(),
            Tab::Search if self.query.is_empty() => "Type to search…".into(),
            Tab::Search => format!("{}│", self.query),
            _ => "Library".into(),
        };
        c.text(
            &title,
            rect(48., 110., w - 390., 66.),
            Bold,
            40,
            false,
            rgb(PAPER),
        );
        self.pages(c, 122.);
        if self.filtered.is_empty() {
            let message = match self.tab {
                Tab::Search if !self.items.is_empty() => "No matching videos.",
                Tab::Recent => "Videos you pause will appear here.",
                _ => "Open a file or add a folder to start your library.",
            };
            c.text(
                message,
                rect(51., 201., w - 105., 60.),
                Normal,
                25,
                false,
                rgb(MUTED),
            );
        } else {
            self.posters(c, 201., self.tab == Tab::Recent);
            if self.tab == Tab::Library {
                self.icon(
                    c,
                    Action::Shuffle,
                    rect(236., 122., 46., 46.),
                    "\u{e8b1}",
                    1.,
                );
                self.button(
                    c,
                    Action::Scan,
                    rect(312., 117., 189., 52.),
                    "Scan Videos",
                    FILM,
                    false,
                );
            }
        }
    }

    fn posters(&mut self, c: &Canvas, top: f32, watching: bool) {
        let start = 0.032 * c.width;
        let step = (c.width - 2. * start) / 5.;
        let width = if self.tab == Tab::Home {
            (step * 0.82).min((c.height - top - 14.) * 5. / 7.)
        } else {
            (step * 0.843).min((c.height - top - 135.) * 5. / 7.)
        };
        let height = width * 7. / 5.;
        let gap = if self.tab == Tab::Home {
            24.
        } else {
            step - width
        };
        let extra = width;
        let active = self.poster;
        let t = self.poster_change.map_or(1., |(time, _)| {
            (time.elapsed().as_secs_f32() / 0.35).clamp(0., 1.)
        });
        let t = 1. - (1. - t).powi(3);
        let motion = self.poster_change;
        let weight = |n: usize| {
            (if active == Some(n) { t } else { 0. })
                + if motion.is_some_and(|(_, last)| last == Some(n)) {
                    1. - t
                } else {
                    0.
                }
        };
        let end = (self.offset + COLUMNS).min(self.filtered.len());
        let mut x = start + gap * 0.5;
        if end == self.offset + COLUMNS {
            x -= weight(end - 1) * extra;
        }
        for index in self.offset..end {
            let item_index = self.rows[self.filtered[index]].current;
            self.fetch(item_index);
            let expand = weight(index);
            let span = width + expand * extra;
            let r = rect(x, top, span, height);
            x += span + gap;
            let focus = self.hit_area(Action::Card(index), r);
            let item = &self.items[item_index];
            let name = item.title.to_uppercase();
            let resume = watching && item.position > 0;
            if let Some(image) = self.images.get(&item.id) {
                c.image(image, r, 10., 1.);
            } else {
                let palette = [0x36424d, 0x493240, 0x273b39, 0x384052, 0x4d3c32];
                c.material(r, 10., rgb(palette[item.id as usize % 5]), rgb(CARD));
                c.text(
                    FILM,
                    rect(r.left, r.top + 32., span, 80.),
                    Icon,
                    38,
                    true,
                    rgba(WHITE, 0.35),
                );
            }
            c.shaded_surface(r, false, 10., rgba(BLACK, 0.), rgba(BLACK, 0.82));
            let title_width = width + expand * extra * 0.55;
            let size = (((title_width - 15.) / (name.chars().count().max(1) as f32 * 0.68))
                .clamp(13., 26.)) as u16;
            c.text(
                &name,
                rect(
                    r.left + 8.,
                    r.top + height * 0.51,
                    title_width - 16.,
                    height * 0.25,
                ),
                Display,
                size,
                true,
                rgb(WHITE),
            );
            if resume {
                Self::timeline(c, item, rect(r.left + 10., r.bottom - 10., span - 20., 4.));
            }
            if focus {
                c.border(r, 10., 2., rgba(WHITE, 0.9));
            }
            if expand > 0.68 {
                let center = r.left + title_width * 0.5;
                let hovered = self.hit_area(
                    Action::Watch(index),
                    rect(center - 34., r.bottom - 85., 68., 72.),
                );
                let mark = rect(center - 19., r.bottom - 80., 38., 38.);
                c.fill(mark, 20., rgba(WHITE, if hovered { 0.99 } else { 0.23 }));
                c.transport(mark, 14., false, rgb(if hovered { INK } else { WHITE }));
                c.text(
                    if resume { "Resume" } else { "Watch" },
                    rect(center - 36., r.bottom - 42., 72., 28.),
                    Bold,
                    13,
                    true,
                    rgb(WHITE),
                );
            }
        }
        if self.tab != Tab::Home
            && let Some(index) = active
            && let Some(&r) = self.filtered.get(index)
        {
            let i = self.rows[r].current;
            let info = self.meta(i);
            let baseline = top + height + 28.;
            c.text(
                &info,
                rect(start + gap * 0.5, baseline, c.width - 150., 38.),
                Bold,
                18,
                false,
                rgba(WHITE, t),
            );
            if let Some(details) = &self.online.details {
                c.text(
                    &details.description,
                    rect(start + gap * 0.5, baseline + 43., c.width * 0.68, 76.),
                    Body,
                    18,
                    false,
                    rgba(MUTED, t),
                );
            } else if watching && self.items[i].position > 0 {
                let v = &self.items[i];
                c.text(
                    &format!("{} / {}", clock(v.position), clock(v.duration)),
                    rect(start + gap * 0.5, baseline + 39., 420., 37.),
                    Normal,
                    18,
                    false,
                    rgba(MUTED, t),
                );
            }
        }
    }

    fn details(&mut self, c: &Canvas) {
        let (w, h) = (c.width, c.height);
        let index = self.selected;
        self.fetch(index);
        self.artwork(c, rect(0., 0., w, h), 0., Some(index));
        let x = (w * 0.095).clamp(115., 165.);
        c.shade(
            rect(0., 0., x + 4., h),
            true,
            rgba(INK, 0.79),
            rgba(INK, 0.),
        );
        let rail = x * 0.39 - 26.;
        self.icon(c, Action::Back, rect(rail, 24., 54., 54.), BACK, 1.);
        for (i, (action, icon)) in [
            (Action::Tab(Tab::Search), "\u{e721}"),
            (Action::Tab(Tab::Home), "\u{e80f}"),
            (Action::Tab(Tab::Library), FILM),
        ]
        .into_iter()
        .enumerate()
        {
            self.icon(
                c,
                action,
                rect(rail, h * 0.48 - 103. + 76. * i as f32, 54., 54.),
                icon,
                1.,
            );
        }
        let season = self.items[index].season;
        let episode = self.items[index].episode;
        let entries = self.season_entries();
        let mut seasons = self
            .row()
            .into_iter()
            .flat_map(|r| r.entries.iter())
            .filter_map(|&i| self.items[i].season)
            .collect::<Vec<_>>();
        seasons.dedup();
        if let Some(n) = season {
            let area = rect(w - 391., 32., 190., 45.);
            let focus = self.hit_area(Action::Season, area);
            c.fill(area, 10., rgba(WHITE, if focus { 0.34 } else { 0.15 }));
            c.border(area, 10., 1.3, rgba(WHITE, if focus { 1. } else { 0.35 }));
            c.text(
                &format!("Season {n}"),
                rect(area.left + 17., area.top, 138., 45.),
                Bold,
                19,
                false,
                rgb(WHITE),
            );
            c.text(
                "\u{e70d}",
                rect(area.right - 46., area.top, 37., 45.),
                Icon,
                17,
                true,
                rgb(WHITE),
            );
        }
        self.icon(
            c,
            Action::Forget,
            rect(w - 160., 27., 54., 54.),
            "\u{e74d}",
            1.,
        );
        self.icon(
            c,
            Action::Settings,
            rect(w - 94., 27., 54., 54.),
            "\u{e713}",
            1.,
        );
        let has_episodes = self
            .online
            .details
            .as_ref()
            .is_some_and(|d| !d.episodes.is_empty());
        let shelf = if episode.is_some() {
            h - if has_episodes { 307. } else { 238. }
        } else {
            h - 48.
        };
        let buttons = shelf - 86.;
        let info = self.online.details.as_ref();
        let y = if info.is_some() {
            buttons - 296.
        } else {
            buttons - 219.
        };
        let title = &self.items[index].title;
        let font = match title.chars().count() {
            0..=11 => 91,
            12..=16 => 70,
            17..=23 => 53,
            _ => 40,
        };
        c.text(
            &title.to_uppercase(),
            rect(x - 3., y, 0.68 * w, 124.),
            Display,
            font,
            false,
            rgb(WHITE),
        );
        c.text(
            &self.meta(index),
            rect(x + 1., y + 127., w * 0.65, 34.),
            Bold,
            19,
            false,
            rgb(WHITE),
        );
        if let Some(info) = info {
            c.text(
                &info.description,
                rect(x + 1., y + 174., w * 0.486, 71.),
                Body,
                18,
                false,
                rgb(WHITE),
            );
            if !info.cast.is_empty() {
                c.text(
                    &format!("Starring   {}", info.cast),
                    rect(x + 1., y + 243., w * 0.56, 28.),
                    Normal,
                    17,
                    false,
                    rgb(MUTED),
                );
            }
        }
        let item = &self.items[index];
        let resume = item.position > 0;
        self.button(
            c,
            Action::Primary,
            rect(x, buttons, 171., 55.),
            if resume { "Resume" } else { "Play" },
            PLAY,
            true,
        );
        if resume {
            self.icon(
                c,
                Action::Restart,
                rect(x + 188., buttons, 55., 55.),
                "\u{e72c}",
                1.,
            );
        }
        if episode.is_some() {
            c.text(
                "Episodes",
                rect(x, shelf, 424., 39.),
                Bold,
                24,
                false,
                rgb(WHITE),
            );
            let current = seasons.iter().position(|s| Some(*s) == season).unwrap_or(0);
            for (at, &n) in seasons
                .iter()
                .skip(current.saturating_sub(2))
                .take(5)
                .enumerate()
            {
                let r = rect(x + 151. + at as f32 * 130., shelf, 120., 40.);
                let focus = self.hit_area(Action::ChooseSeason(n), r);
                if focus {
                    c.fill(r, 12., rgba(WHITE, 0.19));
                }
                c.text(
                    &format!("Season {n}"),
                    r,
                    Bold,
                    18,
                    true,
                    rgba(WHITE, if Some(n) == season || focus { 1. } else { 0.58 }),
                );
                if Some(n) == season {
                    c.fill(rect(r.left + 12., r.bottom - 2., 96., 3.), 1., rgb(WHITE));
                }
            }
            if self.episode_page > 0 {
                self.icon(
                    c,
                    Action::Page(-1),
                    rect(w - 155., shelf - 7., 45., 45.),
                    "\u{e76b}",
                    1.,
                );
            }
            if self.episode_page + COLUMNS < entries.len() {
                self.icon(
                    c,
                    Action::Page(1),
                    rect(w - 91., shelf - 7., 45., 45.),
                    "\u{e76c}",
                    1.,
                );
            }
            let width = ((w - x - 106.) / COLUMNS as f32).min(310.);
            let height = (width * 9. / 16.).min(133.);
            for (at, &i) in entries
                .iter()
                .skip(self.episode_page)
                .take(COLUMNS)
                .enumerate()
            {
                self.fetch(i);
                let tile = rect(x + at as f32 * (width + 16.), shelf + 51., width, height);
                let focus = self.hit_area(Action::Episode(i), tile);
                let b = if focus {
                    inset(tile, -4. * self.focus_fraction())
                } else {
                    tile
                };
                let ep = &self.items[i];
                if let Some(image) = self.images.get(&ep.id) {
                    c.image(image, b, 10., 1.);
                } else {
                    c.fill(b, 10., rgb(CARD_HOVER));
                    c.text(FILM, b, Icon, 33, true, rgba(WHITE, 0.38));
                }
                c.shaded_surface(b, false, 10., rgba(INK, 0.), rgba(BLACK, 0.7));
                if focus {
                    c.border(b, 10., 3., rgb(WHITE));
                }
                let circle = rect(b.left + 11., b.bottom - 41., 29., 29.);
                c.fill(circle, 15., rgba(INK, 0.58));
                c.border(circle, 15., 1.5, rgb(WHITE));
                c.transport(circle, 12., false, rgb(WHITE));
                if ep.duration > 0 {
                    let stamp = clock(ep.duration);
                    c.text(
                        &stamp,
                        rect(b.right - 90., b.bottom - 42., 87., 35.),
                        Bold,
                        14,
                        true,
                        rgb(WHITE),
                    );
                }
                let number = ep.episode.unwrap_or_default();
                let fact = self.online.details.as_ref().and_then(|info| {
                    info.episodes
                        .iter()
                        .find(|e| Some(e.season) == ep.season && e.number == number)
                });
                let title = fact.map(|v| v.title.as_str()).filter(|v| !v.is_empty());
                let name = title.map_or_else(
                    || format!("Episode {number}"),
                    |name| format!("{number}. {name}"),
                );
                c.text(
                    &name,
                    rect(tile.left + 1., tile.bottom + 4., width, 28.),
                    Bold,
                    17,
                    false,
                    rgb(if focus || i == index { WHITE } else { MUTED }),
                );
                if let Some(f) = fact {
                    c.text(
                        &f.summary,
                        rect(tile.left + 1., tile.bottom + 35., width, 40.),
                        Body,
                        14,
                        false,
                        rgb(MUTED),
                    );
                    let stamp = if ep.duration > 0 {
                        format!("{}  ·  {}", clock(ep.duration), f.date)
                    } else {
                        f.date.clone()
                    };
                    c.text(
                        &stamp,
                        rect(tile.left + 1., tile.bottom + 76., width, 25.),
                        Normal,
                        13,
                        false,
                        rgb(MUTED),
                    );
                }
            }
        }
        if self.season_open {
            self.hits.clear();
            let now = seasons.iter().position(|s| Some(*s) == season).unwrap_or(0);
            let first = now.saturating_sub(4).min(seasons.len().saturating_sub(9));
            let r = rect(w - 406., 84., 215., seasons.len().min(9) as f32 * 49. + 15.);
            c.fill(r, 15., rgba(CARD, 0.988));
            c.border(r, 15., 1., rgba(WHITE, 0.19));
            for (at, &s) in seasons.iter().skip(first).take(9).enumerate() {
                let bound = rect(r.left + 7., r.top + 7. + at as f32 * 49., 201., 47.);
                let focus = self.hit_area(Action::ChooseSeason(s), bound);
                if focus {
                    c.fill(bound, 9., rgb(WHITE));
                }
                c.text(
                    &format!("Season {s}"),
                    bound,
                    Bold,
                    18,
                    true,
                    rgb(if focus { INK } else { WHITE }),
                );
            }
        }
    }

    fn preferences(&mut self, c: &Canvas, which: usize) {
        let (w, h) = (c.width, c.height);
        c.shade(rect(0., 0., w, h), false, rgb(theme::BRAND_BLACK), rgb(INK));
        let x = (w - 1160.) * 0.5;
        let y = (h - 660.) * 0.5;
        self.icon(c, Action::Back, rect(x, y + 7., 58., 58.), BACK, 1.);
        c.text(
            "Settings",
            rect(x + 87., y, 490., 70.),
            Bold,
            42,
            false,
            rgb(WHITE),
        );
        c.text(
            "Open Player   0.2",
            rect(x + 953., y + 10., 195., 53.),
            Bold,
            17,
            true,
            rgb(MUTED),
        );
        for (i, (name, _)) in PAGES.iter().enumerate() {
            let area = rect(x, y + 107. + i as f32 * 73., 312., 62.);
            let focus = self.hit_area(Action::Section(i), area);
            if which == i || focus {
                c.fill(area, 14., rgba(WHITE, if focus { 1. } else { 0.12 }));
            }
            c.text(
                name,
                rect(area.left + 23., area.top, 276., 62.),
                Bold,
                22,
                false,
                rgb(if focus { INK } else { WHITE }),
            );
        }
        let page = x + 371.;
        let visible = PAGES[which].1.iter().filter(|key| key.available());
        let count = visible.clone().count() as f32;
        // Leave room for the hint when the playback page includes the timer.
        let step = (450. / count.max(1.)).min(69.);
        for (i, &key) in visible.enumerate() {
            let r = rect(page, y + 107. + i as f32 * step, 780., step - 8.);
            let focus = self.hit_area(Action::Adjust(key), r);
            c.fill(r, 12., rgba(WHITE, if focus { 0.20 } else { 0.062 }));
            if focus {
                c.border(r, 12., 2., rgb(WHITE));
            }
            c.text(
                key.label(),
                rect(r.left + 22., r.top, 406., step - 8.),
                Bold,
                21,
                false,
                rgb(WHITE),
            );
            c.text(
                self.prefs.value(key),
                rect(r.left + 471., r.top, 258., step - 8.),
                Normal,
                20,
                true,
                rgb(WHITE),
            );
            c.text(
                "\u{e76c}",
                rect(r.right - 46., r.top, 32., step - 8.),
                Icon,
                16,
                true,
                rgb(MUTED),
            );
        }
        let description = match which {
            0 => {
                "Automatic decoding uses the GPU when available. Low memory mode reduces buffering and turns off scrub thumbnails."
            }
            1 => {
                "Use Auto for system audio or Stereo for a two-channel mix. HDMI passthrough sends compatible formats to your receiver. Choose your spatial sound format in Windows."
            }
            _ => {
                "Online details send the visible title and type to Cinemeta for cast, synopsis and IMDb rating. Your files, preferences and history stay on this device."
            }
        };
        c.text(
            description,
            rect(page + 6., y + 118. + count * step, 754., 98.),
            Body,
            17,
            false,
            rgb(MUTED),
        );
        if which == 2 {
            self.button(
                c,
                Action::Scan,
                rect(page, y + 461., 293., 58.),
                "Scan Videos folder",
                FILM,
                true,
            );
            self.button(
                c,
                Action::Folder,
                rect(page + 314., y + 461., 187., 58.),
                "Add folder",
                ADD,
                false,
            );
            c.text(
                "Only scans your Windows Videos folder. Files you open directly bypass the filter.",
                rect(page, y + 545., 760., 76.),
                Body,
                18,
                false,
                rgb(MUTED),
            );
        }
    }

    fn focus_fraction(&self) -> f32 {
        self.transition.map_or(1., |(start, _)| {
            1. - (1. - (start.elapsed().as_secs_f32() / 0.16).min(1.)).powi(3)
        })
    }

    fn playback(&mut self, c: &Canvas) {
        if !self.controls {
            if self.status.state == "paused"
                && !self.sample
                && let Some(item) = self.items.get(self.selected)
            {
                let (w, h) = (c.width, c.height);
                let left = w * 0.065;
                c.shade(
                    rect(0., 0., w, h),
                    true,
                    rgba(BLACK, 0.76),
                    rgba(BLACK, 0.29),
                );
                c.text(
                    "You're watching",
                    rect(left, h * 0.39, w * 0.68, 34.),
                    Bold,
                    21,
                    false,
                    rgb(PAPER),
                );
                c.text(
                    &item.title,
                    rect(left, h * 0.39 + 37., w * 0.84, 90.),
                    Bold,
                    64,
                    false,
                    rgb(WHITE),
                );
                if let (Some(season), Some(episode)) = (item.season, item.episode) {
                    c.text(
                        &format!("Season {season}   ·   Episode {episode}"),
                        rect(left, h * 0.39 + 132., w * 0.7, 48.),
                        Bold,
                        27,
                        false,
                        rgb(WHITE),
                    );
                }
                c.text(
                    "Paused",
                    rect(w - 160., h - 78., 114., 42.),
                    Bold,
                    21,
                    true,
                    rgb(WHITE),
                );
            }
            return;
        }
        let (w, h) = (c.width, c.height);
        let width = (w - 148.).min(1660.);
        let left = (w - width) * 0.5;
        let right = left + width;
        let y = h - 119.;
        let seeking = self.seek_preview.is_some();
        let series = self.items[self.selected].episode.is_some();
        c.shade(
            rect(0., 0., w, h * 0.53),
            false,
            rgba(BLACK, 0.53),
            rgba(BLACK, 0.16),
        );
        c.shade(
            rect(0., h * 0.53, w, h * 0.47),
            false,
            rgba(BLACK, 0.16),
            rgba(BLACK, 0.75),
        );
        let close = rect(left, 39., 64., 64.);
        self.icon(c, Action::Back, close, "\u{e711}", 1.);
        for (i, (action, icon)) in [
            (Action::MiniPlayer, "\u{e8a7}"),
            (Action::Picture, "\u{e9a6}"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(left + 86. + i as f32 * 64., 43., 56., 56.);
            if action == Action::MiniPlayer {
                let focus = self.hit_area(action, r);
                if focus {
                    c.fill(r, 28., rgba(WHITE, 0.23));
                }
                c.border(
                    inset(rect(r.left + 9., r.top + 14., 38., 28.), 2.),
                    4.,
                    2.2,
                    rgb(WHITE),
                );
                c.fill(rect(r.left + 23., r.top + 26., 18., 11.), 2., rgb(WHITE));
            } else {
                self.icon(c, action, r, icon, 1.);
            }
        }
        {
            let text = if self.boost {
                "▶▶   2×".into()
            } else if self.sample {
                "Preview".into()
            } else if (self.speed - 1.).abs() > 0.001 {
                format!("{}×", self.speed)
            } else {
                self.items[self.selected].label()
            };
            let extent = (width - 562.).max(180.);
            let badge = rect((w - extent) * 0.5, 45., extent, 52.);
            c.text(&text, badge, Bold, 20, true, rgb(WHITE));
        }
        if self.sample {
            self.button(
                c,
                Action::Primary,
                rect(right - 215., 44., 215., 54.),
                "Play full video",
                PLAY,
                true,
            );
        } else {
            let level = rect(right - 228., 47., 152., 48.);
            let hot = self.hit_area(Action::Level, level);
            let volume = self.status.volume.clamp(0, 100) as f32;
            let radius = if hot { 6. } else { 5. };
            c.fill(
                rect(level.left, 71. - radius, 152., radius * 2.),
                radius,
                rgba(WHITE, 0.38),
            );
            if volume > 0. {
                c.fill(
                    rect(level.left, 71. - radius, 1.52 * volume, radius * 2.),
                    radius,
                    rgb(WHITE),
                );
            }
            self.icon(
                c,
                Action::Volume,
                rect(right - 65., 43., 56., 56.),
                if self.status.muted || volume == 0. {
                    MUTED_ICON
                } else {
                    VOLUME
                },
                1.,
            );
        }
        let rail = rect(left, y - 23., width, 46.);
        let progress = (self.seek_preview.unwrap_or(self.status.time) as f32
            / self.status.duration.max(1) as f32)
            .clamp(0., 1.);
        let cursor = rail.left + (rail.right - rail.left) * progress;
        if !seeking {
            let mid = h * 0.46;
            let playing = self.status.state == "playing" && !self.sample;
            for (n, action) in [Action::Skip(-1), Action::Pause, Action::Skip(1)]
                .into_iter()
                .enumerate()
            {
                let play = n == 1;
                let side = if play { 132. } else { 92. };
                let r = rect(
                    w * 0.5 + (n as f32 - 1.) * 206. - side / 2.,
                    mid - side / 2.,
                    side,
                    side,
                );
                let focus = self.hit_area(action, r);
                if focus {
                    c.fill(r, side / 2., rgba(WHITE, 0.12));
                }
                if play {
                    c.transport(r, 62., playing, rgb(WHITE));
                } else {
                    c.skip_mark(r, n == 2, rgb(WHITE));
                    c.text(
                        &(self.prefs.skip() / 1000).to_string(),
                        rect(r.left, r.top + 3., side, side),
                        Bold,
                        21,
                        true,
                        rgb(WHITE),
                    );
                }
            }
            if !self.sample {
                self.icon(
                    c,
                    Action::Menu(Menu::Subtitles),
                    rect(right - 147., y - 90., 58., 58.),
                    CAPTIONS,
                    1.,
                );
                let wave = rect(right - 223., y - 90., 58., 58.);
                if self.hit_area(Action::Menu(Menu::Audio), wave) {
                    c.fill(wave, 29., rgba(WHITE, 0.22));
                }
                for (i, size) in [9., 18., 13., 31., 22., 13., 8.].into_iter().enumerate() {
                    c.fill(
                        rect(
                            wave.left + 10. + i as f32 * 5.8,
                            y - 61. - size * 0.5,
                            3.1,
                            size,
                        ),
                        1.55,
                        rgb(WHITE),
                    );
                }
                self.icon(
                    c,
                    Action::Menu(Menu::Rates),
                    rect(right - 299., y - 90., 58., 58.),
                    "\u{ec4a}",
                    1.,
                );
                self.icon(
                    c,
                    Action::Fullscreen,
                    rect(right - 71., y - 90., 58., 58.),
                    FULLSCREEN,
                    1.,
                );
            }
        }
        let hot = self.hit_area(Action::Seek, rail);
        let half = if hot { 6. } else { 3. };
        c.fill(rect(left, y - half, width, half * 2.), half, rgb(TRACK));
        if cursor > left {
            c.fill(
                rect(left, y - half, cursor - left, half * 2.),
                half,
                rgb(RED),
            );
        }
        if self.status.seekable && !self.sample {
            c.fill(rect(cursor - 10., y - 10., 20., 20.), 10., rgb(RED));
        }
        let mut x = left;
        for (action, title, len) in [
            (Action::Menu(Menu::Info), "Info", 114.),
            (Action::Menu(Menu::Video), "Video track", 168.),
            (
                Action::Menu(Menu::Queue),
                if series {
                    "Episodes"
                } else {
                    "Continue Watching"
                },
                if series { 165. } else { 273. },
            ),
            (Action::Next, "Next episode", 218.),
        ] {
            if action == Action::Menu(Menu::Video) && !self.multiple_video_tracks() {
                continue;
            }
            if action == Action::Next
                && (!series || self.playlist.is_some() || self.next().is_none())
            {
                continue;
            }
            if self.sample && action != Action::Menu(Menu::Info) {
                continue;
            }
            let r = rect(x, y + 29., len, 56.);
            let hot = self.hit_area(action, r);
            if hot {
                c.fill(r, 16., rgb(CARD_HOVER));
            }
            c.text(title, r, Bold, 20, true, rgb(WHITE));
            x += len + 15.;
        }
        let times = format!(
            "{}   /   {}",
            clock(self.seek_preview.unwrap_or(self.status.time)),
            clock(self.status.duration)
        );
        c.text(
            &times,
            rect(right - 237., y + 29., 237., 56.),
            Bold,
            20,
            true,
            rgb(WHITE),
        );
        let cursor = cursor.clamp(116., w - 116.);
        if let Some(time) = self.seek_preview
            && let Some((at, Some(bitmap))) = &self.preview
            && (time - *at).abs() < 750
        {
            let r = rect(cursor - 105., y - 152., 210., 132.);
            c.fill(r, 14., rgba(INK, 0.98));
            c.image(bitmap, r, 14., 1.);
            c.fill(
                rect(cursor - 48., y - 61., 96., 35.),
                13.,
                rgba(0x000000, 0.76),
            );
            c.text(
                &clock(time),
                rect(cursor - 48., y - 61., 96., 35.),
                Bold,
                18,
                true,
                rgb(WHITE),
            );
            c.border(r, 14., 2., rgb(WHITE));
        } else if let Some(time) = self.seek_preview {
            let r = rect(cursor - 58., y - 61., 116., 44.);
            c.fill(r, 16., rgba(INK, 0.95));
            c.border(r, 16., 1.8, rgb(WHITE));
            c.text(&clock(time), r, Bold, 20, true, rgb(WHITE));
        }
        if let Some(menu) = self.menu {
            self.track_menu(c, menu);
        }
    }

    fn track_menu(&mut self, c: &Canvas, menu: Menu) {
        self.hits.clear();
        let x = c.width - 516.;
        let y = c.height - 668.;
        let area = rect(x, y, 466., 620.);
        c.fill(area, 26., rgba(CARD, 0.98));
        c.border(area, 26., 1.2, rgba(WHITE, 0.25));
        let heading = match menu {
            Menu::Video => "Video track",
            Menu::Audio => "Audio",
            Menu::Subtitles => "Subtitles",
            Menu::Info => "Playback info",
            Menu::Rates => "Playback speed",
            Menu::Queue if self.items[self.selected].episode.is_some() => "Episodes",
            Menu::Queue => "Continue Watching",
        };
        c.text(
            heading,
            rect(x + 26., y + 20., 330., 54.),
            Bold,
            30,
            false,
            rgb(PAPER),
        );
        self.icon(
            c,
            Action::Back,
            rect(x + 390., y + 20., 50., 50.),
            "\u{e711}",
            1.,
        );
        if menu == Menu::Rates {
            for i in 0..12 {
                let speed = 0.25 + i as f64 * 0.25;
                self.button(
                    c,
                    Action::SetSpeed(i),
                    rect(
                        x + 24. + (i % 2) as f32 * 214.,
                        y + 94. + (i / 2) as f32 * 82.,
                        202.,
                        66.,
                    ),
                    &format!("{speed}×"),
                    "",
                    (self.speed - speed).abs() < 0.001,
                );
            }
            return;
        }
        if menu == Menu::Queue {
            let queue = self.queue_items();
            if queue.is_empty() {
                c.text(
                    "No other videos in progress",
                    rect(x + 30., y + 100., 404., 58.),
                    Normal,
                    20,
                    false,
                    rgb(MUTED),
                );
            }
            for (i, &index) in queue.iter().skip(self.track_page).take(5).enumerate() {
                let name = self.items[index].label();
                self.button(
                    c,
                    Action::Episode(index),
                    rect(x + 24., y + 93. + i as f32 * 76., 416., 60.),
                    &name,
                    PLAY,
                    index == self.selected,
                );
            }
            if self.track_page > 0 {
                self.button(
                    c,
                    Action::Page(-1),
                    rect(x + 24., y + 516., 193., 54.),
                    "Previous",
                    "",
                    false,
                );
            }
            if queue.len() > self.track_page + 5 {
                self.button(
                    c,
                    Action::Page(1),
                    rect(x + 235., y + 516., 193., 54.),
                    "Next",
                    "",
                    false,
                );
            }
            return;
        }
        if menu == Menu::Info {
            let s = &self.status;
            for (i, (key, value)) in [
                ("Decoder output", format!("{} × {}", s.width, s.height)),
                ("Decoder", s.decoder.clone()),
                if s.target_transfer.is_empty() {
                    ("Source range", s.transfer.clone())
                } else {
                    (
                        "Source → renderer",
                        format!("{} → {}", s.transfer, s.target_transfer),
                    )
                },
                (
                    "Dropped frames",
                    s.lost
                        .map(|n| n.to_string())
                        .unwrap_or_else(|| "Unavailable".to_string()),
                ),
                ("Audio output", s.audio_output.clone()),
                (
                    "Audio",
                    s.audio
                        .iter()
                        .find(|t| t.selected)
                        .map(|v| v.name.clone())
                        .unwrap_or_else(|| "—".into()),
                ),
            ]
            .into_iter()
            .enumerate()
            {
                let top = y + 99. + i as f32 * 77.;
                c.text(
                    key,
                    rect(x + 30., top, 390., 29.),
                    Normal,
                    18,
                    false,
                    rgb(MUTED),
                );
                c.text(
                    &value,
                    rect(x + 30., top + 30., 402., 37.),
                    Bold,
                    21,
                    false,
                    rgb(WHITE),
                );
            }
            if !self.sample {
                self.button(
                    c,
                    Action::Rate,
                    rect(x + 23., y + 559., 197., 48.),
                    &format!("Speed   {}×", self.speed),
                    "",
                    false,
                );
                self.button(
                    c,
                    Action::Picture,
                    rect(x + 238., y + 559., 197., 48.),
                    ["Fit", "Fill", "Stretch"][self.fit],
                    "",
                    false,
                );
            }
            return;
        }
        let tracks = match menu {
            Menu::Video => &self.status.video,
            Menu::Audio => &self.status.audio,
            Menu::Subtitles => &self.status.subtitles,
            _ => return,
        };
        let count = tracks.len();
        let visible: Vec<_> = tracks
            .iter()
            .skip(self.track_page)
            .take(5)
            .cloned()
            .collect();
        for (i, t) in visible.iter().enumerate() {
            let text = if t.id == -1 { "Off" } else { &t.name };
            let r = rect(x + 22., y + 89. + i as f32 * 59., 422., 51.);
            let focus = self.hit_area(Action::Track(t.id), r);
            c.fill(r, 12., rgba(WHITE, if focus { 0.21 } else { 0.065 }));
            if focus {
                c.border(r, 12., 2., rgb(WHITE));
            }
            if t.selected {
                c.text(
                    "\u{e73e}",
                    rect(r.left + 7., r.top, 37., 51.),
                    Icon,
                    19,
                    true,
                    rgb(WHITE),
                );
            }
            c.text(
                text,
                rect(r.left + 48., r.top, 360., 51.),
                Normal,
                20,
                false,
                rgb(WHITE),
            );
        }
        if count == 0 {
            c.text(
                "No tracks found",
                rect(x + 28., y + 102., 390., 50.),
                Normal,
                21,
                false,
                rgb(MUTED),
            );
        }
        if self.track_page > 0 {
            self.icon(
                c,
                Action::Page(-1),
                rect(x + 32., y + 385., 44., 44.),
                "\u{e70e}",
                1.,
            );
        }
        if self.track_page + 5 < count {
            self.icon(
                c,
                Action::Page(1),
                rect(x + 375., y + 385., 44., 44.),
                "\u{e70d}",
                1.,
            );
        }
        if menu == Menu::Audio && !self.sample {
            self.button(
                c,
                Action::Stereo,
                rect(x + 24., y + 430., 418., 52.),
                "Switch to stereo",
                AUDIO,
                false,
            );
            c.text(
                &format!("Audio sync   {:+} ms", self.status.audio_delay),
                rect(x + 25., y + 487., 390., 43.),
                Normal,
                20,
                false,
                rgb(MUTED),
            );
            for (i, (ms, label)) in [(-50, "−50 ms"), (0, "Reset"), (50, "+50 ms")]
                .into_iter()
                .enumerate()
            {
                self.button(
                    c,
                    Action::AudioDelay(ms),
                    rect(x + 24. + i as f32 * 143., y + 540., 132., 52.),
                    label,
                    "",
                    false,
                );
            }
        }
        if menu == Menu::Subtitles {
            self.button(
                c,
                Action::AddSubtitle,
                rect(x + 24., y + 430., 418., 52.),
                "Add subtitle files",
                ADD,
                false,
            );
            let label = format!("Sync   {:+} ms", self.status.delay);
            c.text(
                &label,
                rect(x + 25., y + 487., 390., 43.),
                Normal,
                20,
                false,
                rgb(MUTED),
            );
            for (i, (ms, title)) in [(-50, "−50 ms"), (0, "Reset"), (50, "+50 ms")]
                .into_iter()
                .enumerate()
            {
                self.button(
                    c,
                    Action::Delay(ms),
                    rect(x + 24. + i as f32 * 143., y + 540., 132., 52.),
                    title,
                    "",
                    false,
                );
            }
        }
    }

    pub fn draw(&mut self, c: &Canvas) {
        self.hits.clear();
        if self.active.is_some() {
            self.playback(c);
        } else {
            let screen = rect(0., 0., c.width, c.height);
            c.fill(screen, 0., rgb(INK));
            if let Some(page) = self.settings {
                self.preferences(c, page);
            } else if self.detail && !self.items.is_empty() {
                self.details(c);
            } else if self.tab == Tab::Home && self.browser.position().is_some() {
                self.collections(c);
            } else if self.tab == Tab::Home {
                self.home(c);
            } else {
                self.grid(c);
            }
            if let Some((_, start, _)) = self.animation
                && let Some(item) = self.items.get(self.selected)
            {
                let t = self.anim_fraction();
                let image = self.images.get(&item.id).unwrap_or(&c.backdrop);
                let alpha = if self.detail { 1. - t.powi(3) } else { t };
                c.image(image, blend(start, screen, t), 15. * (1. - t), alpha);
            }
        }
        if let Some((message, _)) = &self.notice {
            let width = (message.chars().count() as f32 * 11. + 64.).clamp(320., c.width - 112.);
            let r = rect((c.width - width) / 2., 104., width, 60.);
            c.fill(r, 22., rgba(CARD, 0.99));
            c.border(r, 22., 1., rgba(WHITE, 0.7));
            c.text(message, inset(r, 10.), Normal, 20, true, rgb(WHITE));
        }
    }
}
