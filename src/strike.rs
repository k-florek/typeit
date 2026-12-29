//! One key strike, simulated: a worn metal slug drives an inked cloth ribbon
//! into fibrous paper.
//!
//! Flaws belong to whatever causes them. A slug's wear and position depend
//! only on the key and the machine, so every "e" in a document shares them.
//! The ribbon's ink varies along the line. The paper's fibres stay where they
//! are on the sheet. Only the typist's touch varies from strike to strike.
use crate::doc::{Strike, TypeSettings};
use crate::fonts;
use crate::noise::{fbm, hash, smoothstep, unit, value};
use crate::render::{PxRect, to_px};
use ab_glyph::{Font, OutlineCurve, Point, point};
use ab_glyph_rasterizer::Rasterizer;
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

/// The ink one strike leaves: 0 none, 255 solid.
pub struct Stamp {
    pub rect: PxRect,
    pub ink: Vec<u8>,
}

/// Makes the paper and ribbon ahead of time, so the first key does not lag.
pub fn prepare() {
    Textures::get();
}

/// Where a strike can leave ink, without rendering it.
pub fn stamp_rect(strike: &Strike) -> PxRect {
    let em = to_px(strike.size * 20);
    let (x, y) = (to_px(strike.x), to_px(strike.y));
    let pad = em * 0.3 + 4.0;
    PxRect {
        x0: (x - pad).floor() as i32,
        y0: (y - em * 1.05 - pad).floor() as i32,
        x1: (x + to_px(strike.pitch) + pad).ceil() as i32,
        y1: (y + em * 0.35 + pad).ceil() as i32,
    }
}

