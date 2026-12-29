//! The document: sheets of paper carrying individually placed strikes, and the
//! typewriter operations that put them there.
//!
//! Every distance is in twips (1/1440 inch), in which all the classic pitches
//! and line spacings are whole numbers.
use crate::fonts;
use serde::{Deserialize, Serialize};

pub const TWIPS_PER_INCH: i32 = 1440;
pub const TWIPS_PER_POINT: i32 = 20;
/// Changes whenever the rendering of a saved seed changes.
pub const EFFECTS_VERSION: u32 = 2;
const FORMAT: &str = "typeit";
const FORMAT_VERSION: u32 = 1;
const MAX_SIDE: i32 = 24 * TWIPS_PER_INCH;
const MIN_SIDE: i32 = 2 * TWIPS_PER_INCH;
/// Tab stops are every five spaces, as on most machines.
const TAB_SPACES: i32 = 5;

/// One impression of one type slug on the paper.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Strike {
    #[serde(rename = "c")]
    pub ch: char,
    /// Left edge of the character's space.
    pub x: i32,
    /// Baseline.
    pub y: i32,
    /// Everything random about this impression follows from this number.
    #[serde(rename = "s")]
    pub seed: u32,
    #[serde(rename = "f")]
    pub font: usize,
    /// Type size in points.
    #[serde(rename = "z")]
    pub size: i32,
    /// Width of the character's space.
    #[serde(rename = "p")]
    pub pitch: i32,
}

/// How strongly each layer of the simulated key strike shows, all from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TypeSettings {
    // Key wear, fixed for each key.
    pub wear: f32,
    pub clog: f32,
    // Strike pressure. At 0.5, `pressure` is an ordinary, sound strike.
    pub pressure: f32,
    pub unevenness: f32,
    // Ribbon.
    pub dryness: f32,
    pub fading: f32,
    pub weave: f32,
    // Ink on paper.
    pub tooth: f32,
    pub bleed: f32,
    // Misalignment.
    pub alignment: f32,
    pub wobble: f32,
}

impl Default for TypeSettings {
    fn default() -> Self {
        Self::MEDIUM
    }
}

impl TypeSettings {
    /// Perfectly even, solid type.
    pub const fn clean() -> Self {
        Self {
            wear: 0.0,
            clog: 0.0,
            pressure: 0.5,
            unevenness: 0.0,
            dryness: 0.0,
            fading: 0.0,
            weave: 0.0,
            tooth: 0.0,
            bleed: 0.0,
            alignment: 0.0,
            wobble: 0.0,
        }
    }

    pub const LIGHT: Self = Self {
        wear: 0.2,
        clog: 0.1,
        pressure: 0.52,
        unevenness: 0.25,
        dryness: 0.05,
        fading: 0.15,
        weave: 0.2,
        tooth: 0.25,
        bleed: 0.3,
        alignment: 0.25,
        wobble: 0.12,
    };

    pub const MEDIUM: Self = Self {
        wear: 0.6,
        clog: 0.45,
        pressure: 0.55,
        unevenness: 0.5,
        dryness: 0.12,
        fading: 0.35,
        weave: 0.55,
        tooth: 0.5,
        bleed: 0.5,
        alignment: 0.6,
        wobble: 0.25,
    };

    pub const HEAVY: Self = Self {
        wear: 0.9,
        clog: 0.9,
        pressure: 0.68,
        unevenness: 0.85,
        dryness: 0.25,
        fading: 0.6,
        weave: 0.7,
        tooth: 0.6,
        bleed: 0.8,
        alignment: 1.0,
        wobble: 0.5,
    };

