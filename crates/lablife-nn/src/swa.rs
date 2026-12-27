use crate::error::NnError;

/// Stochastic Weight Averaging (SWA) helper over equal-length `f32` parameter slices.
pub fn average_slices(slices: &[&[f32]]) -> Result<Vec<f32>, NnError> {
    let first = *slices.first().ok_or(NnError::EmptyAverage)?;
    let len = first.len();
    let inv = 1.0 / (slices.len() as f32);
    let mut out = vec![0.0f32; len];
    for &slice in slices {
        if slice.len() != len {
            return Err(NnError::DimensionMismatch {
                context: "SWA parameter slice".to_string(),
                expected: len.to_string(),
                found: slice.len().to_string(),
            });
        }
        for (dst, &src) in out.iter_mut().zip(slice.iter()) {
            *dst += src * inv;
        }
    }
    Ok(out)
}