pub fn stamp(strike: &Strike, set: &TypeSettings, machine: u32) -> Option<Stamp> {
    let slug = slug(strike)?;
    let cap = to_px(strike.size * 20) * 0.7;
    let textures = Textures::get();

    // This strike's own luck, and the traits of its key. Upper and lower case
    // sit on one typebar, so they share a position but not their wear.
    let luck = |which| unit(which, 0x7e57, strike.seed) * 2.0 - 1.0;
    // Named rather than numbered, so adding a typeface changes no document.
    let face = fonts::get(strike.font).name.bytes().fold(0, |h, b| hash(h as i32, b as i32, 0xface));
    let key_seed = hash(strike.ch as i32, face as i32, machine);
    let bar = strike.ch.to_lowercase().next().unwrap_or(strike.ch);
    let bar_seed = hash(bar as i32, 0x6ba7, machine);
    let key = |which| unit(which, 0x3e9, key_seed);
    let typebar = |which| unit(which, 0x1c5, bar_seed) * 2.0 - 1.0;

    // Misalignment.
    let dx = cap * (set.alignment * 0.05 * typebar(1) + set.wobble * 0.045 * luck(1));
    let dy = cap * (set.alignment * 0.075 * typebar(2) + set.wobble * 0.045 * luck(2));
    let turn = set.alignment * 2.2 * typebar(3) + set.wobble * 1.3 * luck(3);
    let (sin, cos) = turn.to_radians().sin_cos();
    let center = (
        to_px(strike.x) + to_px(strike.pitch) / 2.0 + dx,
        to_px(strike.y) - cap / 2.0 + dy,
    );

    // Pressure: some fingers are weaker than others, and no two blows match.
    // 1 is a sound, ordinary strike.
    let touch = set.unevenness * (0.24 * typebar(4) + 0.34 * luck(4));
    let pressure = (0.5 + set.pressure + touch).clamp(0.3, 1.9);
    let spread = (pressure - 1.0) * cap * 0.028;

    // Ribbon: ink runs low and recovers slowly along the line.
    let along = to_px(strike.x) / (cap * 5.0);
    let low = smoothstep(0.3, 0.85, value(along, 0.5, hash(strike.y, 0x41b, machine)));
    let inked = 1.0 - 0.55 * set.dryness - 0.45 * set.fading * low;
    // A fresh stretch of ribbon for every strike, never quite straight.
    let ribbon_at = (unit(8, 1, strike.seed) * 900.0, unit(9, 1, strike.seed) * 900.0);
    let (ribbon_sin, ribbon_cos) = (0.06 + 0.05 * luck(5)).sin_cos();
    let paper_at = ((machine % 509) as f32, (machine / 509 % 509) as f32);

    // Key wear: how much of the slug's face is still level.
    let wear = Wear::new(&slug, set.wear, key_seed);
    let clog = set.clog * smoothstep(0.35, 0.95, key(20)) * cap * 0.13;

    let reach = slug.reach + 3.0;
    let rect = PxRect {
        x0: (center.0 + slug.min.0 - reach).floor() as i32,
        y0: (center.1 + slug.min.1 - reach).floor() as i32,
        x1: (center.0 + slug.max.0 + reach).ceil() as i32,
        y1: (center.1 + slug.max.1 + reach).ceil() as i32,
    }
    // Redrawing part of a sheet relies on this bound.
    .intersect(stamp_rect(strike))?;

    let mut ink = Vec::with_capacity(((rect.x1 - rect.x0) * (rect.y1 - rect.y0)) as usize);
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let mut total = 0.0;
            for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                let (page_x, page_y) = (x as f32 + sx, y as f32 + sy);
                let (rx, ry) = (page_x - center.0, page_y - center.1);
                // Position on the slug.
                let (u, v) = (rx * cos + ry * sin, ry * cos - rx * sin);
                let (depth, enclosed) = slug.sample(u, v);
                if depth < -(4.0 + clog) {
                    continue;
                }
                let paper = textures.paper(page_x + paper_at.0, page_y + paper_at.1);

                // Harder strikes squeeze ink outwards; packed lint prints
                // inside closed loops; ink creeps along fibres.
                let mut inside = depth + spread + set.bleed * 1.5 * (0.62 - paper);
                if enclosed && clog > 0.0 {
                    inside += clog;
                }
                if inside < -3.0 {
                    continue;
                }
                let body = smoothstep(-0.55, 0.55, inside);
                // Pressure, and so ink, concentrates at the slug's edges.
                let rim = (-(inside - 0.7).powi(2) / 1.3).exp();

                let threads = if set.weave > 0.0 {
                    let (a, b) = (
                        page_x * ribbon_cos - page_y * ribbon_sin + ribbon_at.0,
                        page_x * ribbon_sin + page_y * ribbon_cos + ribbon_at.1,
                    );
                    textures.weave(a, b)
                } else {
                    0.0
                };

                // The slug prints wherever it presses the ribbon hard enough
                // to reach the bottom of the threads and the paper's surface.
                let push = pressure * wear.level(u, v) + 0.18 * rim - 0.3 * (1.0 - inked);
                let gap = 0.12 + 0.85 * set.tooth * paper + 0.4 * set.weave * threads;
                let contact = smoothstep(-0.05, 0.3, push - gap);
                let load = 1.0 - (1.0 - inked) * 0.65
                    - set.weave * threads * (0.12 + 0.55 * (1.0 - inked))
                    - set.tooth * paper * 0.15
                    - set.bleed * 0.16 * (1.0 - rim) * body;
                let solid = body * contact * load.clamp(0.0, 1.0);

                // A faint stain where thin ink wicks past the edge.
                let stain = set.bleed * 0.3 * contact * smoothstep(-2.8, 0.2, inside) * (1.1 - paper);
                total += solid.max(stain * inked);
            }
            ink.push((total / 4.0 * 255.0 + 0.5).min(255.0) as u8);
        }
    }
    Some(Stamp { rect, ink })
}

/// The relief left on one key after years of use.
struct Wear {
    amount: f32,
    seed: u32,
    /// Broken or flattened spots: position, radius and depth.
    chips: Vec<(f32, f32, f32, f32)>,
    /// The slug sits off its feet, so one side strikes harder.
    lean: (f32, f32),
    scale: f32,
}