    pub const PRESETS: [(&'static str, Self); 3] =
        [("Light", Self::LIGHT), ("Medium", Self::MEDIUM), ("Heavy", Self::HEAVY)];

    pub fn sanitize(&mut self) {
        for amount in [
            &mut self.wear,
            &mut self.clog,
            &mut self.pressure,
            &mut self.unevenness,
            &mut self.dryness,
            &mut self.fading,
            &mut self.weave,
            &mut self.tooth,
            &mut self.bleed,
            &mut self.alignment,
            &mut self.wobble,
        ] {
            *amount = amount.clamp(0.0, 1.0);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Paper {
    White,
    Ivory,
    Cream,
}

impl Paper {
    pub const ALL: [Paper; 3] = [Paper::White, Paper::Ivory, Paper::Cream];

    pub fn rgb(self) -> [u8; 3] {
        match self {
            Paper::White => [255, 255, 255],
            Paper::Ivory => [250, 247, 236],
            Paper::Cream => [243, 234, 211],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PageSetup {
    pub width: i32,
    pub height: i32,
    pub left: i32,
    pub right: i32,
    pub top: i32,
    pub bottom: i32,
    /// Distance the platen turns for each carriage return.
    pub line_feed: i32,
    /// Return the carriage automatically, carrying the unfinished word. When
    /// off, the keys lock at the right margin.
    pub auto_return: bool,
    pub paper: Paper,
}

impl Default for PageSetup {
    fn default() -> Self {
        Self {
            width: 12240,
            height: 15840,
            left: 1440,
            right: 1440,
            top: 1440,
            bottom: 1440,
            line_feed: 240,
            auto_return: true,
            paper: Paper::White,
        }
    }
}

impl PageSetup {
    /// Name, width and height, portrait.
    pub const SIZES: [(&'static str, i32, i32); 5] = [
        ("Letter", 12240, 15840),
        ("Legal", 12240, 20160),
        ("A4", 11906, 16838),
        ("A5", 8391, 11906),
        ("Half letter", 7920, 12240),
    ];

    pub fn size_name(&self) -> &'static str {
        let (short, long) = (self.width.min(self.height), self.width.max(self.height));
        Self::SIZES.iter().find(|s| (s.1, s.2) == (short, long)).map_or("Custom", |s| s.0)
    }

    /// Keeps the sheet usable whatever was entered or loaded.
    pub fn sanitize(&mut self) {
        self.width = self.width.clamp(MIN_SIDE, MAX_SIDE);
        self.height = self.height.clamp(MIN_SIDE, MAX_SIDE);
        // At least an inch of the sheet stays between opposite margins.
        self.left = self.left.clamp(0, self.width - TWIPS_PER_INCH);
        self.right = self.right.clamp(0, self.width - TWIPS_PER_INCH - self.left);
        self.top = self.top.clamp(0, self.height - TWIPS_PER_INCH);
        self.bottom = self.bottom.clamp(0, self.height - TWIPS_PER_INCH - self.top);
        self.line_feed = self.line_feed.clamp(120, 720);
    }

    fn first_line(&self) -> i32 {
        self.top + 240
    }

    fn last_line(&self) -> i32 {
        let lines = (self.height - self.bottom - self.first_line()) / self.line_feed;
        self.first_line() + lines.max(0) * self.line_feed
    }
}

/// The type currently mounted in the machine. Affects what is typed next.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Machine {
    pub font: usize,
    pub size: i32,
    pub pitch: i32,
}

impl Machine {
    pub const SIZES: std::ops::RangeInclusive<i32> = 6..=24;
    pub const PITCHES: std::ops::RangeInclusive<i32> = 60..=480;
    /// The pitches on offer, in characters per inch.
    pub const PER_INCH: [i32; 6] = [5, 6, 8, 10, 12, 15];

    /// The pitch that suits a type size, keeping the proportions of the
    /// classic 12 point type at 10 to the inch.
    pub fn pitch_for(size: i32) -> i32 {
        Self::PER_INCH
            .map(|n| TWIPS_PER_INCH / n)
            .into_iter()
            .min_by_key(|pitch| (pitch - size * 12).abs())
            .expect("there are pitches")
    }
}

impl Default for Machine {
    fn default() -> Self {
        Self { font: fonts::default_index(), size: 12, pitch: 144 }
    }
}

/// Where the next character will land.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Carriage {
    pub page: usize,
    pub x: i32,
    pub y: i32,
    /// The margin release: set by deliberately moving past the right margin.
    #[serde(default)]
    pub released: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Typed {
    Ok,
    /// The key does not exist on this typeface.
    NoSuchKey(char),
    /// The carriage is at the right margin or the edge of the paper.
    Locked,
}

/// What a view has to redraw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Struck(usize, Strike),
    /// Everything around this strike must be recomposed.
    Disturbed(usize, Strike),
    All,
}

#[derive(Clone, Copy, Debug)]
enum Op {
    Add(usize, Strike),
    Remove(usize, usize, Strike),
    NewPage,
}

#[derive(Clone, Debug)]
struct Edit {
    ops: Vec<Op>,
    before: Carriage,
    after: Carriage,
}

#[derive(Serialize, Deserialize)]
struct File {
    format: String,
    version: u32,
    effects_version: u32,
    /// `Strike::font` and `Machine::font` index this list.
    fonts: Vec<String>,
    setup: PageSetup,
    type_settings: TypeSettings,
    machine: Machine,
    paper_seed: u32,
    carriage: Carriage,
    pages: Vec<Vec<Strike>>,
}

/// A document read from a file, and what about it could not be kept.
pub struct Loaded {
    pub doc: Document,
    /// Typefaces the document needs but this build does not contain.
    pub missing_fonts: Vec<String>,
    /// It was made with effects this version replaced, so it looks different.
    pub older_effects: bool,
}

#[derive(Clone)]
pub struct Document {
    pub setup: PageSetup,
    pub settings: TypeSettings,
    pub machine: Machine,
    pub paper_seed: u32,
    pub carriage: Carriage,
    pages: Vec<Vec<Strike>>,
    changes: Vec<Change>,
    undo: Vec<Edit>,
    redo: Vec<Edit>,
    open: Option<Edit>,
    rng: u64,
    revision: u64,
    saved_revision: u64,
}

impl Document {
    pub fn new() -> Self {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        Self::with_seed(now.map_or(1, |d| d.as_nanos() as u64))
    }

    pub fn with_seed(seed: u64) -> Self {
        let mut doc = Self {
            setup: PageSetup::default(),
            settings: TypeSettings::default(),
            machine: Machine::default(),
            paper_seed: 0,
            carriage: Carriage::default(),
            pages: vec![Vec::new()],
            changes: vec![Change::All],
            undo: Vec::new(),
            redo: Vec::new(),
            open: None,
            rng: seed,
            revision: 0,
            saved_revision: 0,
        };
        doc.paper_seed = doc.random();
        doc.home();
        doc
    }

    /// SplitMix64.
    fn random(&mut self) -> u32 {
        self.rng = self.rng.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.rng;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        (z ^ (z >> 31)) as u32
    }

    pub fn pages(&self) -> &[Vec<Strike>] {
        &self.pages
    }

    pub fn is_blank(&self) -> bool {
        self.pages.iter().all(Vec::is_empty)
    }

    pub fn is_modified(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn mark_saved(&mut self, revision: u64) {
        self.saved_revision = revision;
    }

    pub fn take_changes(&mut self) -> Vec<Change> {
        std::mem::take(&mut self.changes)
    }

    // ---- editing primitives, all undoable -------------------------------

    /// Runs `f` as a single undo step.
    fn edit<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        if self.open.is_some() {
            return f(self);
        }
        self.open = Some(Edit { ops: Vec::new(), before: self.carriage, after: self.carriage });
        let result = f(self);
        let mut edit = self.open.take().unwrap();
        if !edit.ops.is_empty() {
            edit.after = self.carriage;
            self.undo.push(edit);
            self.redo.clear();
            self.revision += 1;
        }
        result
    }

    fn perform(&mut self, op: Op) {
        self.apply(op);
        self.open.as_mut().expect("edits happen inside edit()").ops.push(op);
    }

    fn apply(&mut self, op: Op) {
        match op {
            Op::Add(page, strike) => {
                self.pages[page].push(strike);
                self.changes.push(Change::Struck(page, strike));
            }
            Op::Remove(page, index, strike) => {
                self.pages[page].remove(index);
                self.changes.push(Change::Disturbed(page, strike));
            }
            Op::NewPage => self.pages.push(Vec::new()),
        }
    }

    fn revert(&mut self, op: Op) {
        match op {
            Op::Add(page, strike) => {
                self.pages[page].pop();
                self.changes.push(Change::Disturbed(page, strike));
            }
            Op::Remove(page, index, strike) => {
                self.pages[page].insert(index, strike);
                self.changes.push(Change::Disturbed(page, strike));
            }
            Op::NewPage => {
                self.pages.pop();
            }
        }
    }

    pub fn undo(&mut self) {
        if let Some(edit) = self.undo.pop() {
            for &op in edit.ops.iter().rev() {
                self.revert(op);
            }
            self.carriage = edit.before;
            self.redo.push(edit);
            self.revision += 1;
        }
    }

    pub fn redo(&mut self) {
        if let Some(edit) = self.redo.pop() {
            for &op in &edit.ops {
                self.apply(op);
            }
            self.carriage = edit.after;
            self.undo.push(edit);
            self.revision += 1;
        }
    }

    /// Lifts off every strike on the carriage's line with `x` in `from..to`.
    fn remove_between(&mut self, from: i32, to: i32) -> Vec<Strike> {
        let Carriage { page, y, .. } = self.carriage;
        let mut removed = Vec::new();
        for index in (0..self.pages[page].len()).rev() {
            let strike = self.pages[page][index];
            if strike.y == y && (from..to).contains(&strike.x) {
                self.perform(Op::Remove(page, index, strike));
                removed.push(strike);
            }
        }
        removed.reverse();
        removed
    }

    // ---- typing ----------------------------------------------------------

    fn right_limit(&self) -> i32 {
        self.setup.width - self.setup.right
    }

    pub fn type_char(&mut self, ch: char) -> Typed {
        self.edit(|doc| match ch {
            '\n' => {
                doc.carriage_return();
                Typed::Ok
            }
            '\r' => Typed::Ok,
            '\t' => {
                doc.tab();
                Typed::Ok
            }
            ' ' | '\u{a0}' => {
                doc.carriage.x += doc.machine.pitch;
                doc.keep_on_paper();
                Typed::Ok
            }
            _ => doc.strike(ch),
        })
    }

    /// Types a run of text as one undo step, reporting the first problem.
    pub fn type_text(&mut self, text: &str) -> Typed {
        self.edit(|doc| {
            let mut first_problem = Typed::Ok;
            for ch in text.chars() {
                match doc.type_char(ch) {
                    Typed::Ok => {}
                    Typed::Locked => return Typed::Locked,
                    problem if first_problem == Typed::Ok => first_problem = problem,
                    _ => {}
                }
            }
            first_problem
        })
    }

    fn strike(&mut self, ch: char) -> Typed {
        let Machine { font, size, pitch } = self.machine;
        let Some(ch) = key_for(font, ch) else { return Typed::NoSuchKey(ch) };

        if !self.carriage.released && self.carriage.x + pitch > self.right_limit() {
            if !self.setup.auto_return {
                return Typed::Locked;
            }
            self.wrap();
        }
        if self.carriage.x + pitch > self.setup.width {
            return Typed::Locked;
        }
        let seed = self.random();
        let Carriage { page, x, y, .. } = self.carriage;
        self.perform(Op::Add(page, Strike { ch, x, y, seed, font, size, pitch }));
        self.carriage.x += pitch;
        Typed::Ok
    }

    /// Returns the carriage, bringing along the word being typed.
    fn wrap(&mut self) {
        let end = self.carriage.x;
        let start = self.word_start();
        let word = if start > self.setup.left { self.remove_between(start, end) } else { Vec::new() };
        self.carriage_return();
        let Carriage { page, y, .. } = self.carriage;
        let shift = self.setup.left - start;
        for strike in word {
            self.perform(Op::Add(page, Strike { x: strike.x + shift, y, ..strike }));
            self.carriage.x = self.carriage.x.max(strike.x + shift + strike.pitch);
        }
    }

    /// Follows touching characters left from the carriage.
    fn word_start(&self) -> i32 {
        let mut start = self.carriage.x;
        while let Some(previous) = self.pages[self.carriage.page]
            .iter()
            .find(|s| s.y == self.carriage.y && s.x < start && s.x + s.pitch == start)
        {
            start = previous.x;
        }
        start
    }

    fn carriage_return(&mut self) {
        self.carriage.x = self.setup.left;
        self.carriage.released = false;
        let next = self.carriage.y + self.setup.line_feed;
        if next <= self.setup.height - self.setup.bottom {
            self.carriage.y = next;
        } else {
            self.feed_sheet();
        }
    }

    fn feed_sheet(&mut self) {
        if self.carriage.page + 1 == self.pages.len() {
            self.perform(Op::NewPage);
        }
        self.carriage.page += 1;
        self.home();
    }

    /// Goes to the top of the next sheet, adding one if needed.
    pub fn next_sheet(&mut self) {
        self.edit(Self::feed_sheet);
    }

    fn tab(&mut self) {
        let stop = TAB_SPACES * self.machine.pitch;
        let along = self.carriage.x - self.setup.left;
        self.carriage.x = self.setup.left + (along.div_euclid(stop) + 1) * stop;
        self.keep_on_paper();
    }

    /// Steps back one space and lifts off what was typed there.
    pub fn backspace(&mut self) {
        self.edit(|doc| {
            if doc.carriage.x == doc.setup.left && doc.carriage.y > doc.setup.first_line() {
                doc.carriage.y -= doc.setup.line_feed;
                doc.end_of_line();
            } else if doc.carriage.x == doc.setup.left && doc.carriage.page > 0 {
                doc.carriage.page -= 1;
                doc.carriage.y = doc.setup.last_line();
                doc.end_of_line();
            } else {
                // Step by the width of the character there, which may have been
                // typed at another pitch.
                let end = doc.carriage.x;
                let back = doc.pages[doc.carriage.page]
                    .iter()
                    .rev()
                    .find(|s| s.y == doc.carriage.y && s.x + s.pitch == end)
                    .map_or(doc.machine.pitch, |s| s.pitch);
                doc.carriage.x = (end - back).max(0);
                doc.lift_off();
            }
        });
    }

    /// Lifts off what is under the carriage without moving it.
    pub fn delete(&mut self) {
        self.edit(Self::lift_off);
    }

    fn lift_off(&mut self) {
        let half = self.machine.pitch / 2;
        self.remove_between(self.carriage.x - half + 1, self.carriage.x + half);
    }

    // ---- moving the carriage --------------------------------------------

    /// To the start of the current sheet.
    pub fn home(&mut self) {
        self.carriage.x = self.setup.left;
        self.carriage.y = self.setup.first_line();
        self.carriage.released = false;
    }

    pub fn start_of_line(&mut self) {
        self.carriage.x = self.setup.left;
        self.carriage.released = false;
    }

    pub fn end_of_line(&mut self) {
        let Carriage { page, y, .. } = self.carriage;
        let end = self.pages[page].iter().filter(|s| s.y == y).map(|s| s.x + s.pitch).max();
        self.place(end.unwrap_or(self.setup.left), y);
    }

    pub fn go_to_page(&mut self, page: usize) {
        self.carriage.page = page.min(self.pages.len() - 1);
    }

    /// Moves without typing, anywhere on the sheet.
    pub fn place(&mut self, x: i32, y: i32) {
        self.carriage.x = x;
        self.carriage.y = y;
        self.keep_on_paper();
        self.carriage.released = self.carriage.x + self.machine.pitch > self.right_limit();
    }

    pub fn nudge(&mut self, dx: i32, dy: i32) {
        self.place(self.carriage.x + dx, self.carriage.y + dy);
    }

    /// Moves to the character space and line nearest a point on the sheet.
    pub fn place_snapped(&mut self, x: i32, y: i32) {
        let (pitch, feed) = (self.machine.pitch, self.setup.line_feed);
        let column = (x - self.setup.left).div_euclid(pitch);
        // Letters sit above the baseline, so aim a little below the pointer.
        let line = (y + 70 - self.setup.first_line() + feed / 2).div_euclid(feed);
        self.place(self.setup.left + column * pitch, self.setup.first_line() + line * feed);
    }

    fn keep_on_paper(&mut self) {
        let widest = (self.setup.width - self.machine.pitch).max(0);
        self.carriage.x = self.carriage.x.clamp(0, widest);
        let shortest = self.machine.size * 15;
        self.carriage.y = self.carriage.y.clamp(shortest, self.setup.height - 40);
    }

    // ---- settings --------------------------------------------------------

    pub fn set_setup(&mut self, mut setup: PageSetup) {
        setup.sanitize();
        if setup == self.setup {
            return;
        }
        let blank = self.is_blank();
        self.setup = setup;
        if blank {
            self.home();
        } else {
            self.keep_on_paper();
        }
        self.settings_changed();
    }

    pub fn set_settings(&mut self, mut settings: TypeSettings) {
        settings.sanitize();
        if settings != self.settings {
            self.settings = settings;
            self.settings_changed();
        }
    }

    pub fn set_machine(&mut self, machine: Machine) {
        if machine != self.machine {
            self.machine = machine;
            self.keep_on_paper();
            self.revision += 1;
        }
    }

    fn settings_changed(&mut self) {
        self.revision += 1;
        self.changes.push(Change::All);
    }

    // ---- files -----------------------------------------------------------

    pub fn to_json(&self) -> String {
        let file = File {
            format: FORMAT.into(),
            version: FORMAT_VERSION,
            effects_version: EFFECTS_VERSION,
            fonts: fonts::all().iter().map(|f| f.name.to_owned()).collect(),
            setup: self.setup,
            type_settings: self.settings,
            machine: self.machine,
            paper_seed: self.paper_seed,
            carriage: self.carriage,
            pages: self.pages.clone(),
        };
        serde_json::to_string(&file).expect("documents are always representable")
    }

    pub fn from_json(json: &str) -> Result<Loaded, String> {
        let mut file: File =
            serde_json::from_str(json).map_err(|_| "This is not a TypeIt document.".to_owned())?;
        if file.format != FORMAT {
            return Err("This is not a TypeIt document.".into());
        }
        if file.version > FORMAT_VERSION || file.effects_version > EFFECTS_VERSION {
            return Err("This document was made with a newer version of TypeIt.".into());
        }

        let mut missing = Vec::new();
        let font_map: Vec<usize> = file
            .fonts
            .iter()
            .enumerate()
            .map(|(index, name)| {
                fonts::all().iter().position(|f| f.name == name).unwrap_or_else(|| {
                    if file.pages.iter().flatten().any(|s| s.font == index) {
                        missing.push(name.clone());
                    }
                    fonts::default_index()
                })
            })
            .collect();
        let font = |index: usize| font_map.get(index).copied().unwrap_or_else(fonts::default_index);
        let clamp = |v: i32, r: std::ops::RangeInclusive<i32>| v.clamp(*r.start(), *r.end());

        for strike in file.pages.iter_mut().flatten() {
            strike.font = font(strike.font);
            strike.x = strike.x.clamp(0, MAX_SIDE);
            strike.y = strike.y.clamp(0, MAX_SIDE);
            strike.size = clamp(strike.size, Machine::SIZES);
            strike.pitch = clamp(strike.pitch, Machine::PITCHES);
        }
        if file.pages.is_empty() {
            file.pages.push(Vec::new());
        }
        file.setup.sanitize();
        // Version 1 had unrelated settings, with no equivalents here.
        let older_effects = file.effects_version < EFFECTS_VERSION;
        if older_effects {
            file.type_settings = TypeSettings::default();
        }
        file.type_settings.sanitize();
        file.carriage.page = file.carriage.page.min(file.pages.len() - 1);

        let mut doc = Self::new();
        doc.machine = Machine {
            font: font(file.machine.font),
            size: clamp(file.machine.size, Machine::SIZES),
            pitch: clamp(file.machine.pitch, Machine::PITCHES),
        };
        doc.setup = file.setup;
        doc.settings = file.type_settings;
        doc.paper_seed = file.paper_seed;
        doc.carriage = file.carriage;
        doc.pages = file.pages;
        doc.keep_on_paper();
        Ok(Loaded { doc, missing_fonts: missing, older_effects })
    }
}

/// The key that types `ch`, substituting plain punctuation for typographic
/// punctuation the typeface lacks.
fn key_for(font: usize, ch: char) -> Option<char> {
    if ch.is_control() {
        return None;
    }
    if fonts::has_glyph(font, ch) {
        return Some(ch);
    }
    let plain = match ch {
        '\u{2018}' | '\u{2019}' | '\u{2032}' => '\'',
        '\u{201c}' | '\u{201d}' | '\u{2033}' => '"',
        '\u{2010}'..='\u{2015}' | '\u{2212}' => '-',
        _ => return None,
    };
    fonts::has_glyph(font, plain).then_some(plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(doc: &Document, page: usize, y: i32) -> String {
        let mut strikes: Vec<_> = doc.pages()[page].iter().filter(|s| s.y == y).collect();
        strikes.sort_by_key(|s| s.x);
        strikes.iter().map(|s| s.ch).collect()
    }

    #[test]
    fn typing_advances_on_a_fixed_grid() {
        let mut doc = Document::with_seed(1);
        doc.type_text("iW a");
        let xs: Vec<_> = doc.pages()[0].iter().map(|s| s.x).collect();
        assert_eq!(xs, [1440, 1584, 1872]);
    }

    #[test]
    fn long_lines_carry_the_word_and_undo_restores_it() {
        let mut doc = Document::with_seed(1);
        doc.type_text(&format!("{} abcdef", "x".repeat(60)));
        assert_eq!(line(&doc, 0, 1680), "x".repeat(60));
        assert_eq!(line(&doc, 0, 1920), "abcdef");
        assert_eq!(doc.carriage.x, 1440 + 6 * 144);
        doc.undo();
        assert!(doc.is_blank());
        doc.redo();
        assert_eq!(line(&doc, 0, 1920), "abcdef");
    }

    #[test]
    fn a_word_longer_than_the_line_just_breaks() {
        let mut doc = Document::with_seed(1);
        doc.type_text(&"x".repeat(70));
        assert_eq!(line(&doc, 0, 1680).len(), 65);
        assert_eq!(line(&doc, 0, 1920).len(), 5);
    }

    #[test]
    fn keys_lock_at_the_margin_until_released() {
        let mut doc = Document::with_seed(1);
        doc.set_setup(PageSetup { auto_return: false, ..doc.setup });
        assert_eq!(doc.type_text(&"x".repeat(66)), Typed::Locked);
        assert_eq!(doc.pages()[0].len(), 65);
        doc.nudge(144, 0);
        assert_eq!(doc.type_char('y'), Typed::Ok);
        assert_eq!(doc.type_text(&"y".repeat(50)), Typed::Locked);
        assert!(doc.pages()[0].iter().all(|s| s.x + s.pitch <= doc.setup.width));
    }

    #[test]
    fn overtyping_keeps_both_and_backspace_lifts_both() {
        let mut doc = Document::with_seed(1);
        doc.type_text("o");
        doc.nudge(-144, 0);
        doc.type_text("/");
        assert_eq!(doc.pages()[0].len(), 2);
        doc.backspace();
        assert!(doc.is_blank());
        assert_eq!(doc.carriage.x, 1440);
        doc.undo();
        assert_eq!(doc.pages()[0].iter().map(|s| s.ch).collect::<String>(), "o/");
    }

    #[test]
    fn sheets_are_added_at_the_bottom_margin() {
        let mut doc = Document::with_seed(1);
        doc.type_text(&"a\n".repeat(60));
        assert_eq!(doc.pages().len(), 2);
        assert_eq!(doc.pages()[0].len(), 54);
        doc.undo();
        assert_eq!(doc.pages().len(), 1);
    }

    #[test]
    fn backspace_at_the_left_margin_joins_the_line_above() {
        let mut doc = Document::with_seed(1);
        doc.type_text("abc\n");
        doc.backspace();
        assert_eq!((doc.carriage.x, doc.carriage.y), (1440 + 3 * 144, 1680));
        assert_eq!(doc.pages()[0].len(), 3);
    }

    #[test]
    fn clicks_snap_to_the_grid() {
        let mut doc = Document::with_seed(1);
        doc.place_snapped(1440 + 144 * 3 + 50, 1680 - 60);
        assert_eq!((doc.carriage.x, doc.carriage.y), (1440 + 144 * 3, 1680));
        doc.place_snapped(-500, 99999);
        assert!(doc.carriage.x >= 0 && doc.carriage.y <= doc.setup.height);
    }

    #[test]
    fn files_round_trip_exactly() {
        let mut doc = Document::with_seed(9);
        doc.set_settings(TypeSettings { wear: 0.123_456_7, ..doc.settings });
        doc.type_text("Dear Sir,\n\n\tQuite so.");
        let loaded = Document::from_json(&doc.to_json()).unwrap();
        assert!(loaded.missing_fonts.is_empty() && !loaded.older_effects);
        let back = loaded.doc;
        assert!(!back.is_modified());
        assert_eq!(back.pages(), doc.pages());
        assert_eq!(back.settings, doc.settings);
        assert_eq!(back.setup, doc.setup);
        assert_eq!((back.carriage, back.paper_seed), (doc.carriage, doc.paper_seed));
    }

    #[test]
    fn documents_with_the_first_effects_keep_their_typing() {
        let mut doc = Document::with_seed(9);
        doc.type_text("Dear Sir");
        let json = doc.to_json();
        let start = json.find("\"type_settings\":{").unwrap();
        let end = start + json[start..].find('}').unwrap() + 1;
        let old = format!(
            "{}\"type_settings\":{{\"density\":0.9,\"density_octaves\":2,\"pinhole_clumps\":true}}{}",
            &json[..start],
            &json[end..]
        )
        .replace("\"effects_version\":2", "\"effects_version\":1");
        let loaded = Document::from_json(&old).unwrap();
        assert!(loaded.older_effects);
        assert_eq!(loaded.doc.pages(), doc.pages());
        assert_eq!(loaded.doc.settings, TypeSettings::MEDIUM);
    }

    #[test]
    fn a_missing_typeface_is_replaced_by_the_default() {
        let mut doc = Document::with_seed(9);
        doc.type_text("Dear Sir");
        let name = fonts::get(doc.machine.font).name;
        let old = doc.to_json().replace(name, "American Typewriter Regular");
        let loaded = Document::from_json(&old).unwrap();
        assert_eq!(loaded.missing_fonts, ["American Typewriter Regular"]);
        assert!(loaded.doc.pages()[0].iter().all(|s| s.font == fonts::default_index()));
    }

    #[test]
    fn bad_files_are_refused_or_repaired() {
        assert!(Document::from_json("hello").is_err());
        assert!(Document::from_json("{}").is_err());
        let doc = Document::with_seed(1);
        let newer = doc.to_json().replace("\"version\":1", "\"version\":99");
        assert!(Document::from_json(&newer).is_err());
        let odd = doc.to_json().replace("\"width\":12240", "\"width\":-5");
        assert_eq!(Document::from_json(&odd).unwrap().doc.setup.width, MIN_SIDE);
        let odd = doc.to_json().replace("\"page\":0", "\"page\":7");
        assert_eq!(Document::from_json(&odd).unwrap().doc.carriage.page, 0);
    }
}
