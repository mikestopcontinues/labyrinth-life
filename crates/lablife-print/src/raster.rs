//! Pure-Rust PNG encoder (`png` crate) and SVG-to-PNG print rasterizer.

use crate::error::{PrintError, PrintResult};
use std::path::Path;
use std::process::Command;

/// Encodes an RGBA8 buffer (`width * height * 4` bytes) into a compressed PNG byte vector.
pub fn encode_rgba_png(width: u32, height: u32, rgba: &[u8]) -> PrintResult<Vec<u8>> {
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| PrintError::Raster("image dimensions overflow".to_owned()))?;
    if rgba.len() != expected {
        return Err(PrintError::Raster(format!(
            "RGBA buffer length mismatch: expected {expected}, got {}",
            rgba.len()
        )));
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::High);
        let mut writer = encoder
            .write_header()
            .map_err(|e| PrintError::Raster(format!("PNG header error: {e}")))?;
        writer
            .write_image_data(rgba)
            .map_err(|e| PrintError::Raster(format!("PNG write error: {e}")))?;
    }
    Ok(out)
}

/// Rasterizes an SVG file to a `width x height` PNG byte buffer via `rsvg-convert` or `resvg`
/// on PATH (ensuring crisp 300-DPI Avenir typography with zero C-FFI build bloat).
pub fn rasterize_svg_file_to_png(svg_path: &Path, width: u32, height: u32) -> PrintResult<Vec<u8>> {
    if !svg_path.exists() {
        return Err(PrintError::Raster(format!(
            "SVG file does not exist: {}",
            svg_path.display()
        )));
    }

    // Prefer `rsvg-convert` when available
    if let Ok(output) = Command::new("rsvg-convert")
        .args([
            "-w",
            &width.to_string(),
            "-h",
            &height.to_string(),
            "-f",
            "png",
        ])
        .arg(svg_path)
        .output()
        && output.status.success()
        && !output.stdout.is_empty()
    {
        return Ok(output.stdout);
    }

    // Fallback to `resvg` CLI when installed
    let tmp_png = std::env::temp_dir().join(format!(
        "lablife-raster-{}-{}.png",
        std::process::id(),
        svg_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("card")
    ));
    if let Ok(status) = Command::new("resvg")
        .args(["-w", &width.to_string(), "-h", &height.to_string()])
        .arg(svg_path)
        .arg(&tmp_png)
        .status()
        && status.success()
        && let Ok(bytes) = std::fs::read(&tmp_png)
    {
        let _ = std::fs::remove_file(&tmp_png);
        return Ok(bytes);
    }

    Err(PrintError::Raster(
        "SVG-to-PNG rasterizer (`rsvg-convert` or `resvg`) not found on PATH; install `librsvg` or `resvg` to ship print PNGs".to_owned(),
    ))
}
