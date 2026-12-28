import { getActingPlayerIndex, type GameAction, type GameState } from '@lablife/engine';
import { createEffect, createSignal, onCleanup, type Accessor } from 'solid-js';
import type { AiSpeed } from '../search';
import { getAiWorkerClient, isAbortError } from '../worker/aiWorkerClient';
import type { PlayInteractionMode } from './playSessionHelpers';

const SPEED_MS: Record<Exclude<AiSpeed, 'paused'>, number> = {
  slow: 650,
  normal: 260,
  fast: 45,
};

type AiSchedulerPhase =
  | { readonly kind: 'idle' }
  | { readonly kind: 'scheduled'; readonly timerId: number }
  | {
      readonly kind: 'thinking';
      readonly reqSeq: number;
      readonly controller: AbortController;
      readonly state: GameState;
    }
  | { readonly kind: 'disposed' };

export interface UseAiTurnSchedulerOptions {
  readonly state: Accessor<GameState>;
  readonly getLatestState: () => GameState;
  readonly toReplayJson: () => string;
  readonly interactionMode: Accessor<PlayInteractionMode>;
  readonly aiSpeed: Accessor<AiSpeed>;
  readonly pausedByModal: Accessor<boolean>;
  readonly dispatch: (action: GameAction) => GameState | null;
  readonly onError: (msg: string | null) => void;
  readonly onPauseSpeed: () => void;
}

export function useAiTurnScheduler(options: UseAiTurnSchedulerOptions) {
  const [aiThinking, setAiThinking] = createSignal(false);

  let aiTurnSeq = 0;
  let aiReqSeq = 0;
  let phase: AiSchedulerPhase = { kind: 'idle' };

  const currentPhase = (): AiSchedulerPhase => phase;

  const cancelInFlightAi = () => {
    aiReqSeq += 1;
    switch (phase.kind) {
      case 'idle':
        break;
      case 'scheduled':
        window.clearTimeout(phase.timerId);
        phase = { kind: 'idle' };
        break;
      case 'thinking': {
        const controller = phase.controller;
        phase = { kind: 'idle' };
        controller.abort();
        break;
      }
      case 'disposed':
        break;
      default: {
        phase satisfies never;
      }
    }
    setAiThinking(false);
  };

  const resetTurnSeq = () => {
    aiTurnSeq = 0;
  };

  onCleanup(() => {
    aiReqSeq += 1;
    const prev = phase;
    phase = { kind: 'disposed' };
    if (prev.kind === 'scheduled') {
      window.clearTimeout(prev.timerId);
    } else if (prev.kind === 'thinking') {
      prev.controller.abort();
    }
  });

  const stepAiOnce = async () => {
    if (phase.kind === 'thinking' || phase.kind === 'disposed') return;
    if (options.interactionMode().kind !== 'live-ai') return;

    const curr = options.getLatestState();
    const actorIdx = getActingPlayerIndex(curr);
    const actor = actorIdx >= 0 ? curr.players[actorIdx] : null;
    if (!actor || actor.control === 'human' || curr.phase.kind === 'game-over') return;

    if (phase.kind === 'scheduled') {
      window.clearTimeout(phase.timerId);
    }

    const reqSeq = ++aiReqSeq;
    const controller = new AbortController();
    phase = { kind: 'thinking', reqSeq, controller, state: curr };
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
      const after = currentPhase();
      if (after.kind !== 'thinking' || after.reqSeq !== reqSeq || controller.signal.aborted) {
        return;
      }
      if (options.getLatestState() !== curr) return;
      phase = { kind: 'idle' };
      setAiThinking(false);
      options.dispatch(res.action);
    } catch (err: unknown) {
      const afterErr = currentPhase();
      if (
        afterErr.kind === 'disposed' ||
        aiReqSeq !== reqSeq ||
        controller.signal.aborted ||
        isAbortError(err)
      ) {
        return;
      }
      options.onError(err instanceof Error ? err.message : String(err));
    } finally {
      const afterFinally = currentPhase();
      if (afterFinally.kind === 'thinking' && afterFinally.reqSeq === reqSeq) {
        phase = { kind: 'idle' };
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
      mode: options.interactionMode(),
      speed: options.aiSpeed(),
      howToOpen: options.pausedByModal(),
    }),
    ({ curr, mode, speed, howToOpen }) => {
      if (mode.kind !== 'live-ai' || howToOpen || speed === 'paused') {
        cancelInFlightAi();
        return undefined;
      }
      if (phase.kind === 'thinking') {
        if (phase.state === curr) {
          return undefined;
        }
        cancelInFlightAi();
      }
      if (phase.kind === 'scheduled') {
        window.clearTimeout(phase.timerId);
        phase = { kind: 'idle' };
      }
      if (phase.kind !== 'idle') {
        return undefined;
      }
      const timerId = window.setTimeout(() => {
        if (phase.kind === 'scheduled' && phase.timerId === timerId) {
          phase = { kind: 'idle' };
        }
        void stepAiOnce();
      }, SPEED_MS[speed]);
      phase = { kind: 'scheduled', timerId };
      return () => {
        if (phase.kind === 'scheduled' && phase.timerId === timerId) {
          window.clearTimeout(timerId);
          phase = { kind: 'idle' };
        }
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
