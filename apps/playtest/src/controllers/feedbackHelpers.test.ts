import { createRuleset } from '@lablife/engine';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PLAYTEST_CANONICAL_RULESET } from '../lockedRulesetAxes';
import {
  buildRuleDiffRows,
  saveReplayWithFeedback,
  validatePlaytestFeedbackDraft,
} from './feedbackHelpers';

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('buildRuleDiffRows', () => {
  it('returns empty rows for canonical and human-readable labels for modified axes', () => {
    expect(buildRuleDiffRows(PLAYTEST_CANONICAL_RULESET)).toEqual([]);

    const custom = createRuleset({
      ...PLAYTEST_CANONICAL_RULESET,
      marketMode: 'open3',
      midStridePlay: true,
      matchPoints: 4,
      greedChainLimit: 2,
      disabledPowers: ['lust'],
    });
    const rows = buildRuleDiffRows(custom);
    const byKey = new Map(rows.map((r) => [r.key, r]));

    expect(byKey.get('marketMode')?.activeValue).toContain('Open');
    expect(byKey.get('midStridePlay')).toMatchObject({
      canonicalValue: 'Off',
      activeValue: 'Enabled',
    });
    expect(byKey.get('matchPoints')?.activeValue).toContain('4');
    expect(byKey.get('greedChainLimit')?.activeValue).toContain('2');
    expect(byKey.get('disabledPowers')?.activeValue).toBe('lust');
  });
});

