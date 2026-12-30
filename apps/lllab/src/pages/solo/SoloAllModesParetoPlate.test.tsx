import { render } from '@solidjs/web';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { LiveSharedBoxPortfolio, SoloConfigEntry } from '~/lib/domain/solo';
import { SoloAllModesParetoPlate } from './SoloAllModesParetoPlate';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof SoloAllModesParetoPlate>) {
  const host = document.createElement('div');
  document.body.append(host);
  const dispose = render(view, host);
  disposers.push(() => {
    dispose();
    host.remove();
  });
  return host;
}

afterEach(() => {
  while (disposers.length > 0) {
    disposers.pop()?.();
  }
});

vi.mock('~/lib/components/EChart', () => ({
  EChart: (props: { ariaLabel: string }) => <div data-testid="mock-echart">{props.ariaLabel}</div>,
}));

const CONFIGS: SoloConfigEntry[] = [
  {
    configId: 'sh-1',
    archetype: 'shadow-hunt',
    label: 'v7-shadow/champ',
    isControl: false,
    commonAxes: [],
    score: {
      total: 88.2,
      sk: 85,
      dr: 84,
      tn: 95,
      ae: 89,
      sf: 81,
      mn: 92,
      passPhase0: true,
      notes: '',
    },
    tiers: [],
    liveAudience: {
      profileTier: 'az',
      soloBgg: 7.58,
      soloBestPct: 60,
      soloRecPct: 32,
      soloNotRecPct: 8,
      puzzleTacticianBgg: 7.95,
      briskLunchbreakBgg: 7.54,
      automaSkepticBgg: 6.81,
      bounceFlags: [],
      baseMpBgg: 7.4,
      combinedBoxBgg: 7.45,
      soloUpliftDelta: 0.05,
      recommended1POnBox: true,
    },
  },
];

const SINGLE_ONLY_PORTFOLIO: LiveSharedBoxPortfolio = {
  baseMpBgg: 7.4,
  soloVoterShare: 0.22,
  pairRulesOverheadBgg: 0.06,
  candidatesEvaluated: 1,
  bestSingle: {
    configId: 'sh-1',
    archetype: 'shadow-hunt',
    label: 'v7-shadow/champ',
    soloBgg: 7.58,
    combinedBoxBgg: 7.45,
    soloUpliftDelta: 0.05,
  },
  bestPair: null,
};

describe('SoloAllModesParetoPlate', () => {
  it('renders single-mode fallback when bestPair is null and triggers Inspect click', () => {
    const onSelectConfig = vi.fn();
    const host = mount(() => (
      <SoloAllModesParetoPlate
        configs={CONFIGS}
        selectedConfigId="sh-1"
        portfolio={SINGLE_ONLY_PORTFOLIO}
        onSelectConfig={onSelectConfig}
      />
    ));

    expect(host.querySelector('#solo-all-modes-pareto')).toBeTruthy();
    expect(host.textContent).toContain('At least 2 distinct solo modes are needed');
    const inspectBtn = [...host.querySelectorAll('button')].find((b) =>
      b.textContent?.includes('Inspect Shadow Hunt'),
    );
    expect(inspectBtn).toBeTruthy();
    inspectBtn?.click();
    expect(onSelectConfig).toHaveBeenCalledWith('sh-1');
  });

  it('renders both pair Inspect buttons and invokes callbacks for each mode', () => {
    const onSelectConfig = vi.fn();
    const pairPortfolio: LiveSharedBoxPortfolio = {
      ...SINGLE_ONLY_PORTFOLIO,
      candidatesEvaluated: 2,
      bestPair: {
        firstConfigId: 'pt-1',
        secondConfigId: 'sh-1',
        firstArchetype: 'patron-tour',
        secondArchetype: 'shadow-hunt',
        firstLabel: 'v7-patron/a',
        secondLabel: 'v7-shadow/champ',
        envelopeSoloBgg: 7.62,
        pairSoloBgg: 7.56,
        pairCombinedBoxBgg: 7.44,
        pairSoloUpliftDelta: 0.04,
        pairIncrementalUplift: -0.02,
        pairRulesOverheadBgg: 0.06,
        recommendedTwoModes: false,
      },
    };
    const host = mount(() => (
      <SoloAllModesParetoPlate
        configs={CONFIGS}
        selectedConfigId="sh-1"
        portfolio={pairPortfolio}
        onSelectConfig={onSelectConfig}
      />
    ));

    const buttons = [...host.querySelectorAll('button')];
    const tourBtn = buttons.find((b) => b.textContent?.includes('Inspect The Grand Tour'));
    expect(tourBtn).toBeTruthy();
    tourBtn?.click();
    expect(onSelectConfig).toHaveBeenCalledWith('pt-1');
  });

  it('renders concise Per-Seed or Canonical deckMode badges and omits when empty', () => {
    const perSeedHost = mount(() => (
      <SoloAllModesParetoPlate
        configs={CONFIGS}
        selectedConfigId="sh-1"
        portfolio={SINGLE_ONLY_PORTFOLIO}
        deckMode="per-seed"
        onSelectConfig={vi.fn()}
      />
    ));
    expect(perSeedHost.textContent).toContain('Per-Seed');

    const canonicalHost = mount(() => (
      <SoloAllModesParetoPlate
        configs={CONFIGS}
        selectedConfigId="sh-1"
        portfolio={SINGLE_ONLY_PORTFOLIO}
        deckMode="canonical"
        onSelectConfig={vi.fn()}
      />
    ));
    expect(canonicalHost.textContent).toContain('Canonical');

    const blankHost = mount(() => (
      <SoloAllModesParetoPlate
        configs={CONFIGS}
        selectedConfigId="sh-1"
        portfolio={SINGLE_ONLY_PORTFOLIO}
        deckMode="   "
        onSelectConfig={vi.fn()}
      />
    ));
    expect(blankHost.textContent).not.toContain('Per-Seed');
    expect(blankHost.textContent).not.toContain('Canonical');
  });
});
