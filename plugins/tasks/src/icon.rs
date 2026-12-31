//! The bar icon: two ticks and a circle with lines beside them, white and thin like WinRust's own icons.

type P = (f32, f32);

/// Strokes on a 20 x 20 grid.
const LINES: [(P, P); 7] = [
    ((2.5, 5.0), (4.2, 6.7)), ((4.2, 6.7), (7.4, 3.3)), ((10.0, 5.0), (17.5, 5.0)),
    ((2.5, 11.0), (4.2, 12.7)), ((4.2, 12.7), (7.4, 9.3)), ((10.0, 11.0), (17.5, 11.0)),
    ((10.0, 16.5), (17.5, 16.5)),
];
const CIRCLE: (P, f32) = ((4.9, 16.5), 1.7);
const HALF: f32 = 0.7;

fn to_line(p: P, a: P, b: P) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let t = (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

/// `size` x `size` white pixels with the shape as alpha.
pub fn rgba(size: u32) -> Vec<u8> {
    let k = 20.0 / size as f32;
    (0..size * size)
        .flat_map(|i| {
            let p = (((i % size) as f32 + 0.5) * k, ((i / size) as f32 + 0.5) * k);
            let ring = ((p.0 - CIRCLE.0.0).hypot(p.1 - CIRCLE.0.1) - CIRCLE.1).abs();
            let d = LINES.iter().map(|&(a, b)| to_line(p, a, b)).fold(ring, f32::min);
            let alpha = ((HALF - d) / k + 0.5).clamp(0.0, 1.0);
            [245, 245, 247, (alpha * 255.0) as u8]
        })
        .collect()
}
