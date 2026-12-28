import type { GameAction, GameState, PlayerState } from '@lablife/engine';
import { createEffect, createSignal, onCleanup, type Accessor } from 'solid-js';
import type { AiSpeed } from '../search';
import { getAiWorkerClient, isAbortError } from '../worker/aiWorkerClient';

const SPEED_MS: Record<Exclude<AiSpeed, 'paused'>, number> = {
  slow: 650,
  normal: 260,
  fast: 45,
};

export interface UseAiTurnSchedulerOptions {
  readonly state: Accessor<GameState>;
  readonly toReplayJson: () => string;
  readonly actingPlayer: Accessor<PlayerState | null>;
  readonly aiSpeed: Accessor<AiSpeed>;
  readonly isReplayMode: Accessor<boolean>;
  readonly hasPolicyViolations: Accessor<boolean>;
  readonly pausedByModal: Accessor<boolean>;
  readonly dispatch: (action: GameAction) => GameState | null;
  readonly onError: (msg: string | null) => void;
  readonly onPauseSpeed: () => void;
}

export function useAiTurnScheduler(options: UseAiTurnSchedulerOptions) {
  const [aiThinking, setAiThinking] = createSignal(false);

  let aiTurnSeq = 0;
  let aiReqSeq = 0;
  let activeAiController: AbortController | null = null;
  let disposed = false;

  const abortInFlightAi = () => {
    if (activeAiController) {
      activeAiController.abort();
      activeAiController = null;
    }
  };

  const cancelInFlightAi = () => {
    abortInFlightAi();
    setAiThinking(false);
  };

  const resetTurnSeq = () => {
    aiTurnSeq = 0;
  };

  onCleanup(() => {
    disposed = true;
    abortInFlightAi();
  });

  const stepAiOnce = async () => {
    if (aiThinking() || options.isReplayMode() || options.hasPolicyViolations()) return;
    const curr = options.state();
    const actor = options.actingPlayer();
    if (!actor || actor.control === 'human' || curr.phase.kind === 'game-over') return;

    const reqId = ++aiReqSeq;
    const controller = new AbortController();
    activeAiController = controller;
    setAiThinking(true);
    options.onError(null);
    const rngSeed = `ui-ai:${curr.seed}:${curr.turn}:${curr.events.length}:${aiTurnSeq++}`;

    try {
      const replayJson = options.toReplayJson();
      const res = await getAiWorkerClient().chooseAiAction(
        {
          replayJson,
          difficulty: actor.control,
          rngSeed,
        },
        controller.signal,
      );
      if (disposed || controller.signal.aborted || activeAiController !== controller) return;
      if (options.state() !== curr) return;
      options.dispatch(res.action);
    } catch (err: unknown) {
      if (disposed || isAbortError(err)) return;
      options.onError(err instanceof Error ? err.message : String(err));
    } finally {
      if (activeAiController === controller) {
        activeAiController = null;
      }
      if (!disposed && aiReqSeq === reqId) {
        setAiThinking(false);
      }
    }
  };

  const handleCancelAndPauseAi = () => {
    cancelInFlightAi();
    options.onPauseSpeed();
  };

  createEffect(
    () => ({
      curr: options.state(),
      speed: options.aiSpeed(),
      actor: options.actingPlayer(),
      replaying: options.isReplayMode(),
      gated: options.hasPolicyViolations(),
      howToOpen: options.pausedByModal(),
    }),
    ({ curr, speed, actor, replaying, gated, howToOpen }) => {
      if (
        gated ||
        howToOpen ||
        replaying ||
        curr.phase.kind === 'game-over' ||
        !actor ||
        actor.control === 'human' ||
        speed === 'paused'
      ) {
        if (gated || howToOpen || replaying || speed === 'paused') {
          abortInFlightAi();
        }
        return undefined;
      }
      const timer = window.setTimeout(() => {
        void stepAiOnce();
      }, SPEED_MS[speed]);
      return () => {
        window.clearTimeout(timer);
      };
    },
  );

  return {
    aiThinking,
    cancelInFlightAi,
    resetTurnSeq,
    stepAiOnce,
    handleCancelAndPauseAi,
  };
}