describe('validatePlaytestFeedbackDraft & saveReplayWithFeedback', () => {
  it('rejects out-of-range ratings and oversized notes', () => {
    expect(
      validatePlaytestFeedbackDraft({
        funRating: 0,
        tensionRating: 3,
        clarityRating: 4,
        notes: '',
      }),
    ).toBeTruthy();

    expect(
      validatePlaytestFeedbackDraft({
        funRating: 4,
        tensionRating: 5,
        clarityRating: 4,
        notes: 'a'.repeat(2001),
      }),
    ).toBeTruthy();

    expect(
      validatePlaytestFeedbackDraft({
        funRating: 5,
        tensionRating: 4,
        clarityRating: 5,
        notes: 'Sharp tension.',
      }),
    ).toBeNull();
  });

  it('posts replay once when absent and puts feedback to /api/replays/:id/feedback', async () => {
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(JSON.stringify({ id: 'rpl-abc123' }), { status: 201 }))
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({ replayId: 'rpl-abc123', updatedAt: '2026-12-29T18:00:00Z' }),
          { status: 200 },
        ),
      );
    vi.stubGlobal('fetch', fetchMock);

    const outcome = await saveReplayWithFeedback({
      seed: 'fb-seed-1',
      existingReplayId: null,
      getReplayJson: () => '{"seed":"fb-seed-1","actions":[]}',
      draft: { funRating: 5, tensionRating: 4, clarityRating: 4, notes: '  Great pace.  ' },
      rulesetSummary: 'Kit 1 · 1 custom',
      urlSearch: '?mk=open-3',
    });

    expect(outcome).toEqual({ ok: true, mode: 'server', replayId: 'rpl-abc123' });
    expect(fetchMock).toHaveBeenCalledTimes(2);
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/replays');
    expect(fetchMock.mock.calls[1]?.[0]).toBe('/api/replays/rpl-abc123/feedback');
    expect(fetchMock.mock.calls[1]?.[1]?.method).toBe('PUT');
    const putBody = fetchMock.mock.calls[1]?.[1]?.body;
    expect(typeof putBody).toBe('string');
    expect(JSON.parse(typeof putBody === 'string' ? putBody : '{}')).toMatchObject({
      funRating: 5,
      tensionRating: 4,
      clarityRating: 4,
      notes: 'Great pace.',
    });
  });

  it('reuses existingReplayId without re-posting /api/replays and falls back to enriched JSON download offline', async () => {
    const fetchMock = vi.fn<typeof fetch>().mockRejectedValueOnce(new Error('offline'));
    const clickSpy = vi.fn();
    vi.stubGlobal('fetch', fetchMock);
    vi.stubGlobal('URL', {
      createObjectURL: () => 'blob:mock',
      revokeObjectURL: vi.fn(),
    });
    vi.stubGlobal('document', {
      createElement: () => ({ href: '', download: '', click: clickSpy }),
    });

    const outcome = await saveReplayWithFeedback({
      seed: 'fb-offline',
      existingReplayId: 'rpl-existing',
      getReplayJson: () => '{"seed":"fb-offline","actions":[]}',
      draft: { funRating: 3, tensionRating: 4, clarityRating: 2, notes: 'Offline note' },
      rulesetSummary: 'Canonical rules',
      urlSearch: '?seed=fb-offline',
    });

    expect(fetchMock).toHaveBeenCalledTimes(1);
    expect(fetchMock.mock.calls[0]?.[0]).toBe('/api/replays/rpl-existing/feedback');
    expect(outcome).toEqual({ ok: true, mode: 'download', replayId: 'rpl-existing' });
    expect(clickSpy).toHaveBeenCalledTimes(1);
  });

  it('falls back to sanitized offline download on invalid 200 response bodies and handles malformed replay JSON cleanly', async () => {
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(new Response(JSON.stringify({ id: 'rpl-abc' }), { status: 201 }))
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ replayId: 'rpl-mismatch', updatedAt: '2026-12-29' }), {
          status: 200,
        }),
      );
    const createdAnchor = { href: '', download: '', click: vi.fn() };
    vi.stubGlobal('fetch', fetchMock);
    vi.stubGlobal('URL', {
      createObjectURL: () => 'blob:mock',
      revokeObjectURL: vi.fn(),
    });
    vi.stubGlobal('document', {
      createElement: () => createdAnchor,
    });

    const mismatchOutcome = await saveReplayWithFeedback({
      seed: '../bad seed/??',
      existingReplayId: null,
      getReplayJson: () => '{"seed":"safe","actions":[]}',
      draft: { funRating: 4, tensionRating: 4, clarityRating: 4, notes: 'Mismatch check' },
      rulesetSummary: 'Canonical rules',
      urlSearch: 'no-leading-qmark',
    });
    expect(mismatchOutcome).toEqual({ ok: true, mode: 'download', replayId: 'rpl-abc' });
    expect(createdAnchor.download).toBe('lablife-playtest-bad_seed.json');
    expect(createdAnchor.click).toHaveBeenCalledTimes(1);

    // HTML 200 fallback on POST /api/replays also triggers safe offline export
    fetchMock.mockResolvedValueOnce(
      new Response('<!doctype html><html></html>', {
        status: 200,
        headers: { 'Content-Type': 'text/html' },
      }),
    );
    const htmlOutcome = await saveReplayWithFeedback({
      seed: 'html-fallback',
      existingReplayId: null,
      getReplayJson: () => '{"seed":"html-fallback","actions":[]}',
      draft: { funRating: 4, tensionRating: 4, clarityRating: 4, notes: 'HTML check' },
      rulesetSummary: 'Canonical rules',
      urlSearch: '?seed=html-fallback',
    });
    expect(htmlOutcome).toEqual({ ok: true, mode: 'download', replayId: null });

    // Malformed canonicalJson during offline export returns { ok: false, error } instead of throwing
    fetchMock.mockRejectedValueOnce(new Error('offline'));
    const badJsonOutcome = await saveReplayWithFeedback({
      seed: 'bad-json',
      existingReplayId: null,
      getReplayJson: () => '{not-json',
      draft: { funRating: 3, tensionRating: 3, clarityRating: 3, notes: '' },
      rulesetSummary: '',
      urlSearch: '',
    });
    expect(badJsonOutcome.ok).toBe(false);
  });

  it('returns error when validation or replay serialization fails', async () => {
    const invalid = await saveReplayWithFeedback({
      seed: 's',
      existingReplayId: null,
      getReplayJson: () => '{}',
      draft: { funRating: 6, tensionRating: 3, clarityRating: 3, notes: '' },
      rulesetSummary: '',
      urlSearch: '',
    });
    expect(invalid.ok).toBe(false);

    const brokenJson = await saveReplayWithFeedback({
      seed: 's',
      existingReplayId: null,
      getReplayJson: () => {
        throw new Error('session disposed');
      },
      draft: { funRating: 3, tensionRating: 3, clarityRating: 3, notes: '' },
      rulesetSummary: '',
      urlSearch: '',
    });
    expect(brokenJson).toEqual({ ok: false, error: 'session disposed' });
  });
});
