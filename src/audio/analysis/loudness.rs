pub fn mean_square(samples: impl ExactSizeIterator<Item = f32>) -> f32 {
    let count = samples.len() as f32;
    samples.map(|sample| sample * sample).sum::<f32>() / count
}
