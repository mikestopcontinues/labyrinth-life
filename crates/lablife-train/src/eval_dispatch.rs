//! Model-indexed async leaf evaluator dispatch for multi-model GPU arena runs.

use crate::gpu_eval::LocalBankEval;
use lablife_ai::encoder::{ACTION_DIM, STATE_DIM};
use lablife_ai::fast_net::FastNet;
use lablife_ai::mcts::{AsyncLeafEvaluator, EvalOutput};

/// Borrowed single-model evaluator wrapper forwarding [`AsyncLeafEvaluator`] to `&FastNet`.
pub struct FastNetRef<'a>(&'a FastNet);

impl AsyncLeafEvaluator<STATE_DIM, ACTION_DIM> for FastNetRef<'_> {
    type Output = EvalOutput;

    #[inline]
    fn eval_batch<'a>(
        &'a self,
        states: &'a [[f32; STATE_DIM]],
        actions: &'a [&'a [[f32; ACTION_DIM]]],
        player_count: usize,
    ) -> impl std::future::Future<Output = Vec<EvalOutput>> + 'a {
        self.0.eval_batch(states, actions, player_count)
    }
}

/// Extends [`AsyncLeafEvaluator`] with model-slot selection so `AsyncSeatAgent::AlphaZeroModel`
/// dispatches to the requested model slot instead of silently evaluating slot 0.
pub trait ArenaModelEvaluator:
    AsyncLeafEvaluator<STATE_DIM, ACTION_DIM, Output = EvalOutput>
{
    type ModelEval<'a>: AsyncLeafEvaluator<STATE_DIM, ACTION_DIM, Output = EvalOutput>
    where
        Self: 'a;

    fn for_model(&self, model_id: usize) -> Self::ModelEval<'_>;
}

impl ArenaModelEvaluator for LocalBankEval {
    type ModelEval<'a> = Self;

    fn for_model(&self, model_id: usize) -> Self {
        self.with_model(model_id)
    }
}

impl ArenaModelEvaluator for FastNet {
    type ModelEval<'a> = FastNetRef<'a>;

    fn for_model(&self, model_id: usize) -> FastNetRef<'_> {
        assert_eq!(
            model_id, 0,
            "single-model FastNet cannot evaluate AlphaZeroModel(_, {model_id}); use LocalBankEval with GpuEvalServer::spawn_multi"
        );
        FastNetRef(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bayes_explorer::ConvergencePoint;

    #[test]
    #[should_panic(expected = "single-model FastNet cannot evaluate AlphaZeroModel(_, 1)")]
    fn single_model_fast_net_rejects_nonzero_model_id() {
        let net = FastNet::deterministic_random(42);
        let _ = net.for_model(1);
    }

    #[test]
    fn convergence_point_preserves_event_note_and_extra_fields() {
        let raw = r#"{
            "iteration": 12,
            "cumulativeGames": 480,
            "measuredConfigs": 40,
            "paretoHypervolume": 0.72,
            "topEb5": 84.5,
            "topJoint5": 81.2,
            "topJoint5Ci90": [79.8, 82.6],
            "frontierWidthMean": 1.4,
            "timestamp": "2026-12-27T00:00:00Z",
            "eventNote": "Wave C launch",
            "customTag": "milestone-1"
        }"#;
        let pt: ConvergencePoint = serde_json::from_str(raw).expect("valid ConvergencePoint json");
        let rt: serde_json::Value = serde_json::to_value(&pt).expect("serialize ConvergencePoint");
        assert_eq!(rt["eventNote"], "Wave C launch");
        assert_eq!(rt["customTag"], "milestone-1");
    }
}
