use crate::deck::TileType;
use crate::power::Power;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub enum PowerTone {
    Bold,
    Pastel,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct PowerThemeMeta {
    pub id: &'static str,
    pub display_name: &'static str,
    pub color_name: &'static str,
    pub blurb: &'static str,
    pub description: &'static str,
    pub hex: &'static str,
    pub oklch: [f64; 3],
    pub hue_deg: f64,
    pub tone: PowerTone,
    pub icon_path: &'static str,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
pub struct ThemeCatalog {
    pub corridor_fill_hex: &'static str,
    pub corridor_fill_oklch: &'static str,
    pub ink_color: &'static str,
    pub seat_colors: Vec<&'static str>,
    pub hue_paired_order: Vec<&'static str>,
    pub showcase_pairs: Vec<[&'static str; 2]>,
    pub powers: Vec<PowerThemeMeta>,
}

/// Unified corridor gray across Playtest and `LLLab` (resolves the `#b0b4b3` vs `oklch(66% 0.005 180)` drift).
pub const CANONICAL_CORRIDOR_HEX: &str = "#929594";
pub const CANONICAL_CORRIDOR_OKLCH: &str = "oklch(66% 0.005 180)";
pub const CANONICAL_INK_HEX: &str = "#0e0e11";

pub const CANONICAL_SEAT_COLORS: [&str; 6] = [
    "#e05347", "#2d7dd2", "#2ca564", "#d98b1e", "#8c4dd6", "#0f9aa8",
];

pub const HUE_PAIRED_ORDER: [Power; 16] = [
    Power::Lust,
    Power::Deviance,
    Power::Charm,
    Power::Philosophy,
    Power::Brawn,
    Power::Logic,
    Power::Creativity,
    Power::Wit,
    Power::Greed,
    Power::Luck,
    Power::Gusto,
    Power::KnowHow,
    Power::Command,
    Power::Stealth,
    Power::Faith,
    Power::Curiosity,
];

pub const EIGHT_SHOWCASE_PAIRS: [[Power; 2]; 8] = [
    [Power::Lust, Power::Deviance],
    [Power::Charm, Power::Philosophy],
    [Power::Brawn, Power::Logic],
    [Power::Creativity, Power::Wit],
    [Power::Greed, Power::Luck],
    [Power::Gusto, Power::KnowHow],
    [Power::Command, Power::Stealth],
    [Power::Faith, Power::Curiosity],
];

/// Exact canonical metadata for every power (OKLCH values match `data/themes/canonical.json`
/// verbatim, including `wit = 97.2` and `gusto`/`know-how = 203.1`, plus locked `r = 0.022` icons).
pub const fn power_theme_meta(power: Power) -> PowerThemeMeta {
    let (color_name, hex, oklch, tone, icon_path) = match power {
        Power::Deviance => (
            "blush",
            "#fdcae6",
            [0.892, 0.068, 345.0],
            PowerTone::Pastel,
            "M -0.848 -0.135 A 0.052 0.052 0 0 0 -0.795 -0.082 L 0.828 -0.082 A 0.043 0.043 0 0 0 0.857 -0.156 L 0.149 -0.84 A 0.043 0.043 0 0 0 0.076 -0.81 L 0.076 -0.478 A 0.052 0.052 0 0 1 0.024 -0.425 L -0.795 -0.425 A 0.052 0.052 0 0 0 -0.848 -0.373 Z M 0.848 0.17 A 0.052 0.052 0 0 0 0.795 0.118 L -0.828 0.118 A 0.043 0.043 0 0 0 -0.857 0.191 L -0.149 0.876 A 0.043 0.043 0 0 0 -0.076 0.845 L -0.076 0.513 A 0.052 0.052 0 0 1 -0.024 0.461 L 0.795 0.461 A 0.052 0.052 0 0 0 0.848 0.408 Z",
        ),
        Power::Charm => (
            "coral",
            "#ffa6a1",
            [0.812, 0.106, 23.0],
            PowerTone::Bold,
            "M -0.156 -0.828 L 0.191 -0.481 A 0.021 0.021 0 0 1 0.191 -0.451 L -0.198 -0.062 A 0.196 0.196 0 0 0 0.08 0.215 L 0.468 -0.174 A 0.021 0.021 0 0 1 0.498 -0.174 L 0.845 0.173 A 0.021 0.021 0 0 1 0.845 0.203 L 0.457 0.591 A 0.729 0.729 0 0 1 -0.574 -0.44 L -0.186 -0.828 A 0.021 0.021 0 0 1 -0.156 -0.828 Z M -0.166 -0.578 L -0.069 -0.481 A 0.021 0.021 0 0 1 -0.069 -0.451 L -0.166 -0.354 A 0.021 0.021 0 0 1 -0.196 -0.354 L -0.293 -0.451 A 0.021 0.021 0 0 1 -0.293 -0.481 L -0.196 -0.578 A 0.021 0.021 0 0 1 -0.166 -0.578 Z M 0.595 0.183 L 0.498 0.086 A 0.021 0.021 0 0 0 0.468 0.086 L 0.371 0.183 A 0.021 0.021 0 0 0 0.371 0.213 L 0.468 0.31 A 0.021 0.021 0 0 0 0.498 0.31 L 0.595 0.213 A 0.021 0.021 0 0 0 0.595 0.183 Z",
        ),
        Power::Philosophy => (
            "peach",
            "#ffd3d0",
            [0.903, 0.05, 23.0],
            PowerTone::Pastel,
            "M -0.182 0.828 L -0.182 0.149 A 0.021 0.021 0 0 0 -0.188 0.134 L -0.55 -0.228 A 0.021 0.021 0 0 0 -0.58 -0.228 L -0.732 -0.076 A 0.021 0.021 0 0 1 -0.762 -0.076 L -0.866 -0.18 A 0.021 0.021 0 0 1 -0.872 -0.194 L -0.872 -0.777 A 0.021 0.021 0 0 1 -0.851 -0.798 L -0.286 -0.798 A 0.021 0.021 0 0 1 -0.272 -0.793 L -0.169 -0.689 A 0.021 0.021 0 0 1 -0.169 -0.659 L -0.31 -0.517 A 0.021 0.021 0 0 0 -0.31 -0.487 L -0.015 -0.191 A 0.021 0.021 0 0 0 0.015 -0.191 L 0.31 -0.487 A 0.021 0.021 0 0 0 0.31 -0.517 L 0.169 -0.659 A 0.021 0.021 0 0 1 0.169 -0.689 L 0.272 -0.793 A 0.021 0.021 0 0 1 0.286 -0.798 L 0.851 -0.798 A 0.021 0.021 0 0 1 0.872 -0.777 L 0.872 -0.194 A 0.021 0.021 0 0 1 0.866 -0.18 L 0.762 -0.076 A 0.021 0.021 0 0 1 0.732 -0.076 L 0.58 -0.228 A 0.021 0.021 0 0 0 0.55 -0.228 L 0.188 0.134 A 0.021 0.021 0 0 0 0.182 0.149 L 0.182 0.828 A 0.021 0.021 0 0 1 0.161 0.849 L -0.161 0.849 A 0.021 0.021 0 0 1 -0.182 0.828 Z",
        ),
        Power::Brawn => (
            "orange",
            "#ffaa5b",
            [0.807, 0.1378, 62.0],
            PowerTone::Bold,
            "M -0.253 -0.237 L 0.253 -0.237 A 0.023 0.023 0 0 0 0.277 -0.261 L 0.277 -0.621 A 0.023 0.023 0 0 1 0.283 -0.637 L 0.334 -0.688 A 0.023 0.023 0 0 1 0.35 -0.695 L 0.501 -0.695 A 0.023 0.023 0 0 1 0.517 -0.688 L 0.568 -0.637 A 0.023 0.023 0 0 1 0.574 -0.621 L 0.574 -0.516 A 0.023 0.023 0 0 0 0.598 -0.492 L 0.714 -0.492 A 0.023 0.023 0 0 1 0.73 -0.486 L 0.781 -0.435 A 0.023 0.023 0 0 1 0.787 -0.419 L 0.787 -0.197 A 0.023 0.023 0 0 0 0.811 -0.173 L 0.891 -0.173 A 0.023 0.023 0 0 1 0.915 -0.15 L 0.915 0.016 A 0.023 0.023 0 0 1 0.891 0.039 L 0.811 0.039 A 0.023 0.023 0 0 0 0.787 0.063 L 0.787 0.285 A 0.023 0.023 0 0 1 0.781 0.301 L 0.73 0.352 A 0.023 0.023 0 0 1 0.714 0.359 L 0.598 0.359 A 0.023 0.023 0 0 0 0.574 0.382 L 0.574 0.487 A 0.023 0.023 0 0 1 0.568 0.503 L 0.517 0.554 A 0.023 0.023 0 0 1 0.501 0.561 L 0.35 0.561 A 0.023 0.023 0 0 1 0.334 0.554 L 0.283 0.503 A 0.023 0.023 0 0 1 0.277 0.487 L 0.277 0.127 A 0.023 0.023 0 0 0 0.253 0.103 L -0.253 0.103 A 0.023 0.023 0 0 0 -0.277 0.127 L -0.277 0.487 A 0.023 0.023 0 0 1 -0.283 0.503 L -0.334 0.554 A 0.023 0.023 0 0 1 -0.35 0.561 L -0.501 0.561 A 0.023 0.023 0 0 1 -0.517 0.554 L -0.568 0.503 A 0.023 0.023 0 0 1 -0.574 0.487 L -0.574 0.382 A 0.023 0.023 0 0 0 -0.598 0.359 L -0.714 0.359 A 0.023 0.023 0 0 1 -0.73 0.352 L -0.781 0.301 A 0.023 0.023 0 0 1 -0.787 0.285 L -0.787 0.063 A 0.023 0.023 0 0 0 -0.811 0.039 L -0.891 0.039 A 0.023 0.023 0 0 1 -0.915 0.016 L -0.915 -0.15 A 0.023 0.023 0 0 1 -0.891 -0.173 L -0.811 -0.173 A 0.023 0.023 0 0 0 -0.787 -0.197 L -0.787 -0.419 A 0.023 0.023 0 0 1 -0.781 -0.435 L -0.73 -0.486 A 0.023 0.023 0 0 1 -0.714 -0.492 L -0.598 -0.492 A 0.023 0.023 0 0 0 -0.574 -0.516 L -0.574 -0.621 A 0.023 0.023 0 0 1 -0.568 -0.637 L -0.517 -0.688 A 0.023 0.023 0 0 1 -0.501 -0.695 L -0.35 -0.695 A 0.023 0.023 0 0 1 -0.334 -0.688 L -0.283 -0.637 A 0.023 0.023 0 0 1 -0.277 -0.621 L -0.277 -0.261 A 0.023 0.023 0 0 0 -0.253 -0.237 Z",
        ),
        Power::Logic => (
            "apricot",
            "#f9d0ad",
            [0.883, 0.0651, 62.0],
            PowerTone::Pastel,
            "M 0.01 -0.86 L 0.342 -0.668 A 0.021 0.021 0 0 1 0.353 -0.65 L 0.353 -0.268 A 0.021 0.021 0 0 1 0.342 -0.25 L 0.01 -0.058 A 0.021 0.021 0 0 1 -0.01 -0.058 L -0.342 -0.25 A 0.021 0.021 0 0 1 -0.353 -0.268 L -0.353 -0.65 A 0.021 0.021 0 0 1 -0.342 -0.668 L -0.01 -0.86 A 0.021 0.021 0 0 1 0.01 -0.86 Z M 0.467 -0.068 L 0.799 0.123 A 0.021 0.021 0 0 1 0.81 0.141 L 0.81 0.524 A 0.021 0.021 0 0 1 0.799 0.542 L 0.467 0.734 A 0.021 0.021 0 0 1 0.447 0.734 L 0.116 0.542 A 0.021 0.021 0 0 1 0.105 0.524 L 0.105 0.141 A 0.021 0.021 0 0 1 0.116 0.123 L 0.447 -0.068 A 0.021 0.021 0 0 1 0.467 -0.068 Z M -0.447 -0.068 L -0.116 0.123 A 0.021 0.021 0 0 1 -0.105 0.141 L -0.105 0.524 A 0.021 0.021 0 0 1 -0.116 0.542 L -0.447 0.734 A 0.021 0.021 0 0 1 -0.467 0.734 L -0.799 0.542 A 0.021 0.021 0 0 1 -0.81 0.524 L -0.81 0.141 A 0.021 0.021 0 0 1 -0.799 0.123 L -0.467 -0.068 A 0.021 0.021 0 0 1 -0.447 -0.068 Z",
        ),
        Power::Creativity => (
            "gold",
            "#faca00",
            [0.856, 0.175, 91.0],
            PowerTone::Bold,
            "M -0.512 0.569 A 0.774 0.774 0 1 1 0.582 -0.525 C 0.713 -0.394 0.792 -0.239 0.792 -0.106 C 0.792 0.056 0.66 0.166 0.494 0.124 C 0.307 0.077 0.231 0.022 0.133 0.12 C 0.035 0.217 0.09 0.294 0.137 0.481 C 0.179 0.647 0.069 0.779 -0.093 0.779 C -0.226 0.779 -0.381 0.7 -0.512 0.569 Z M -0.565 0.141 A 0.145 0.145 0 1 0 -0.275 0.141 A 0.145 0.145 0 1 0 -0.565 0.141 Z M -0.441 -0.31 A 0.145 0.145 0 1 0 -0.152 -0.31 A 0.145 0.145 0 1 0 -0.441 -0.31 Z M 0.009 -0.433 A 0.145 0.145 0 1 0 0.299 -0.433 A 0.145 0.145 0 1 0 0.009 -0.433 Z",
        ),
        Power::Wit => (
            "yellow",
            "#faeeb8",
            [0.945, 0.07, 97.2],
            PowerTone::Pastel,
            "M -0.88 -0.726 L -0.211 -0.726 A 0.024 0.024 0 0 1 -0.187 -0.702 L -0.187 0.017 A 0.024 0.024 0 0 1 -0.19 0.029 L -0.501 0.566 A 0.024 0.024 0 0 1 -0.545 0.554 L -0.545 0.048 A 0.024 0.024 0 0 0 -0.569 0.024 L -0.88 0.024 A 0.024 0.024 0 0 1 -0.904 0 L -0.904 -0.702 A 0.024 0.024 0 0 1 -0.88 -0.726 Z M 0.207 -0.726 L 0.876 -0.726 A 0.024 0.024 0 0 1 0.9 -0.702 L 0.9 0.017 A 0.024 0.024 0 0 1 0.897 0.029 L 0.586 0.566 A 0.024 0.024 0 0 1 0.542 0.554 L 0.542 0.048 A 0.024 0.024 0 0 0 0.518 0.024 L 0.207 0.024 A 0.024 0.024 0 0 1 0.183 0 L 0.183 -0.702 A 0.024 0.024 0 0 1 0.207 -0.726 Z",
        ),
        Power::Greed => (
            "green",
            "#8edd77",
            [0.822, 0.1559, 139.0],
            PowerTone::Bold,
            "M -0.525 -0.743 L 0.526 -0.743 A 0.019 0.019 0 0 1 0.542 -0.734 L 0.793 -0.301 A 0.019 0.019 0 0 1 0.776 -0.273 L -0.776 -0.273 A 0.019 0.019 0 0 1 -0.793 -0.301 L -0.542 -0.734 A 0.019 0.019 0 0 1 -0.525 -0.743 Z M -0.769 -0.103 L 0.769 -0.103 A 0.019 0.019 0 0 1 0.784 -0.072 L 0.014 0.849 A 0.019 0.019 0 0 1 -0.014 0.849 L -0.784 -0.072 A 0.019 0.019 0 0 1 -0.769 -0.103 Z M 0.159 0.104 L 0.337 0.104 A 0.019 0.019 0 0 1 0.351 0.135 L 0.119 0.417 A 0.019 0.019 0 0 1 0.104 0.423 L -0.073 0.423 A 0.019 0.019 0 0 1 -0.088 0.392 L 0.145 0.11 A 0.019 0.019 0 0 1 0.159 0.104 Z",
        ),
        Power::Luck => (
            "mint",
            "#cfeac7",
            [0.908, 0.0546, 139.0],
            PowerTone::Pastel,
            "M -0.644 -0.56 L 0.326 -0.803 A 0.161 0.161 0 0 1 0.522 -0.685 L 0.766 0.285 A 0.161 0.161 0 0 1 0.647 0.481 L -0.322 0.725 A 0.161 0.161 0 0 1 -0.519 0.606 L -0.763 -0.363 A 0.161 0.161 0 0 1 -0.644 -0.56 Z M -0.142 -0.039 A 0.142 0.142 0 1 0 0.141 -0.039 A 0.142 0.142 0 1 0 -0.142 -0.039 Z M -0.543 -0.281 A 0.142 0.142 0 1 0 -0.26 -0.281 A 0.142 0.142 0 1 0 -0.543 -0.281 Z M 0.105 -0.44 A 0.142 0.142 0 1 0 0.388 -0.44 A 0.142 0.142 0 1 0 0.105 -0.44 Z M -0.384 0.363 A 0.142 0.142 0 1 0 -0.101 0.363 A 0.142 0.142 0 1 0 -0.384 0.363 Z M 0.264 0.203 A 0.142 0.142 0 1 0 0.547 0.203 A 0.142 0.142 0 1 0 0.264 0.203 Z",
        ),
        Power::Gusto => (
            "aqua",
            "#21e9f8",
            [0.853, 0.1415, 203.1],
            PowerTone::Bold,
            "M -0.165 -0.99 L 0.576 -0.99 A 0.02 0.02 0 0 1 0.594 -0.961 L 0.189 -0.254 A 0.02 0.02 0 0 0 0.207 -0.225 L 0.702 -0.225 A 0.02 0.02 0 0 1 0.716 -0.191 L -0.473 0.918 A 0.02 0.02 0 0 1 -0.505 0.896 L -0.221 0.185 A 0.02 0.02 0 0 0 -0.239 0.158 L -0.692 0.158 A 0.02 0.02 0 0 1 -0.711 0.129 L -0.183 -0.979 A 0.02 0.02 0 0 1 -0.165 -0.99 Z",
        ),
        Power::KnowHow => (
            "ice",
            "#aeeaf0",
            [0.899, 0.0617, 203.1],
            PowerTone::Pastel,
            "M -0.205 -0.2 A 0.572 0.572 0 0 1 0.568 -0.937 L 0.193 -0.562 A 0.023 0.023 0 0 0 0.187 -0.54 L 0.238 -0.337 A 0.023 0.023 0 0 0 0.254 -0.32 L 0.457 -0.269 A 0.023 0.023 0 0 0 0.479 -0.276 L 0.854 -0.651 A 0.572 0.572 0 0 1 0.117 0.123 L -0.176 0.416 A 0.374 0.374 0 1 1 -0.499 0.094 L -0.205 -0.2 Z M -0.721 0.462 A 0.177 0.177 0 1 0 -0.367 0.462 A 0.177 0.177 0 1 0 -0.721 0.462 Z",
        ),
        Power::Command => (
            "blue",
            "#a1c8ff",
            [0.824, 0.0886, 257.0],
            PowerTone::Bold,
            "M -0.638 0.253 L -0.738 -0.318 A 0.159 0.159 0 1 1 -0.514 -0.374 L -0.33 -0.107 A 0.021 0.021 0 0 0 -0.294 -0.111 L -0.112 -0.57 A 0.159 0.159 0 1 1 0.112 -0.57 L 0.294 -0.111 A 0.021 0.021 0 0 0 0.33 -0.107 L 0.514 -0.374 A 0.159 0.159 0 1 1 0.738 -0.318 L 0.638 0.253 A 0.021 0.021 0 0 1 0.618 0.27 L -0.617 0.27 A 0.021 0.021 0 0 1 -0.638 0.253 Z M -0.611 0.438 L 0.611 0.438 A 0.021 0.021 0 0 1 0.63 0.462 L 0.591 0.673 A 0.021 0.021 0 0 1 0.571 0.69 L -0.571 0.69 A 0.021 0.021 0 0 1 -0.591 0.673 L -0.63 0.462 A 0.021 0.021 0 0 1 -0.611 0.438 Z",
        ),
        Power::Stealth => (
            "periwinkle",
            "#c9dfff",
            [0.898, 0.0501, 257.0],
            PowerTone::Pastel,
            "M -0.843 -0.624 C -0.555 -0.525 -0.317 -0.619 -0.139 -0.485 Q 0 -0.408 0.139 -0.485 C 0.317 -0.619 0.555 -0.525 0.843 -0.624 C 0.833 -0.009 0.813 0.481 0.406 0.481 C 0.119 0.481 0.178 0.184 0 0.184 C -0.178 0.184 -0.119 0.481 -0.406 0.481 C -0.813 0.481 -0.833 -0.009 -0.843 -0.624 Z M -0.178 -0.014 C -0.268 -0.163 -0.416 -0.208 -0.545 -0.183 C -0.515 -0.009 -0.367 0.085 -0.178 -0.014 Z M 0.178 -0.014 C 0.367 0.085 0.515 -0.009 0.545 -0.183 C 0.416 -0.208 0.268 -0.163 0.178 -0.014 Z",
        ),
        Power::Faith => (
            "orchid",
            "#e1beff",
            [0.853, 0.0958, 309.0],
            PowerTone::Bold,
            "M -0.689 -0.81 L 0.689 -0.81 A 0.02 0.02 0 0 1 0.709 -0.787 L 0.657 -0.341 C 0.621 -0.053 0.414 0.136 0.144 0.181 L 0.144 0.357 A 0.02 0.02 0 0 0 0.157 0.376 L 0.501 0.51 A 0.02 0.02 0 0 1 0.513 0.528 L 0.513 0.683 A 0.02 0.02 0 0 1 0.494 0.703 L -0.493 0.703 A 0.02 0.02 0 0 1 -0.513 0.683 L -0.513 0.528 A 0.02 0.02 0 0 1 -0.501 0.51 L -0.157 0.376 A 0.02 0.02 0 0 0 -0.144 0.357 L -0.144 0.181 C -0.414 0.136 -0.621 -0.053 -0.657 -0.341 L -0.709 -0.787 A 0.02 0.02 0 0 1 -0.689 -0.81 Z M -0.463 -0.611 L 0.464 -0.611 A 0.02 0.02 0 0 1 0.483 -0.589 L 0.462 -0.448 A 0.02 0.02 0 0 1 0.442 -0.431 L -0.442 -0.431 A 0.02 0.02 0 0 1 -0.462 -0.448 L -0.483 -0.589 A 0.02 0.02 0 0 1 -0.463 -0.611 Z",
        ),
        Power::Curiosity => (
            "lavender",
            "#edd8ff",
            [0.912, 0.0559, 309.0],
            PowerTone::Pastel,
            "M -0.889 -0.01 Q -0.541 -0.676 0 -0.676 Q 0.541 -0.676 0.889 -0.01 Q 0.541 0.657 0 0.657 Q -0.541 0.657 -0.889 -0.01 Z M -0.348 -0.01 A 0.348 0.348 0 1 0 0.348 -0.01 A 0.348 0.348 0 1 0 -0.348 -0.01 Z M -0.164 -0.01 A 0.164 0.164 0 1 0 0.164 -0.01 A 0.164 0.164 0 1 0 -0.164 -0.01 Z",
        ),
        Power::Lust => (
            "rose",
            "#ffa8d9",
            [0.83, 0.119, 345.0],
            PowerTone::Bold,
            "M -0.92 -0.021 C -0.642 -0.235 -0.428 -0.636 -0.214 -0.636 C -0.107 -0.636 -0.053 -0.524 0 -0.481 C 0.054 -0.524 0.107 -0.636 0.214 -0.636 C 0.428 -0.636 0.642 -0.235 0.92 -0.021 C 0.642 0.354 0.321 0.637 0 0.637 C -0.321 0.637 -0.642 0.354 -0.92 -0.021 Z M -0.535 -0.021 C -0.321 -0.128 -0.128 -0.149 0 -0.085 C 0.128 -0.149 0.321 -0.128 0.535 -0.021 C 0.321 0.151 -0.321 0.151 -0.535 -0.021 Z",
        ),
    };

    PowerThemeMeta {
        id: power.id(),
        display_name: power.id(),
        color_name,
        blurb: power.blurb(),
        description: power.description(),
        hex,
        oklch,
        hue_deg: oklch[2],
        tone,
        icon_path,
    }
}

pub fn canonical_theme_catalog() -> ThemeCatalog {
    ThemeCatalog {
        corridor_fill_hex: CANONICAL_CORRIDOR_HEX,
        corridor_fill_oklch: CANONICAL_CORRIDOR_OKLCH,
        ink_color: CANONICAL_INK_HEX,
        seat_colors: CANONICAL_SEAT_COLORS.to_vec(),
        hue_paired_order: HUE_PAIRED_ORDER.iter().map(|p| p.id()).collect(),
        showcase_pairs: EIGHT_SHOWCASE_PAIRS
            .iter()
            .map(|[a, b]| [a.id(), b.id()])
            .collect(),
        powers: Power::ALL.iter().map(|&p| power_theme_meta(p)).collect(),
    }
}

/// Deterministic plausible corridor preview pattern for a role/study key.
pub fn corridors_for_key(key: &str) -> [TileType; 6] {
    const PATTERNS: [[TileType; 6]; 6] = [
        [
            TileType::Fork,
            TileType::Loop,
            TileType::West,
            TileType::East,
            TileType::Wall,
            TileType::Fork,
        ],
        [
            TileType::West,
            TileType::Fork,
            TileType::East,
            TileType::Loop,
            TileType::Fork,
            TileType::Wall,
        ],
        [
            TileType::East,
            TileType::Wall,
            TileType::Fork,
            TileType::West,
            TileType::Fork,
            TileType::Loop,
        ],
        [
            TileType::Loop,
            TileType::East,
            TileType::Wall,
            TileType::Fork,
            TileType::West,
            TileType::Fork,
        ],
        [
            TileType::Fork,
            TileType::West,
            TileType::Fork,
            TileType::Wall,
            TileType::East,
            TileType::Loop,
        ],
        [
            TileType::Wall,
            TileType::Loop,
            TileType::Fork,
            TileType::East,
            TileType::Fork,
            TileType::West,
        ],
    ];
    let mut h: i32 = 0;
    for ch in key.encode_utf16() {
        h = h.wrapping_mul(31).wrapping_add(i32::from(ch));
    }
    let idx = (h.unsigned_abs() as usize) % PATTERNS.len();
    PATTERNS[idx]
}

/// Generates canonical `tokens.css` directly from Rust so CSS custom properties can never drift.
pub fn generate_tokens_css() -> String {
    let mut out = String::from(
        "/* AUTO-GENERATED by lablife-codegen from lablife-core::theme. DO NOT EDIT BY HAND. */\n\
/* Stone-gray neutral ramp anchored on card path gray oklch(0.7675 0.005 180). */\n\n\
:root {\n\
  /* Stone-gray neutral ramp */\n\
  --gray-0: #ffffff;\n\
  --gray-50: oklch(0.978 0.003 180);\n\
  --gray-100: oklch(0.95 0.004 180);\n\
  --gray-150: oklch(0.922 0.005 180);\n\
  --gray-200: oklch(0.875 0.005 180);\n\
  --gray-300: oklch(0.7675 0.005 180);\n\
  --gray-400: oklch(0.65 0.005 180);\n\
  --gray-500: oklch(0.52 0.005 180);\n\
  --gray-600: oklch(0.42 0.005 180);\n\
  --gray-800: oklch(0.24 0.005 180);\n\
  --gray-950: oklch(0.11 0.005 180);\n\
  --card-corridor: oklch(66% 0.005 180);\n\
  --card-ink: #0e0e11;\n\n\
  /* Typography */\n\
  --font-sans: Avenir, 'Century Gothic', ui-sans-serif, system-ui, -apple-system, sans-serif;\n\
  --font-mono: ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, monospace;\n\n\
  /* Canonical 6 player seat colors (use strictly for seats, never counts) */\n",
    );
    for (idx, hex) in CANONICAL_SEAT_COLORS.iter().enumerate() {
        let _ = writeln!(out, "  --seat-{}: {hex};", idx + 1);
    }
    out.push_str("\n  /* Canonical 16 power hues (OKLCH, paired bold/pastel across 8 hues) */\n");
    for p in Power::ALL {
        let m = power_theme_meta(p);
        let _ = writeln!(
            out,
            "  --pow-{}: oklch({} {} {});",
            m.id, m.oklch[0], m.oklch[1], m.oklch[2]
        );
    }
    out.push_str("}\n");
    out
}