impl Wear {
    fn new(slug: &Slug, amount: f32, seed: u32) -> Self {
        let r = |which| unit(which, 0x3e9, seed);
        let size = (slug.max.0 - slug.min.0, slug.max.1 - slug.min.1);
        let scale = size.0.max(size.1).max(1.0);
        // Most keys are a little worn and a few are badly damaged.
        let severity = amount * (0.35 + 0.65 * r(1).powi(2));
        let mut chips = Vec::new();
        if amount > 0.0 {
            let wanted = 1 + (r(2) * 3.0) as usize;
            for attempt in 0..24 {
                let x = slug.min.0 + size.0 * r(30 + attempt * 2);
                let y = slug.min.1 + size.1 * r(31 + attempt * 2);
                // Damage happens at edges, where metal is thin.
                if chips.len() < wanted && (-0.5..1.2).contains(&slug.sample(x, y).0) {
                    let radius = scale * (0.05 + 0.08 * r(90 + attempt));
                    chips.push((x, y, radius, severity * (0.8 + r(120 + attempt))));
                }
            }
        }
        let angle = r(3) * std::f32::consts::TAU;
        let lean = severity * 0.75 * r(4) / (scale * 0.5);
        Self {
            amount: severity,
            seed,
            chips,
            lean: (angle.cos() * lean, angle.sin() * lean),
            scale,
        }
    }

    /// 1 where the face is sound, less where it no longer reaches the ribbon.
    fn level(&self, u: f32, v: f32) -> f32 {
        if self.amount <= 0.0 {
            return 1.0;
        }
        let frequency = 3.0 / self.scale;
        let hollow = fbm(u * frequency + 7.0, v * frequency + 7.0, 2, self.seed);
        let mut level = 1.0 - self.amount * 0.6 * smoothstep(0.0, 0.7, hollow);
        level -= (u * self.lean.0 + v * self.lean.1).max(0.0);
        for &(x, y, radius, depth) in &self.chips {
            let distance = ((u - x).powi(2) + (v - y).powi(2)).sqrt();
            level -= depth * (1.0 - smoothstep(radius * 0.6, radius * 1.15, distance));
        }
        level
    }
}

/// Samples per page pixel in a stored slug, and while measuring it.
const STORED: usize = 2;
const MEASURED: usize = 4;

/// The shape on the end of a typebar, as distances in page pixels from its
/// outline: positive in the metal, negative outside.
struct Slug {
    width: usize,
    height: usize,
    depth: Vec<f32>,
    /// Inside a closed loop, where lint packs in.
    enclosed: Vec<bool>,
    /// Page pixels from the middle of the capital height, midway across the
    /// character's space, to the first sample.
    origin: (f32, f32),
    min: (f32, f32),
    max: (f32, f32),
    /// Room for the furthest spread and shift.
    reach: f32,
}

type SlugKey = (usize, char, i32, i32);

fn slug(strike: &Strike) -> Option<Arc<Slug>> {
    static SLUGS: OnceLock<Mutex<HashMap<SlugKey, Option<Arc<Slug>>>>> = OnceLock::new();
    let slugs = SLUGS.get_or_init(Default::default);
    let key = (strike.font, strike.ch, strike.size, strike.pitch);
    if let Some(found) = slugs.lock().expect("measuring does not panic").get(&key) {
        return found.clone();
    }
    let made = Slug::cut(strike).map(Arc::new);
    let mut slugs = slugs.lock().expect("measuring does not panic");
    // Plenty for a few sizes of a whole keyboard.
    if slugs.len() > 600 {
        slugs.clear();
    }
    slugs.insert(key, made.clone());
    made
}

