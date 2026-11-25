import { describe, expect, it } from 'vitest';
import { latest } from './latest';

describe('latest', () => {
  it('the newest start is current', () => {
    const l = latest();
    expect(l.start()()).toBe(true);
  });

  it('an older start is no longer current', () => {
    const l = latest();
    const first = l.start();
    const second = l.start();
    expect(first()).toBe(false);
    expect(second()).toBe(true);
  });

  it('nothing is current after stop', () => {
    const l = latest();
    const a = l.start();
    l.stop();
    expect(a()).toBe(false);
    expect(l.start()()).toBe(true);
  });
});
