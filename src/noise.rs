//! Seeded 2D noise. Saved documents store only seeds, so changing any function
//! here changes how existing documents look: bump `doc::EFFECTS_VERSION` if so.

/// Scrambles a lattice point and seed into 32 well-mixed bits.
pub fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77).rotate_left(13)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Uniform value in 0..=1.
pub fn unit(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 / 16_777_215.0
}

pub fn smoothstep(lo: f32, hi: f32, v: f32) -> f32 {
    let t = ((v - lo) / (hi - lo).max(1e-6)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

/// Perlin gradient noise, roughly -1..1.
pub fn perlin(x: f32, y: f32, seed: u32) -> f32 {
    const D: f32 = std::f32::consts::FRAC_1_SQRT_2;
    const GRADIENTS: [(f32, f32); 8] =
        [(1.0, 0.0), (D, D), (0.0, 1.0), (-D, D), (-1.0, 0.0), (-D, -D), (0.0, -1.0), (D, -D)];
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (ix, iy) = (x0 as i32, y0 as i32);
    let corner = |cx: i32, cy: i32| {
        let g = GRADIENTS[(hash(ix + cx, iy + cy, seed) & 7) as usize];
        g.0 * (fx - cx as f32) + g.1 * (fy - cy as f32)
    };
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (fade(fx), fade(fy));
    let top = lerp(corner(0, 0), corner(1, 0), u);
    let bottom = lerp(corner(0, 1), corner(1, 1), u);
    lerp(top, bottom, v) * 1.4
}

/// Fractal sum of Perlin octaves, roughly -1..1.
pub fn fbm(x: f32, y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amplitude, mut total, mut frequency) = (0.0, 1.0, 0.0, 1.0);
    for octave in 0..octaves {
        sum += amplitude * perlin(x * frequency, y * frequency, seed.wrapping_add(octave * 101));
        total += amplitude;
        amplitude *= 0.5;
        frequency *= 2.0;
    }
    sum / total
}

/// Smoothly interpolated random values, 0..1.
pub fn value(x: f32, y: f32, seed: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (ix, iy) = (x0 as i32, y0 as i32);
    let (u, v) = (smoothstep(0.0, 1.0, x - x0), smoothstep(0.0, 1.0, y - y0));
    lerp(
        lerp(unit(ix, iy, seed), unit(ix + 1, iy, seed), u),
        lerp(unit(ix, iy + 1, seed), unit(ix + 1, iy + 1, seed), u),
        v,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_is_repeatable_and_in_range() {
        for i in 0..5000 {
            let (x, y) = (i as f32 * 0.37 - 300.0, i as f32 * 0.11 - 90.0);
            assert_eq!(perlin(x, y, 7), perlin(x, y, 7));
            assert!(fbm(x, y, 3, 1).abs() <= 1.05);
            assert!((0.0..=1.0).contains(&value(x, y, 2)));
        }
        assert_ne!(perlin(0.4, 0.3, 1), perlin(0.4, 0.3, 2));
    }
}
