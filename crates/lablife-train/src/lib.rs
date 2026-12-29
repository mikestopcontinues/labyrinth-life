pub mod ablation_spec;
pub mod bayes_explorer;
pub mod bayes_worker;
pub mod calibration_gate;
pub mod curriculum;
pub mod eval;
pub mod eval_dispatch;
pub mod explorer_publish;
pub mod gpu_eval;
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
pub mod metal_eval;
pub mod model;
pub mod rules_lab;
pub mod selfplay;
pub mod trainer;
pub mod trainer_guards;
