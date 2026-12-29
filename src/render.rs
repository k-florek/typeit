//! Turns strikes into ink.
//!
//! There is one renderer and one resolution. The screen shows a reduction of
//! exactly the 300 dpi sheet that is printed and exported.
use crate::doc::{Document, Strike, TWIPS_PER_INCH, TypeSettings};
use crate::strike::{Stamp, stamp, stamp_rect};

pub const DPI: i32 = 300;
/// Fresh ribbon is not quite black.
const INK: [u8; 3] = [27, 25, 29];

pub fn to_px(twips: i32) -> f32 {
    twips as f32 * DPI as f32 / TWIPS_PER_INCH as f32
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PxRect {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
}

impl PxRect {
    pub fn intersect(self, o: PxRect) -> Option<PxRect> {
        let r = PxRect {
            x0: self.x0.max(o.x0),
            y0: self.y0.max(o.y0),
            x1: self.x1.min(o.x1),
            y1: self.y1.min(o.y1),
        };
        (r.x0 < r.x1 && r.y0 < r.y1).then_some(r)
    }
}

/// One rendered sheet. Each pixel says how much paper still shows: 255 is
/// bare, 0 is solid ink.
#[derive(Clone, PartialEq)]
pub struct Sheet {
    pub width: i32,
    pub height: i32,
    pub paper: Vec<u8>,
}

impl Sheet {
    pub fn render(doc: &Document, page: usize) -> Self {
        let width = to_px(doc.setup.width).round() as i32;
        let height = to_px(doc.setup.height).round() as i32;
        let mut sheet = Self { width, height, paper: vec![255; (width * height) as usize] };
        let strikes: Vec<&Strike> = doc.pages()[page].iter().collect();
        sheet.compose(&strikes, doc, sheet.bounds());
        sheet
    }

    pub fn bounds(&self) -> PxRect {
        PxRect { x0: 0, y0: 0, x1: self.width, y1: self.height }
    }

    /// Adds one strike on top of the rest and returns the area touched.
    pub fn strike(&mut self, strike: &Strike, doc: &Document) -> Option<PxRect> {
        let stamp = stamp(strike, &doc.settings, doc.paper_seed)?;
        self.press(&stamp, self.bounds());
        stamp.rect.intersect(self.bounds())
    }

    /// Redraws the surroundings of a strike that was removed or reinstated.
    pub fn repair(&mut self, strike: &Strike, doc: &Document, page: usize) -> Option<PxRect> {
        let area = stamp_rect(strike).intersect(self.bounds())?;
        for y in area.y0..area.y1 {
            let row = (y * self.width) as usize;
            self.paper[row + area.x0 as usize..row + area.x1 as usize].fill(255);
        }
        let strikes: Vec<&Strike> = doc.pages()[page]
            .iter()
            .filter(|s| stamp_rect(s).intersect(area).is_some())
            .collect();
        self.compose(&strikes, doc, area);
        Some(area)
    }

    /// Renders stamps on all cores, then presses them in typing order so the
    /// result never depends on how the work was divided.
    fn compose(&mut self, strikes: &[&Strike], doc: &Document, area: PxRect) {
        let render = |part: &[&Strike]| -> Vec<Stamp> {
            part.iter().filter_map(|s| stamp(s, &doc.settings, doc.paper_seed)).collect()
        };
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
        let share = strikes.len().div_ceil(cores).max(16);
        let stamps: Vec<Vec<Stamp>> = if strikes.len() <= share {
            vec![render(strikes)]
        } else {
            std::thread::scope(|scope| {
                let workers: Vec<_> =
                    strikes.chunks(share).map(|part| scope.spawn(move || render(part))).collect();
                workers.into_iter().map(|w| w.join().expect("rendering does not panic")).collect()
            })
        };
        for stamp in stamps.iter().flatten() {
            self.press(stamp, area);
        }
    }

    fn press(&mut self, stamp: &Stamp, area: PxRect) {
        let Some(r) = stamp.rect.intersect(area) else { return };
        let stride = stamp.rect.x1 - stamp.rect.x0;
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let ink = stamp.ink[((y - stamp.rect.y0) * stride + x - stamp.rect.x0) as usize];
                let paper = &mut self.paper[(y * self.width + x) as usize];
                *paper = ((*paper as u32 * (255 - ink as u32) + 127) / 255) as u8;
            }
        }
    }

    /// Reduces the sheet to `out_w` x `out_h`, computing only `part` of it.
    pub fn scaled(&self, out_w: usize, out_h: usize, part: PxRect) -> Vec<u8> {
        let across = weights(self.width as usize, out_w, part.x0 as usize..part.x1 as usize);
        let down = weights(self.height as usize, out_h, part.y0 as usize..part.y1 as usize);
        let mut out = Vec::with_capacity(across.len() * down.len());
        let mut row = vec![0u32; self.width as usize];
        let columns = across.first().map_or(0, |c| c.0)..across.last().map_or(0, |c| c.0 + c.1.len());
        for (y0, row_weights) in &down {
            row[columns.clone()].fill(0);
            for (k, weight) in row_weights.iter().enumerate() {
                let start = (y0 + k) * self.width as usize;
                let source = &self.paper[start..start + self.width as usize];
                for x in columns.clone() {
                    row[x] += weight * source[x] as u32;
                }
            }
            for (x0, column_weights) in &across {
                let sum: u64 = column_weights
                    .iter()
                    .zip(&row[*x0..])
                    .map(|(w, v)| *w as u64 * *v as u64)
                    .sum();
                out.push(((sum + (1 << 23)) >> 24).min(255) as u8);
            }
        }
        out
    }

    /// The part of a `out_w` x `out_h` reduction that `area` of the sheet affects.
    pub fn scaled_area(&self, out_w: usize, out_h: usize, area: PxRect) -> Option<PxRect> {
        let (fx, fy) = (out_w as f32 / self.width as f32, out_h as f32 / self.height as f32);
        PxRect {
            x0: (area.x0 as f32 * fx).floor() as i32 - 1,
            y0: (area.y0 as f32 * fy).floor() as i32 - 1,
            x1: (area.x1 as f32 * fx).ceil() as i32 + 1,
            y1: (area.y1 as f32 * fy).ceil() as i32 + 1,
        }
        .intersect(PxRect { x0: 0, y0: 0, x1: out_w as i32, y1: out_h as i32 })
    }
}

