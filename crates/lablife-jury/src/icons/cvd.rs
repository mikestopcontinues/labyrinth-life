//! Pure Machado 2009 color-vision-deficiency (CVD) & CIEDE2000 diagnostic engine
//! computed directly from live `lablife_core::canonical_theme_catalog()` OKLCH colors.
//!
//! Reports **both** mild anomalous trichromacy (`severity = 0.5`, ~4.5% general population)
//! and severe full dichromacy (`severity = 1.0`, ~1.8% general population), alongside
//! normal vision (`severity = 0.0`, ~93.5%), with zero hardcoded pair lists.
//!
//! Uses the exact published **Machado, Oliveira, & Fernandes (IEEE TVCG 2009, UFRGS Table 1)**
//! linear-sRGB matrices for both `severity = 0.5` and `severity = 1.0` (never linear endpoint
//! blending, which is inaccurate because spectral cone-peak shifts are nonlinear in severity).
//! All cards triple-code every power (color + `WCAG >= 11:1` icon + power name), so color-only
//! `ΔE2000 < 6` pairs are informational friction indicators — never standalone mutation gates.

use lablife_core::canonical_theme_catalog;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Reference severity for mild/moderate anomalous trichromacy.
pub const MILD_CVD_SEVERITY: f64 = 0.5;
/// Reference severity for full dichromacy.
pub const SEVERE_CVD_SEVERITY: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CvdMode {
    Normal,
    DeuteranomalyMild,
    ProtanomalyMild,
    DeuteranopiaSevere,
    ProtanopiaSevere,
    TritanopiaSevere,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CvdPairDelta {
    pub power_a: String,
    pub power_b: String,
    pub delta_e_2000: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CvdModeReport {
    pub mode: CvdMode,
    pub severity: f64,
    pub approx_general_population_pct: f64,
    pub min_delta_e_2000: f64,
    pub pairs_under_10_count: usize,
    pub pairs_under_6_count: usize,
    pub pairs_under_6: Vec<CvdPairDelta>,
    pub worst_pairs: Vec<CvdPairDelta>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CanonicalCvdDiagnostics {
    pub modes: Vec<CvdModeReport>,
    pub mild_red_green_pairs_under_6: BTreeSet<(String, String)>,
    pub severe_red_green_pairs_under_6: BTreeSet<(String, String)>,
    pub srgb_gamut_outliers: Vec<String>,
}

const MACHADO_DEUTERANOMALY_05: [f64; 9] = [
    0.547_494, 0.607_765, -0.155_259, 0.181_692, 0.781_742, 0.036_566, -0.010_410, 0.027_275,
    0.983_136,
];
const MACHADO_PROTANOMALY_05: [f64; 9] = [
    0.458_064, 0.679_578, -0.137_642, 0.092_785, 0.846_313, 0.060_902, -0.007_494, -0.016_807,
    1.024_301,
];
const MACHADO_DEUTERANOPIA: [f64; 9] = [
    0.367_322, 0.860_646, -0.227_968, 0.280_085, 0.672_501, 0.047_413, -0.011_820, 0.042_940,
    0.968_881,
];
const MACHADO_PROTANOPIA: [f64; 9] = [
    0.152_286, 1.052_583, -0.204_868, 0.114_503, 0.786_281, 0.099_216, -0.003_882, -0.048_116,
    1.051_998,
];
const MACHADO_TRITANOPIA: [f64; 9] = [
    1.255_528, -0.076_749, -0.178_779, -0.078_411, 0.930_809, 0.147_602, 0.004_733, 0.691_367,
    0.303_900,
];
const IDENTITY_3X3: [f64; 9] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];

fn round4(x: f64) -> f64 {
    (x * 10_000.0).round() / 10_000.0
}

/// Converts OKLCH `[L, C, h_deg]` to unclamped linear sRGB (`[r, g, b]`).
#[must_use]
pub fn oklch_to_linear_srgb(oklch: [f64; 3]) -> [f64; 3] {
    let [lightness, chroma, hue_deg] = oklch;
    let (sin_h, cos_h) = hue_deg.to_radians().sin_cos();
    let a = chroma * cos_h;
    let b = chroma * sin_h;

    let l_ = lightness + 0.396_337_777_4 * a + 0.215_803_757_3 * b;
    let m_ = lightness - 0.105_561_345_8 * a - 0.063_854_172_8 * b;
    let s_ = lightness - 0.089_484_177_5 * a - 1.291_485_548_0 * b;

    let l = l_ * l_ * l_;
    let m = m_ * m_ * m_;
    let s = s_ * s_ * s_;

    [
        4.076_741_662_1 * l - 3.307_711_591_3 * m + 0.230_969_929_2 * s,
        -1.268_438_004_6 * l + 2.609_757_401_1 * m - 0.341_319_396_5 * s,
        -0.004_196_086_3 * l - 0.703_418_614_7 * m + 1.707_614_701_0 * s,
    ]
}

fn matrix_for_mode(mode: CvdMode) -> ([f64; 9], f64, f64) {
    match mode {
        CvdMode::Normal => (IDENTITY_3X3, 0.0, 93.5),
        CvdMode::DeuteranomalyMild => (MACHADO_DEUTERANOMALY_05, MILD_CVD_SEVERITY, 3.5),
        CvdMode::ProtanomalyMild => (MACHADO_PROTANOMALY_05, MILD_CVD_SEVERITY, 1.0),
        CvdMode::DeuteranopiaSevere => (MACHADO_DEUTERANOPIA, SEVERE_CVD_SEVERITY, 1.0),
        CvdMode::ProtanopiaSevere => (MACHADO_PROTANOPIA, SEVERE_CVD_SEVERITY, 0.8),
        CvdMode::TritanopiaSevere => (MACHADO_TRITANOPIA, SEVERE_CVD_SEVERITY, 0.01),
    }
}

fn apply_clamped_matrix(rgb: [f64; 3], mat: [f64; 9]) -> [f64; 3] {
    [
        (mat[0] * rgb[0] + mat[1] * rgb[1] + mat[2] * rgb[2]).clamp(0.0, 1.0),
        (mat[3] * rgb[0] + mat[4] * rgb[1] + mat[5] * rgb[2]).clamp(0.0, 1.0),
        (mat[6] * rgb[0] + mat[7] * rgb[1] + mat[8] * rgb[2]).clamp(0.0, 1.0),
    ]
}

fn linear_srgb_to_cielab_d65(rgb: [f64; 3]) -> [f64; 3] {
    let r = rgb[0].clamp(0.0, 1.0);
    let g = rgb[1].clamp(0.0, 1.0);
    let b = rgb[2].clamp(0.0, 1.0);
    let x = (0.412_456_4 * r + 0.357_576_1 * g + 0.180_437_5 * b) / 0.950_47;
    let y = 0.212_672_9 * r + 0.715_152_2 * g + 0.072_175_0 * b;
    let z = (0.019_333_9 * r + 0.119_192_0 * g + 0.950_304_1 * b) / 1.088_83;
    let f = |t: f64| {
        if t > 0.008_856_451_679_035_631 {
            t.cbrt()
        } else {
            7.787_037 * t + 16.0 / 116.0
        }
    };
    let fx = f(x);
    let fy = f(y);
    let fz = f(z);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

/// Computes exact CIEDE2000 color difference (`ΔE2000`) between two D65 CIELAB colors.
#[must_use]
pub fn ciede2000(lab1: [f64; 3], lab2: [f64; 3]) -> f64 {
    let [l1, a1, b1] = lab1;
    let [l2, a2, b2] = lab2;
    let c_bar = f64::midpoint(a1.hypot(b1), a2.hypot(b2));
    let cb7 = c_bar.powi(7);
    let g = 0.5 * (1.0 - (cb7 / (cb7 + 25.0_f64.powi(7))).sqrt());
    let a1p = a1 * (1.0 + g);
    let a2p = a2 * (1.0 + g);
    let c1p = a1p.hypot(b1);
    let c2p = a2p.hypot(b2);
    let hue_prime = |ap: f64, b: f64| {
        if ap == 0.0 && b == 0.0 {
            0.0
        } else {
            let deg = b.atan2(ap).to_degrees();
            if deg < 0.0 { deg + 360.0 } else { deg }
        }
    };
    let h1p = hue_prime(a1p, b1);
    let h2p = hue_prime(a2p, b2);
    let dlp = l2 - l1;
    let dcp = c2p - c1p;
    let cc = c1p * c2p;
    let dhp = if cc == 0.0 {
        0.0
    } else {
        let dh = h2p - h1p;
        if dh > 180.0 {
            dh - 360.0
        } else if dh < -180.0 {
            dh + 360.0
        } else {
            dh
        }
    };
    let d_big_hp = 2.0 * cc.sqrt() * (dhp * 0.5).to_radians().sin();
    let lbp = f64::midpoint(l1, l2);
    let cbp = f64::midpoint(c1p, c2p);
    let hbp = if cc == 0.0 {
        h1p + h2p
    } else if (h1p - h2p).abs() <= 180.0 {
        f64::midpoint(h1p, h2p)
    } else if h1p + h2p < 360.0 {
        f64::midpoint(h1p + h2p, 360.0)
    } else {
        (h1p + h2p - 360.0) * 0.5
    };
    let t = 1.0 - 0.17 * (hbp - 30.0).to_radians().cos()
        + 0.24 * (2.0 * hbp).to_radians().cos()
        + 0.32 * (3.0 * hbp + 6.0).to_radians().cos()
        - 0.20 * (4.0 * hbp - 63.0).to_radians().cos();
    let d_theta = 30.0 * (-((hbp - 275.0) / 25.0).powi(2)).exp();
    let cbp7 = cbp.powi(7);
    let rc = 2.0 * (cbp7 / (cbp7 + 25.0_f64.powi(7))).sqrt();
    let l50 = (lbp - 50.0).powi(2);
    let sl = 1.0 + (0.015 * l50) / (20.0 + l50).sqrt();
    let sc = 1.0 + 0.045 * cbp;
    let sh = 1.0 + 0.015 * cbp * t;
    let rt = -(2.0 * d_theta).to_radians().sin() * rc;
    let tl = dlp / sl;
    let tc = dcp / sc;
    let th = d_big_hp / sh;
    (tl * tl + tc * tc + th * th + rt * tc * th).max(0.0).sqrt()
}

fn evaluate_mode(entries: &[(&str, [f64; 3])], mode: CvdMode) -> CvdModeReport {
    let (mat, severity, pop_pct) = matrix_for_mode(mode);
    let labs: Vec<[f64; 3]> = entries
        .iter()
        .map(|(_, rgb)| linear_srgb_to_cielab_d65(apply_clamped_matrix(*rgb, mat)))
        .collect();
    let mut pairs = Vec::with_capacity((entries.len() * entries.len().saturating_sub(1)) / 2);
    for i in 0..entries.len() {
        for j in (i + 1)..entries.len() {
            pairs.push(CvdPairDelta {
                power_a: entries[i].0.to_owned(),
                power_b: entries[j].0.to_owned(),
                delta_e_2000: round4(ciede2000(labs[i], labs[j])),
            });
        }
    }
    pairs.sort_by(|a, b| a.delta_e_2000.total_cmp(&b.delta_e_2000));
    let min_de = pairs.first().map_or(0.0, |p| p.delta_e_2000);
    let under_10 = pairs.iter().filter(|p| p.delta_e_2000 < 10.0).count();
    let under_6_pairs: Vec<CvdPairDelta> = pairs
        .iter()
        .filter(|p| p.delta_e_2000 < 6.0)
        .cloned()
        .collect();
    CvdModeReport {
        mode,
        severity,
        approx_general_population_pct: pop_pct,
        min_delta_e_2000: min_de,
        pairs_under_10_count: under_10,
        pairs_under_6_count: under_6_pairs.len(),
        pairs_under_6: under_6_pairs,
        worst_pairs: pairs.into_iter().take(8).collect(),
    }
}

fn canonical_pair_key(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_owned(), b.to_owned())
    } else {
        (b.to_owned(), a.to_owned())
    }
}

/// Evaluates all 16 canonical OKLCH power fills across normal vision, mild anomalous
/// trichromacy (`severity = 0.5`), and severe full dichromacy (`severity = 1.0`).
#[must_use]
pub fn evaluate_canonical_cvd_diagnostics() -> CanonicalCvdDiagnostics {
    let catalog = canonical_theme_catalog();
    let owned: Vec<(&str, [f64; 3])> = catalog
        .powers
        .iter()
        .map(|p| (p.id, oklch_to_linear_srgb(p.oklch)))
        .collect();
    let srgb_gamut_outliers = owned
        .iter()
        .filter(|(_, rgb)| rgb.iter().any(|&c| !(-0.005..=1.005).contains(&c)))
        .map(|(id, _)| (*id).to_owned())
        .collect();

    let mode_list = [
        CvdMode::Normal,
        CvdMode::DeuteranomalyMild,
        CvdMode::ProtanomalyMild,
        CvdMode::DeuteranopiaSevere,
        CvdMode::ProtanopiaSevere,
        CvdMode::TritanopiaSevere,
    ];
    let modes: Vec<CvdModeReport> = mode_list
        .into_iter()
        .map(|m| evaluate_mode(&owned, m))
        .collect();

    let mut mild_rg = BTreeSet::new();
    let mut severe_rg = BTreeSet::new();
    for report in &modes {
        match report.mode {
            CvdMode::DeuteranomalyMild | CvdMode::ProtanomalyMild => {
                for p in &report.pairs_under_6 {
                    mild_rg.insert(canonical_pair_key(&p.power_a, &p.power_b));
                }
            }
            CvdMode::DeuteranopiaSevere | CvdMode::ProtanopiaSevere => {
                for p in &report.pairs_under_6 {
                    severe_rg.insert(canonical_pair_key(&p.power_a, &p.power_b));
                }
            }
            CvdMode::Normal | CvdMode::TritanopiaSevere => {}
        }
    }

    CanonicalCvdDiagnostics {
        modes,
        mild_red_green_pairs_under_6: mild_rg,
        severe_red_green_pairs_under_6: severe_rg,
        srgb_gamut_outliers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machado_2009_mild_matrices_preserve_white_point_and_differ_from_linear_blend() {
        for (name, mat, severe) in [
            (
                "deuteranomaly-0.5",
                MACHADO_DEUTERANOMALY_05,
                MACHADO_DEUTERANOPIA,
            ),
            (
                "protanomaly-0.5",
                MACHADO_PROTANOMALY_05,
                MACHADO_PROTANOPIA,
            ),
        ] {
            for row in 0..3 {
                let row_sum = mat[row * 3] + mat[row * 3 + 1] + mat[row * 3 + 2];
                assert!(
                    (row_sum - 1.0).abs() < 2e-6,
                    "{name} row {row} sum drifted from 1.0: {row_sum}"
                );
            }
            let linear_blend_00 = f64::midpoint(IDENTITY_3X3[0], severe[0]);
            let linear_blend_01 = f64::midpoint(IDENTITY_3X3[1], severe[1]);
            assert!(
                (mat[0] - linear_blend_00).abs() > 0.10 && (mat[1] - linear_blend_01).abs() > 0.10,
                "{name} must use nonlinear published Machado 2009 entries, not (I + M_1) / 2"
            );
        }
        // Exact Table 1 row-0 anchors
        assert!((MACHADO_DEUTERANOMALY_05[0] - 0.547_494).abs() < 1e-9);
        assert!((MACHADO_PROTANOMALY_05[0] - 0.458_064).abs() < 1e-9);
    }
}
