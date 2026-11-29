<script lang="ts">
  import { t as w } from '../lib/i18n/lang.svelte';
  import { tooltip } from '../lib/tooltip.svelte';
  import { lineOf } from '../lib/momentum';
  import type { Tile } from '../lib/types';
  import MomentumLine from './MomentumLine.svelte';

  // The set's momentum line over one tile per game. The tiles pick what the board shows: the
  // whole set, or one game. Each segment of the line sits over its game's tile.
  // `whole`: the WHOLE SET tile (Home's live set has no board to switch, so it leaves it out).
  let {
    tiles,
    scope,
    onscope,
    whole = true,
  }: { tiles: Tile[]; scope: number; onscope: (scope: number) => void; whole?: boolean } = $props();

  // A game still being played has its column but no segment yet.
  let played = $derived(tiles.length > 0 && tiles[tiles.length - 1].state === 'running' ? tiles.slice(0, -1) : tiles);
  let line = $derived(lineOf(played));

  function kind(t: Tile): string {
    if (t.state === 'running' || t.state === 'pending') return 'gold';
    if (t.state === 'recorded' && t.won === true) return 'won';
    if (t.state === 'recorded' && t.won === false) return 'lost';
    return 'grey';
  }

  function second(t: Tile): string {
    if (t.state === 'recorded') return t.rounds ?? '';
    if (t.state === 'running') return w().tileNow;
    if (t.state === 'pending') return '…';
    if (t.state === 'logonly') return w().tileNoStats;
    return w().tileUnread;
  }
</script>

<div class="wrap">
  <div class="grid" class:nowhole={!whole} style:--games={Math.max(tiles.length, 1)}>
    <div class="line"><MomentumLine {line} size="set" slots={tiles.length} /></div>
    {#if whole}<button class="t all" class:sel={scope === 0} aria-pressed={scope === 0} onclick={() => onscope(0)}>
        <small>{w().wholeSmall}</small><b>{w().wholeBig}</b>
      </button>{/if}
    {#each tiles as t, i (i)}
      <button
        class="t {kind(t)}"
        class:sel={scope === i + 1}
        aria-pressed={scope === i + 1}
        use:tooltip={t.swap ? w().tileSwap(t.label) : t.label}
        onclick={() => onscope(i + 1)}
      >
        {#if t.swap}<span class="swp">⇄</span>{/if}
        <small>{t.label}</small><b>{second(t)}</b>
      </button>
    {/each}
  </div>
</div>

<style>
  .wrap {
    overflow-x: auto;
    margin: 0 0 16px;
    padding: 4px 6px 4px 0;
    background: var(--panel);
  }
  .grid {
    display: grid;
    /* The whole-set tile is never narrower than its two words (SET COMPLETO); game columns never go
       under 34 px, and past that the line and the tiles scroll sideways together. */
    grid-template-columns: minmax(max-content, 1.2fr) repeat(var(--games), minmax(34px, 1fr));
    column-gap: 3px;
    row-gap: 4px;
    min-width: 0;
  }
  .line {
    grid-column: 2 / -1;
    padding-top: 2px;
  }
  .grid.nowhole {
    grid-template-columns: repeat(var(--games), minmax(34px, 1fr));
  }
  .grid.nowhole .line {
    grid-column: 1 / -1;
  }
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