/// For each output pixel, the first input pixel it covers and the share of
/// each, out of 4096.
fn weights(input: usize, output: usize, range: std::ops::Range<usize>) -> Vec<(usize, Vec<u32>)> {
    let ratio = input as f64 / output as f64;
    range
        .map(|i| {
            let (start, end) = (i as f64 * ratio, (i + 1) as f64 * ratio);
            let first = (start.floor() as usize).min(input - 1);
            let last = (end.ceil() as usize).clamp(first + 1, input);
            let mut shares: Vec<u32> = (first..last)
                .map(|p| {
                    let covered = end.min((p + 1) as f64) - start.max(p as f64);
                    (covered.max(0.0) / ratio * 4096.0).round() as u32
                })
                .collect();
            // Shares must total exactly 4096 or bare paper would turn grey.
            let total: u32 = shares.iter().sum();
            let largest = (0..shares.len()).max_by_key(|&k| shares[k]).unwrap();
            shares[largest] = (shares[largest] + 4096).saturating_sub(total);
            (first, shares)
        })
        .collect()
}

/// A few characters on their own scrap of paper, to illustrate an effect.
pub fn sample(text: &str, font: usize, settings: &TypeSettings) -> Sheet {
    /// A machine whose flaws show clearly in the example words.
    const MACHINE: u32 = 12;
    const PITCH: i32 = 144;
    let count = text.chars().count() as i32;
    let (width, height) = (count * to_px(PITCH) as i32 + 12, 54);
    let mut sheet = Sheet { width, height, paper: vec![255; (width * height) as usize] };
    for (i, ch) in text.chars().enumerate() {
        // 24 twips are 5 px.
        let strike = Strike {
            ch,
            x: 29 + i as i32 * PITCH,
            y: 40 * 24 / 5,
            seed: 1 + i as u32,
            font,
            size: 12,
            pitch: PITCH,
        };
        if let Some(stamp) = stamp(&strike, settings, MACHINE) {
            sheet.press(&stamp, sheet.bounds());
        }
    }
    sheet
}

