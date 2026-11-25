import { describe, expect, it } from 'vitest';
import { contextMenuAllowed, placeTip, TIP_DELAY_MS } from './tip';

const view = { w: 1300, h: 800 };
const box = { w: 120, h: 26 };

describe('where the app tooltip sits', () => {
  it('is centred above the thing hovered', () => {
    const p = placeTip({ left: 500, top: 300, width: 14, height: 14 }, box, view);
    expect(p.x).toBe(500 + 7 - 60);
    expect(p.y).toBe(300 - 6 - 26);
    expect(p.below).toBe(false);
  });
  it('goes below when there is no room above', () => {
    const p = placeTip({ left: 500, top: 10, width: 14, height: 14 }, box, view);
    expect(p.y).toBe(10 + 14 + 6);
    expect(p.below).toBe(true);
  });
  it('never leaves the window on the left or the right', () => {
    expect(placeTip({ left: 2, top: 300, width: 14, height: 14 }, box, view).x).toBe(4);
    expect(placeTip({ left: 1290, top: 300, width: 14, height: 14 }, box, view).x).toBe(1300 - 120 - 4);
  });
  it('shows quickly, unlike the system one', () => {
    expect(TIP_DELAY_MS).toBeLessThanOrEqual(200);
  });
});

describe('the right-click menu', () => {
  const el = (tagName: string, extra: Partial<{ isContentEditable: boolean; type: string }> = {}) =>
    ({ tagName, isContentEditable: false, ...extra }) as unknown as EventTarget;

  it('is kept only in text fields, for copy and paste', () => {
    expect(contextMenuAllowed(el('INPUT', { type: 'text' }))).toBe(true);
    expect(contextMenuAllowed(el('INPUT', { type: 'search' }))).toBe(true);
    expect(contextMenuAllowed(el('TEXTAREA'))).toBe(true);
    expect(contextMenuAllowed(el('DIV', { isContentEditable: true }))).toBe(true);
  });
  it('is off everywhere else', () => {
    expect(contextMenuAllowed(el('DIV'))).toBe(false);
    expect(contextMenuAllowed(el('IMG'))).toBe(false);
    expect(contextMenuAllowed(el('BUTTON'))).toBe(false);
    expect(contextMenuAllowed(el('INPUT', { type: 'checkbox' }))).toBe(false);
    expect(contextMenuAllowed(null)).toBe(false);
  });
});
