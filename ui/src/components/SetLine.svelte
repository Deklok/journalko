<script lang="ts">
  import { lineOf } from '../lib/momentum';
  import type { Tile } from '../lib/types';
  import GameTile from './GameTile.svelte';
  import MomentumLine from './MomentumLine.svelte';

  // `whole`: the WHOLE SET tile (Home's live set has no board to switch, so it leaves it out).
  let {
    tiles,
    scope,
    onscope,
    whole = true,
  }: { tiles: Tile[]; scope: number; onscope: (scope: number) => void; whole?: boolean } = $props();

  let line = $derived(lineOf(tiles));

  // A live set starts at its newest game, and a refresh without a new one leaves the strip where it was scrolled.
  let strip: HTMLElement;
  let games = $derived(tiles.length);
  $effect(() => {
    if (!whole && games > 0) strip.scrollLeft = strip.scrollWidth;
  });
</script>

<div class="wrap" bind:this={strip}>
  <div class="grid" class:nowhole={!whole} style:--games={Math.max(tiles.length, 1)}>
    <div class="line"><MomentumLine {line} size="set" slots={tiles.length} /></div>
    {#if whole}<GameTile tile={null} picked={scope === 0} onpick={() => onscope(0)} />{/if}
    {#each tiles as tile, i (i)}
      <GameTile {tile} picked={scope === i + 1} onpick={() => onscope(i + 1)} />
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
</style>
