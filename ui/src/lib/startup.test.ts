import { describe, expect, it } from 'vitest';
import { showNotice, turnOff } from './startup';

describe('startup notice', () => {
  it('the_notice_shows_only_when_asked', () => {
    expect(showNotice({ available: true, on: true, notice: true })).toBe(true);
    expect(showNotice({ available: true, on: true, notice: false })).toBe(false);
    expect(showNotice({ available: false, on: false, notice: false })).toBe(false);
    // A copy that is not placed never shows it, whatever else the view says.
    expect(showNotice({ available: false, on: true, notice: true })).toBe(false);
    // Not answered yet, or the answer failed.
    expect(showNotice(null)).toBe(false);
  });
});

describe('turn off', () => {
  const on = { available: true, on: true, notice: true };
  const off = { available: true, on: false, notice: false };

  it('dismisses the notice once the switch is off', async () => {
    const calls: string[] = [];
    const view = await turnOff(
      async () => (calls.push('set'), off),
      async () => (calls.push('dismiss'), off),
    );
    expect(calls).toEqual(['set', 'dismiss']);
    expect(view).toEqual(off);
  });

  it('keeps the notice when the switch is still on', async () => {
    const calls: string[] = [];
    const view = await turnOff(
      async () => (calls.push('set'), on),
      async () => (calls.push('dismiss'), off),
    );
    expect(calls).toEqual(['set']);
    expect(view).toEqual(on);
  });
});
