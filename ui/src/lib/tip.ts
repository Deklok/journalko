// Pure part of the tooltip: box placement and which right clicks keep the menu. The action and shared state: tooltip.svelte.ts.

export const TIP_DELAY_MS = 120;

const GAP = 6;
const EDGE = 4;

export type Anchor = { left: number; top: number; width: number; height: number };

export function placeTip(
  anchor: Anchor,
  box: { w: number; h: number },
  view: { w: number; h: number },
): { x: number; y: number; below: boolean } {
  const centred = anchor.left + anchor.width / 2 - box.w / 2;
  const x = Math.max(EDGE, Math.min(centred, view.w - box.w - EDGE));
  const above = anchor.top - GAP - box.h;
  if (above >= EDGE) return { x, y: above, below: false };
  return { x, y: anchor.top + anchor.height + GAP, below: true };
}

const TEXT_INPUTS = new Set(['text', 'search', 'email', 'url', 'tel', 'password', 'number', '']);

/** The release build turns the WebView's right-click menu off, except in text fields (copy and paste). */
export function contextMenuAllowed(target: EventTarget | null): boolean {
  if (!target || typeof target !== 'object') return false;
  const el = target as { tagName?: string; isContentEditable?: boolean; type?: string };
  if (el.isContentEditable) return true;
  if (el.tagName === 'TEXTAREA') return true;
  if (el.tagName === 'INPUT') return TEXT_INPUTS.has((el.type ?? '').toLowerCase());
  return false;
}
