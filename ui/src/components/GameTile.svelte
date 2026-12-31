<script lang="ts">
  import { t as w } from '../lib/i18n/lang.svelte';
  import { tooltip } from '../lib/tooltip.svelte';
  import type { Tile } from '../lib/types';

  // `tile` null: the WHOLE SET tile. `brief`: in a long set, where a tile has room for a sign alone, and a swap needs
  // no mark because its row ends there. `note` is what the sign stands for.
  let {
    tile,
    picked,
    onpick,
    brief = false,
    note = null,
  }: { tile: Tile | null; picked: boolean; onpick: () => void; brief?: boolean; note?: string | null } = $props();

  let swap = $derived(tile?.swap && !brief);
  let label = $derived(tile && (note ? `${tile.label}: ${note}` : swap ? w().tileSwap(tile.label) : tile.label));

  function kind(t: Tile): string {
    if (t.state === 'running' || t.state === 'pending') return 'gold';
    if (t.state === 'recorded' && t.won === true) return 'won';
    if (t.state === 'recorded' && t.won === false) return 'lost';
    return 'grey';
  }

  function second(t: Tile): string {
    if (t.state === 'recorded') return t.rounds ?? '';
    if (t.state === 'running') return brief ? '●' : w().tileNow;
    if (t.state === 'pending') return '…';
    if (brief) return '–';
    if (t.state === 'logonly') return w().tileNoStats;
    return w().tileUnread;
  }
</script>

<button
  class="t {tile ? kind(tile) : 'all'}"
  class:sel={picked}
  aria-pressed={picked}
  aria-label={note ? label : null}
  use:tooltip={label}
  onclick={onpick}
>
  {#if tile}
    {#if swap}<span class="swp">⇄</span>{/if}
    <small>{tile.label}</small><b>{second(tile)}</b>
  {:else}
    <small>{w().wholeSmall}</small><b>{w().wholeBig}</b>
  {/if}
</button>

<style>
  .t {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    min-width: 0;
    height: 36px;
    box-sizing: border-box;
    padding: 0 2px;
    border: 0;
    background: var(--panel2);
    color: var(--txt);
    cursor: pointer;
    font: inherit;
    overflow: hidden;
  }
  .t small {
    font: italic 700 9px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    opacity: 0.8;
    white-space: nowrap;
  }
  .t b {
    /* The italic's last glyph leans past its box: the padding keeps it inside the clip. */
    padding: 0 0.2em;
    box-sizing: border-box;
    font: italic 700 14px/1.05 var(--disp);
    font-stretch: 75%;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 100%;
  }
  .t.won {
    background: linear-gradient(180deg, #5d7a1e, #3b5212);
  }
  .t.lost {
    background: linear-gradient(180deg, #8a1f2a, #5c1219);
  }
  .t.gold {
    background: transparent;
    box-shadow: inset 0 0 0 2px var(--gold);
    color: var(--gold);
  }
  .t.grey {
    color: var(--dim);
  }
  .t.grey b {
    font: 600 10px var(--font);
  }
  .t.all {
    background: transparent;
    box-shadow: inset 0 0 0 1px var(--line);
    color: var(--dim);
  }
  .t.all b {
    font-size: 13px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .t:hover {
    filter: brightness(1.15);
  }
  .t:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -3px;
  }
  .t.sel {
    box-shadow: inset 0 0 0 2px var(--lime);
    color: var(--txt);
  }
  .t.all.sel {
    color: var(--lime);
  }
  .swp {
    position: absolute;
    top: 1px;
    right: 3px;
    color: var(--gold);
    font: 700 10px var(--disp);
  }
</style>
