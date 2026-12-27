pub mod ablation_spec;
pub mod audience;
pub mod bayes_explorer;
pub mod bayes_sqlite;
pub mod bayes_surrogate;
pub mod bayes_worker;
pub mod calibration_gate;
pub mod cqr_v3;
pub mod curriculum;
pub mod eval;
pub mod gpu_eval;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub mod metal_eval;
pub mod model;
pub mod selfplay;
pub mod trainer;
pub mod v7_lab;