impl Slug {
    fn cut(strike: &Strike) -> Option<Self> {
        let font = &fonts::get(strike.font).font;
        let glyph = font.glyph_id(strike.ch);
        let outline = font.outline(glyph)?;
        let em = to_px(strike.size * 20);
        let scale = em / font.units_per_em().unwrap_or(1000.0);
        let cap = em * 0.7;

        // Slugs are all one width: wide letters are narrowed to fit theirs.
        let advance = font.h_advance_unscaled(glyph) * scale;
        let narrow = (to_px(strike.pitch) * 1.04 / advance.max(1.0)).min(1.0);
        let place = |p: Point| {
            point(p.x * scale * narrow - advance * narrow / 2.0, cap / 2.0 - p.y * scale)
        };

        let (mut min, mut max) = ((f32::MAX, f32::MAX), (f32::MIN, f32::MIN));
        for curve in &outline.curves {
            let points = match *curve {
                OutlineCurve::Line(a, b) => vec![a, b],
                OutlineCurve::Quad(a, b, c) => vec![a, b, c],
                OutlineCurve::Cubic(a, b, c, d) => vec![a, b, c, d],
            };
            for p in points.into_iter().map(place) {
                min = (min.0.min(p.x), min.1.min(p.y));
                max = (max.0.max(p.x), max.1.max(p.y));
            }
        }
        if min.0 > max.0 {
            return None;
        }

        let reach = cap * 0.13 + 4.0;
        let origin = ((min.0 - reach).floor(), (min.1 - reach).floor());
        let width = (max.0 + reach - origin.0).ceil() as usize;
        let height = (max.1 + reach - origin.1).ceil() as usize;
        let (w, h) = (width * MEASURED, height * MEASURED);
        let fine = |p: Point| {
            let p = place(p);
            point((p.x - origin.0) * MEASURED as f32, (p.y - origin.1) * MEASURED as f32)
        };
        let mut raster = Rasterizer::new(w, h);
        for curve in &outline.curves {
            match *curve {
                OutlineCurve::Line(a, b) => raster.draw_line(fine(a), fine(b)),
                OutlineCurve::Quad(a, b, c) => raster.draw_quad(fine(a), fine(b), fine(c)),
                OutlineCurve::Cubic(a, b, c, d) => {
                    raster.draw_cubic(fine(a), fine(b), fine(c), fine(d));
                }
            }
        }
        let mut metal = vec![false; w * h];
        raster.for_each_pixel(|i, coverage| metal[i] = coverage >= 0.5);

        let to_metal = distances(&metal, true, w, h);
        let to_air = distances(&metal, false, w, h);
        let open = reachable(&metal, w, h);

        // Average each block of fine samples into one stored sample.
        let step = MEASURED / STORED;
        let (width, height) = (width * STORED, height * STORED);
        let mut depth = Vec::with_capacity(width * height);
        let mut enclosed = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                let (mut sum, mut closed) = (0.0, false);
                for i in (0..step * step).map(|k| (y * step + k / step) * w + x * step + k % step) {
                    // Each side is measured to pixel centres, half a pixel
                    // past the outline.
                    sum += if metal[i] { to_air[i] - 0.5 } else { 0.5 - to_metal[i] };
                    closed |= !metal[i] && !open[i];
                }
                depth.push(sum / (step * step * MEASURED) as f32);
                enclosed.push(closed);
            }
        }
        Some(Self { width, height, depth, enclosed, origin, min, max, reach: cap * 0.02 })
    }

    /// Depth into the metal at a point, and whether it is in a closed loop.
    fn sample(&self, u: f32, v: f32) -> (f32, bool) {
        let x = (u - self.origin.0) * STORED as f32 - 0.5;
        let y = (v - self.origin.1) * STORED as f32 - 0.5;
        if x < 0.0 || y < 0.0 || x >= (self.width - 1) as f32 || y >= (self.height - 1) as f32 {
            return (-100.0, false);
        }
        let (fx, fy) = (x.fract(), y.fract());
        let i = y as usize * self.width + x as usize;
        let d = &self.depth;
        let top = d[i] * (1.0 - fx) + d[i + 1] * fx;
        let bottom = d[i + self.width] * (1.0 - fx) + d[i + self.width + 1] * fx;
        (top * (1.0 - fy) + bottom * fy, self.enclosed[i])
    }
}

/// Exact distance from each sample to the nearest one equal to `target`
/// (Felzenszwalb and Huttenlocher's transform, by columns then rows).
fn distances(field: &[bool], target: bool, w: usize, h: usize) -> Vec<f32> {
    const FAR: f32 = 1e8;
    let mut squared: Vec<f32> =
        field.iter().map(|&v| if v == target { 0.0 } else { FAR }).collect();
    let longest = w.max(h);
    let (mut line, mut hull, mut bounds) =
        (vec![0.0; longest], vec![0usize; longest], vec![0.0f32; longest + 1]);
    let mut pass = |start: usize, stride: usize, n: usize| {
        for (i, v) in line[..n].iter_mut().enumerate() {
            *v = squared[start + i * stride];
        }
        let meet = |q: usize, p: usize, line: &[f32]| {
            let (qf, pf) = (q as f32, p as f32);
            ((line[q] + qf * qf) - (line[p] + pf * pf)) / (2.0 * (qf - pf))
        };
        let mut k = 0;
        hull[0] = 0;
        (bounds[0], bounds[1]) = (f32::MIN, f32::MAX);
        for q in 1..n {
            let mut s = meet(q, hull[k], &line);
            while k > 0 && s <= bounds[k] {
                k -= 1;
                s = meet(q, hull[k], &line);
            }
            k += 1;
            hull[k] = q;
            (bounds[k], bounds[k + 1]) = (s, f32::MAX);
        }
        k = 0;
        for q in 0..n {
            while bounds[k + 1] < q as f32 {
                k += 1;
            }
            let gap = q as f32 - hull[k] as f32;
            squared[start + q * stride] = gap * gap + line[hull[k]];
        }
    };
    (0..w).for_each(|x| pass(x, w, h));
    (0..h).for_each(|y| pass(y * w, 1, w));
    squared.into_iter().map(f32::sqrt).collect()
}

