// The app's tooltip: `use:tooltip={text}` on any element, one shared box drawn by `Tooltip.svelte` in
// App. Replaces the system `title` tooltip everywhere (it waited about a second and needed a still pointer).
// Elements keep their own accessible names (aria-label, alt, visible text): the box is only for the eye.
import { TIP_DELAY_MS, type Anchor } from './tip';

export const tip: { text: string; anchor: Anchor | null } = $state({ text: '', anchor: null });

let owner: HTMLElement | null = null; // the element the box is showing for
let pending: HTMLElement | null = null; // the element waiting out the delay
let timer: ReturnType<typeof setTimeout> | undefined;

function show(node: HTMLElement, text: string) {
  const r = node.getBoundingClientRect();
  owner = node;
  tip.anchor = { left: r.left, top: r.top, width: r.width, height: r.height };
  tip.text = text;
}

/** Hides the box; given a node, only if the box or the pending delay belongs to it. */
export function hideTip(node?: HTMLElement) {
  if (!node || pending === node) {
    clearTimeout(timer);
    pending = null;
  }
  if (!node || owner === node) {
    owner = null;
    tip.text = '';
    tip.anchor = null;
  }
}

export function tooltip(node: HTMLElement, text: string | null | undefined) {
  let current = text ?? '';
  const enter = () => {
    clearTimeout(timer);
    pending = null;
    if (!current) return;
    pending = node;
    timer = setTimeout(() => {
      pending = null;
      if (node.isConnected) show(node, current);
    }, TIP_DELAY_MS);
  };
  const leave = () => hideTip(node);
  node.addEventListener('pointerenter', enter);
  node.addEventListener('pointerleave', leave);
  node.addEventListener('pointerdown', leave);
  return {
    update(next: string | null | undefined) {
      current = next ?? '';
      if (owner === node) {
        if (current) tip.text = current;
        else hideTip(node);
      }
    },
    destroy() {
      node.removeEventListener('pointerenter', enter);
      node.removeEventListener('pointerleave', leave);
      node.removeEventListener('pointerdown', leave);
      hideTip(node);
    },
  };
}
