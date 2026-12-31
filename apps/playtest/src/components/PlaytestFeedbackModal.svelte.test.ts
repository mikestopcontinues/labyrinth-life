import { flushSync, mount, unmount } from 'svelte';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { createMountRegistry } from '../test/mount';
import PlaytestFeedbackModal from './PlaytestFeedbackModal.svelte';

const registry = createMountRegistry();

afterEach(() => {
  registry.flushAll();
  vi.unstubAllGlobals();
});

describe('PlaytestFeedbackModal', () => {
  it('validates missing ratings, accepts 1-5 selections + notes, and persists via D1 API', async () => {
    window.scrollTo = vi.fn();
    const fetchMock = vi
      .fn<typeof fetch>()
      .mockResolvedValueOnce(
        new Response(JSON.stringify({ id: 'rpl-0011223344556677' }), { status: 201 }),
      )
      .mockResolvedValueOnce(
        new Response(
          JSON.stringify({
            replayId: 'rpl-0011223344556677',
            updatedAt: '2026-12-29T18:00:00Z',
          }),
          { status: 200 },
        ),
      );
    vi.stubGlobal('fetch', fetchMock);

    const onSavedReplayId = vi.fn();
    const onClose = vi.fn();

    const host = registry.mountHost();
    const instance = mount(PlaytestFeedbackModal, {
      target: host,
      props: {
        open: true,
        seed: 'fb-modal-seed',
        activeRulesSummary: 'Kit 1 · 1 custom',
        existingReplayId: null,
        getReplayJson: () => '{"seed":"fb-modal-seed","actions":[]}',
        onSavedReplayId,
        onClose,
      },
    });
    flushSync();
    registry.track(instance, host);

    const form = document.querySelector<HTMLFormElement>('form');
    expect(form).not.toBeNull();

    form?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    flushSync();
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('Pick a 1–5 rating');

    document.querySelector<HTMLButtonElement>('button[aria-label="Fun 5 out of 5"]')?.click();
    document.querySelector<HTMLButtonElement>('button[aria-label="Tension 4 out of 5"]')?.click();
    document.querySelector<HTMLButtonElement>('button[aria-label="Clarity 5 out of 5"]')?.click();
    const textarea = document.querySelector<HTMLTextAreaElement>('#playtest-feedback-notes');
    if (textarea) {
      textarea.value = 'Super readable choices.';
      textarea.dispatchEvent(new Event('input', { bubbles: true }));
    }
    flushSync();

    form?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await vi.waitFor(() => {
      flushSync();
      expect(onSavedReplayId).toHaveBeenCalledWith('rpl-0011223344556677');
    });
    expect(document.querySelector('[role="status"]')?.textContent).toContain(
      'Saved feedback with replay rpl-0011223344556677',
    );
  });

  it('ignores late save completions after unmount so stale callbacks never touch a new match', async () => {
    window.scrollTo = vi.fn();
    let resolveReplay!: (res: Response) => void;
    const fetchMock = vi.fn<typeof fetch>(
      () =>
        new Promise<Response>((resolve) => {
          resolveReplay = resolve;
        }),
    );
    vi.stubGlobal('fetch', fetchMock);

    const onSavedReplayId = vi.fn();
    const host = registry.mountHost();
    const instance = mount(PlaytestFeedbackModal, {
      target: host,
      props: {
        open: true,
        seed: 'old-seed',
        activeRulesSummary: 'Canonical rules',
        existingReplayId: null,
        getReplayJson: () => '{"seed":"old-seed","actions":[]}',
        onSavedReplayId,
        onClose: vi.fn(),
      },
    });
    flushSync();

    document.querySelector<HTMLButtonElement>('button[aria-label="Fun 4 out of 5"]')?.click();
    document.querySelector<HTMLButtonElement>('button[aria-label="Tension 4 out of 5"]')?.click();
    document.querySelector<HTMLButtonElement>('button[aria-label="Clarity 4 out of 5"]')?.click();
    flushSync();

    document
      .querySelector<HTMLFormElement>('form')
      ?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));

    void unmount(instance);
    host.remove();

    resolveReplay(new Response(JSON.stringify({ id: 'rpl-stale' }), { status: 201 }));
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();

    expect(onSavedReplayId).not.toHaveBeenCalled();
  });
});
