import { describe, expect, it } from 'vitest';
import { escapeHtml } from './html';

describe('escapeHtml', () => {
  it('escapes all HTML metacharacters to neutralize XSS payloads', () => {
    expect(escapeHtml('<img src=x onerror=alert(1)>')).toBe('&lt;img src=x onerror=alert(1)&gt;');
    expect(escapeHtml(`A & B "quoted" 'single'`)).toBe(
      'A &amp; B &quot;quoted&quot; &#39;single&#39;',
    );
    expect(escapeHtml('plain label 123')).toBe('plain label 123');
  });
});