/// Which empty samples connect to the outside.
fn reachable(metal: &[bool], w: usize, h: usize) -> Vec<bool> {
    let mut open = vec![false; w * h];
    // The margin around a slug is always empty, so one corner reaches it all.
    let mut queue = vec![0usize];
    open[0] = true;
    while let Some(i) = queue.pop() {
        let (x, y) = (i % w, i / w);
        let mut visit = |j: usize| {
            if !metal[j] && !open[j] {
                open[j] = true;
                queue.push(j);
            }
        };
        if x > 0 {
            visit(i - 1);
        }
        if x + 1 < w {
            visit(i + 1);
        }
        if y > 0 {
            visit(i - w);
        }
        if y + 1 < h {
            visit(i + w);
        }
    }
    open
}

/// Side of the repeating texture tiles, in samples at `STORED` per page pixel.
const TILE: usize = 1024;

/// Paper and cloth, made once. Repeats every 512 page pixels, which never
/// shows because only the letters reveal them.
struct Textures {
    /// How far the surface lies below the highest fibres, 0 to 1.
    paper: Vec<f32>,
    /// How far the cloth lies below the highest threads, 0 to 1.
    weave: Vec<f32>,
}

impl Textures {
    fn get() -> &'static Self {
        static TEXTURES: OnceLock<Textures> = OnceLock::new();
        TEXTURES.get_or_init(|| Self { paper: paper(), weave: weave() })
    }

    fn at(tile: &[f32], x: f32, y: f32) -> f32 {
        let wrap = |v: f32| ((v * STORED as f32).floor() as i64).rem_euclid(TILE as i64) as usize;
        tile[wrap(y) * TILE + wrap(x)]
    }

    fn paper(&self, x: f32, y: f32) -> f32 {
        Self::at(&self.paper, x, y)
    }

    fn weave(&self, x: f32, y: f32) -> f32 {
        Self::at(&self.weave, x, y)
    }
}

/// Lays thousands of fibres over a cloudy base and levels the result so that
/// every depth is equally common.
fn paper() -> Vec<f32> {
    let n = TILE as i32;
    let mut height = vec![0.0f32; TILE * TILE];
    for y in 0..n {
        for x in 0..n {
            // Value noise on a lattice that wraps with the tile.
            let mut cloud = 0.0;
            for (cell, weight) in [(16, 0.9), (4, 0.55), (2, 0.35)] {
                let (cx, cy, cells) = (x / cell, y / cell, n / cell);
                let fx = smoothstep(0.0, 1.0, (x % cell) as f32 / cell as f32);
                let fy = smoothstep(0.0, 1.0, (y % cell) as f32 / cell as f32);
                let at = |i: i32, j: i32| unit((cx + i) % cells, (cy + j) % cells, cell as u32);
                let top = at(0, 0) * (1.0 - fx) + at(1, 0) * fx;
                let bottom = at(0, 1) * (1.0 - fx) + at(1, 1) * fx;
                cloud += weight * (top * (1.0 - fy) + bottom * fy);
            }
            height[(y * n + x) as usize] = cloud;
        }
    }
    for fibre in 0..9000 {
        let r = |which| unit(fibre, which, 0xf1b7e);
        let (mut x, mut y) = (r(0) * n as f32, r(1) * n as f32);
        let mut heading = r(2) * std::f32::consts::TAU;
        let bend = (r(3) - 0.5) * 0.09;
        let lift = 0.25 + 0.5 * r(4);
        for _ in 0..(18.0 + 60.0 * r(5)) as usize {
            let (px, py) = ((x as i32).rem_euclid(n), (y as i32).rem_euclid(n));
            for (ox, oy, share) in [(0, 0, 0.5), (1, 0, 0.25), (0, 1, 0.25)] {
                let i = ((py + oy) % n * n + (px + ox) % n) as usize;
                height[i] += lift * share;
            }
            heading += bend;
            x += heading.cos();
            y += heading.sin();
        }
    }
    let mut order: Vec<u32> = (0..height.len() as u32).collect();
    order.sort_unstable_by(|&a, &b| height[b as usize].total_cmp(&height[a as usize]).then(a.cmp(&b)));
    let mut depth = vec![0.0; height.len()];
    for (rank, &i) in order.iter().enumerate() {
        depth[i as usize] = rank as f32 / height.len() as f32;
    }
    depth
}

