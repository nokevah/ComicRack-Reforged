//! Compare central artwork using signed gradients. Scores are similarities, not probabilities.
pub struct Edges(Vec<[f32; 2]>);
impl Edges {
    pub fn decode(bytes: &[u8]) -> anyhow::Result<Self> {
        let im = image::load_from_memory(bytes)?.into_rgb8();
        let (w, h) = (im.width() as usize, im.height() as usize);
        anyhow::ensure!(w >= 64 && h >= 96, "Cover too small");
        let mut lum = vec![0f32; 6144];
        let mut count = vec![0u32; 6144];
        for (i, p) in im.pixels().enumerate() {
            let j = (i / w * 96 / h) * 64 + (i % w) * 64 / w;
            lum[j] += 0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32;
            count[j] += 1;
        }
        for (l, n) in lum.iter_mut().zip(count) {
            *l /= n as f32
        }
        Ok(Self(
            (0..6144usize)
                .map(|i| {
                    let x = i % 64;
                    let y = i / 64;
                    let diff = |p: usize, max: usize, stride: usize| {
                        if p == 0 {
                            lum[i + stride] - lum[i]
                        } else if p == max {
                            lum[i] - lum[i - stride]
                        } else {
                            (lum[i + stride] - lum[i - stride]) * 0.5
                        }
                    };
                    [diff(x, 63, 1), diff(y, 95, 64)]
                })
                .collect(),
        ))
    }
    pub fn score(&self, remote: &Self) -> f32 {
        let mut best = 0f32;
        let mut grid = vec![[0f32; 2]; 60 * 92];
        for scale in (86..=116).step_by(2) {
            for (i, g) in grid.iter_mut().enumerate() {
                let sample = |p: usize, mid: f32| {
                    ((p as f32 - mid) * scale as f32 * 0.01 + mid + 2.)
                        .clamp(0., 2. * mid + 4. - 0.001)
                };
                let x = sample(i % 60, 29.5);
                let y = sample(i / 60, 45.5);
                let j = y as usize * 64 + x as usize;
                let (u, v) = (x.fract(), y.fract());
                for k in 0..2 {
                    let row = |a: usize| remote.0[a][k] * (1. - u) + remote.0[a + 1][k] * u;
                    g[k] = row(j) * (1. - v) + row(j + 64) * v;
                }
            }
            for dy in 0..13 {
                for dx in 0..13 {
                    let mut sum = 0.;
                    for t in 0..15 {
                        let (mut aa, mut bb, mut ab) = (0f32, 0f32, 0f32);
                        for y in 0..16 {
                            let r = t / 3 * 16 + y;
                            let a = (r + 8) * 64 + t % 3 * 16 + 8;
                            let b = (r + dy) * 60 + t % 3 * 16 + dx;
                            for (p, q) in self.0[a..a + 16].iter().zip(&grid[b..b + 16]) {
                                aa += p[0] * p[0] + p[1] * p[1];
                                bb += q[0] * q[0] + q[1] * q[1];
                                ab += p[0] * q[0] + p[1] * q[1];
                            }
                        }
                        sum += ab / (aa.max(900.) * bb.max(900.)).sqrt();
                    }
                    best = best.max(sum / 15.);
                }
            }
        }
        best.min(1.)
    }
}
// Thresholds are provisional. Keep metadata gates independent of user tolerance.
pub fn limits(level: u64) -> (f64, u64, f64) {
    match level {
        0 => (0.86, 8, 0.20),
        2 => (0.55, 20, 0.10),
        _ => (0.65, 16, 0.15),
    }
}
