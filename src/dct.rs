fn fingerprint(data: &[u8], basis: &[[f32; 32]; 8]) -> anyhow::Result<u64> {
    let image = image::load_from_memory(data)?.into_luma8();
    let small = image::imageops::resize(&image, 32, 32, image::imageops::FilterType::Triangle);
    let mut coeff = [0f32; 64];
    for (y, row) in small.as_raw().chunks_exact(32).enumerate() {
        for (u, b) in basis.iter().enumerate() {
            let dot: f32 = row.iter().zip(b).map(|(&p, &f)| p as f32 * f).sum();
            for (v, c) in basis.iter().enumerate() {
                coeff[v * 8 + u] += dot * c[y];
            }
        }
    }
    let mut ac = coeff[1..].to_vec();
    ac.sort_unstable_by(f32::total_cmp);
    Ok(coeff[1..]
        .iter()
        .fold(0, |n, &c| (n << 1) | u64::from(c > ac[31])))
}