/// Plain-woven cloth: each thread passes over one crossing and under the next.
fn weave() -> Vec<f32> {
    /// 3.2 page pixels, or about 94 threads to the inch.
    const THREADS: i32 = 160;
    let pitch = TILE as f32 / THREADS as f32;
    let mut depth = Vec::with_capacity(TILE * TILE);
    for y in 0..TILE {
        for x in 0..TILE {
            let (a, b) = (x as f32 / pitch, y as f32 / pitch);
            let (i, j) = (a as i32 % THREADS, b as i32 % THREADS);
            // Height across the thread, and along it as it rises and dives.
            let ridge = |v: f32| (v.fract() * std::f32::consts::PI).sin();
            let (across, along) = (ridge(a), ridge(b));
            let warp_on_top = (i + j) % 2 == 0;
            let top = if warp_on_top { across * (0.45 + 0.55 * along) } else { along * (0.45 + 0.55 * across) };
            // No two threads are spun equally thick.
            let thick = if warp_on_top { unit(i, 0, 77) } else { unit(j, 1, 77) };
            depth.push((1.0 - top * (0.65 + 0.35 * thick)).clamp(0.0, 1.0));
        }
    }
    depth
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strike(ch: char, seed: u32) -> Strike {
        Strike { ch, x: 1440, y: 1680, seed, font: 0, size: 12, pitch: 144 }
    }

    fn total(ch: char, seed: u32, set: &TypeSettings) -> u32 {
        stamp(&strike(ch, seed), set, 5).unwrap().ink.iter().map(|&v| v as u32).sum()
    }

    #[test]
    fn distance_is_positive_in_metal_and_counters_are_found() {
        let slug = slug(&strike('o', 1)).unwrap();
        let middle = ((slug.min.0 + slug.max.0) / 2.0, (slug.min.1 + slug.max.1) / 2.0);
        let (depth, enclosed) = slug.sample(middle.0, middle.1);
        assert!(depth < -3.0 && enclosed);
        let deepest = slug.depth.iter().cloned().fold(f32::MIN, f32::max);
        assert!((1.0..5.0).contains(&deepest), "{deepest}");
        let mut outside = slug.sample(slug.min.0 - 2.0, middle.1);
        assert!(!outside.1);
        outside = slug.sample(-1000.0, 0.0);
        assert!(outside.0 < -50.0);
    }

    #[test]
    fn a_keys_flaws_repeat_in_every_strike() {
        let set = TypeSettings { wear: 1.0, clog: 1.0, alignment: 1.0, ..TypeSettings::clean() };
        let ink = |ch, seed| stamp(&strike(ch, seed), &set, 5).unwrap().ink;
        assert_eq!(ink('e', 1), ink('e', 2));
        assert_ne!(ink('e', 1), stamp(&strike('e', 1), &TypeSettings::clean(), 5).unwrap().ink);
        assert_ne!(ink('e', 1), stamp(&strike('e', 1), &set, 6).unwrap().ink);
    }

    #[test]
    fn harder_strikes_print_fatter() {
        let at = |pressure| total('e', 1, &TypeSettings { pressure, ..TypeSettings::clean() });
        assert!(at(0.0) < at(0.5) && at(0.5) < at(1.0));
    }

    #[test]
    fn dry_ribbon_prints_lighter() {
        let at = |dryness| total('e', 1, &TypeSettings { dryness, ..TypeSettings::clean() });
        assert!(at(1.0) < at(0.5) && at(0.5) < at(0.0));
    }
}