/// Colour of each `Sheet` pixel value on the given paper.
pub fn palette(paper: [u8; 3]) -> [[u8; 3]; 256] {
    std::array::from_fn(|v| {
        std::array::from_fn(|c| {
            ((paper[c] as usize * v + INK[c] as usize * (255 - v) + 127) / 255) as u8
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::doc::{Change, PageSetup};

    fn sample() -> Document {
        let mut doc = Document::with_seed(3);
        doc.set_setup(PageSetup { width: 4320, height: 2880, left: 360, right: 360, top: 360, bottom: 360, ..doc.setup });
        doc.type_text("Quickly, gj @ WMQ\nxxxxxxx");
        doc.nudge(-144 * 5, 0);
        doc.type_text("///");
        doc
    }

    #[test]
    fn typing_live_matches_rendering_from_scratch() {
        let mut doc = sample();
        let mut sheet = Sheet::render(&doc, 0);
        doc.take_changes();
        doc.type_text("Live");
        doc.nudge(-144 * 2, 0);
        doc.backspace();
        doc.nudge(0, -120);
        doc.type_text("Wg");
        doc.undo();
        doc.redo();
        for change in doc.take_changes() {
            // Repairs draw the document's final state, so stop applying
            // individual strikes that it already includes.
            match change {
                Change::Struck(_, s) | Change::Disturbed(_, s) => sheet.repair(&s, &doc, 0),
                Change::All => panic!("typing never redraws everything"),
            };
        }
        assert!(sheet == Sheet::render(&doc, 0));

        doc.take_changes();
        doc.type_text("ok");
        for change in doc.take_changes() {
            let Change::Struck(_, s) = change else { panic!() };
            sheet.strike(&s, &doc);
        }
        assert!(sheet == Sheet::render(&doc, 0));
    }

    #[test]
    fn reloaded_documents_look_identical() {
        let doc = sample();
        let back = Document::from_json(&doc.to_json()).unwrap().doc;
        assert!(Sheet::render(&doc, 0) == Sheet::render(&back, 0));
    }

    #[test]
    fn no_two_strikes_are_alike_but_effects_can_be_turned_off() {
        let mut doc = Document::with_seed(3);
        doc.type_text("ee");
        let ink = |doc: &Document, i: usize| {
            stamp(&doc.pages()[0][i], &doc.settings, doc.paper_seed).unwrap().ink
        };
        assert_ne!(ink(&doc, 0), ink(&doc, 1));
        doc.set_settings(TypeSettings::clean());
        // 144 twips is exactly 30 px, so clean strikes land identically.
        assert_eq!(ink(&doc, 0), ink(&doc, 1));
        assert!(*ink(&doc, 0).iter().max().unwrap() >= 250);
    }

    #[test]
    fn bare_paper_stays_bare_at_any_scale() {
        let doc = Document::with_seed(1);
        let sheet = Sheet::render(&doc, 0);
        for (w, h) in [(640, 828), (777, 1003), (3001, 3900)] {
            let all = PxRect { x0: 0, y0: 0, x1: w, y1: h };
            assert!(sheet.scaled(w as usize, h as usize, all).iter().all(|&v| v == 255));
        }
    }

    #[test]
    fn partial_reductions_match_whole_ones() {
        let sheet = Sheet::render(&sample(), 0);
        let (w, h) = (411, 274);
        let whole = sheet.scaled(w, h, PxRect { x0: 0, y0: 0, x1: 411, y1: 274 });
        let part = PxRect { x0: 40, y0: 50, x1: 200, y1: 90 };
        let mut pixels = sheet.scaled(w, h, part).into_iter();
        for y in part.y0..part.y1 {
            for x in part.x0..part.x1 {
                assert_eq!(pixels.next().unwrap(), whole[y as usize * w + x as usize]);
            }
        }
    }
}
