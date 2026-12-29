import { render } from '@solidjs/web';
import { flush } from 'solid-js';
import { afterEach, describe, expect, it, vi } from 'vitest';
import { PlaytestFeedbackModal } from './PlaytestFeedbackModal';

const disposers: (() => void)[] = [];

function mount(view: () => ReturnType<typeof PlaytestFeedbackModal>) {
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

    mount(() => (
      <PlaytestFeedbackModal
        open={true}
        seed="fb-modal-seed"
        activeRulesSummary="Kit 1 · 1 custom"
        existingReplayId={null}
        getReplayJson={() => '{"seed":"fb-modal-seed","actions":[]}'}
        onSavedReplayId={onSavedReplayId}
        onClose={onClose}
      />
    ));

    const form = document.querySelector<HTMLFormElement>('form');
    expect(form).not.toBeNull();

    // Submitting without ratings triggers accessible inline validation
    form?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    flush();
    expect(document.querySelector('[role="alert"]')?.textContent).toContain('Pick a 1–5 rating');

    // Select all 3 dimensions + type note
    document.querySelector<HTMLButtonElement>('button[aria-label="Fun 5 out of 5"]')?.click();
    document.querySelector<HTMLButtonElement>('button[aria-label="Tension 4 out of 5"]')?.click();
    document.querySelector<HTMLButtonElement>('button[aria-label="Clarity 5 out of 5"]')?.click();
    const textarea = document.querySelector<HTMLTextAreaElement>('#playtest-feedback-notes');
    if (textarea) {
      textarea.value = 'Super readable choices.';
      textarea.dispatchEvent(new Event('input', { bubbles: true }));
    }
    flush();

    form?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await vi.waitFor(() => {
      flush();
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
    const host = document.createElement('div');
    document.body.append(host);
    const dispose = render(
      () => (
        <PlaytestFeedbackModal
          open={true}
          seed="old-seed"
          activeRulesSummary="Canonical rules"
          existingReplayId={null}
          getReplayJson={() => '{"seed":"old-seed","actions":[]}'}
          onSavedReplayId={onSavedReplayId}
          onClose={vi.fn()}
        />
      ),
      host,
    );

    document.querySelector<HTMLButtonElement>('button[aria-label="Fun 4 out of 5"]')?.click();
    document.querySelector<HTMLButtonElement>('button[aria-label="Tension 4 out of 5"]')?.click();
    document.querySelector<HTMLButtonElement>('button[aria-label="Clarity 4 out of 5"]')?.click();
    flush();

    document
      .querySelector<HTMLFormElement>('form')
      ?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));

    // Unmount modal before fetch resolves
    dispose();
    host.remove();

    resolveReplay(new Response(JSON.stringify({ id: 'rpl-stale' }), { status: 201 }));
    await Promise.resolve();
    await Promise.resolve();
    await Promise.resolve();

    expect(onSavedReplayId).not.toHaveBeenCalled();
  });
});
