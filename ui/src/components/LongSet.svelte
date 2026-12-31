<script lang="ts">
  import { t as w } from '../lib/i18n/lang.svelte';
  import { lineOf } from '../lib/momentum';
  import { phone } from '../lib/phone.svelte';
  import type { Board, HeaderPlayer, MatchUp, SetDetail } from '../lib/types';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';
  import GameTile from './GameTile.svelte';
  import MomentumLine from './MomentumLine.svelte';
  import WinLoss from './WinLoss.svelte';

  let {
    tiles,
    notes,
    matchUps,
    scope,
    onscope,
  }: Pick<SetDetail, 'tiles' | 'notes'> & { matchUps: MatchUp[]; scope: number; onscope: (scope: number) => void } = $props();

  let cuts = $derived(matchUps.slice(1).map((m) => m.from - 1));
  let size: 'xs' | 'md' = $derived(phone.current ? 'xs' : 'md');

  const faces = (side: HeaderPlayer[]) => side.flatMap((p) => p.faces);
  const team = (side: HeaderPlayer[]) => faces(side).map((face) => face.slug).sort().join();
  // Only a fuse changed since the row above: the faces alone would show the same teams twice.
  const sameFaces = (a: Board | null | undefined, b: Board) => !!a && team(a.me) === team(b.me) && team(a.them) === team(b.them);
</script>

{#snippet side(players: HeaderPlayer[], of: 'me' | 'them')}
  <span class="team">{#each faces(players) as face}<Face {face} {size} side={of} />{/each}</span>
{/snippet}

{#snippet whole(one: boolean)}
  <button class="whole" class:one class:sel={scope === 0} aria-pressed={scope === 0} onclick={() => onscope(0)}>{w().wholeSet}</button>
{/snippet}

<div class="long">
  <div class="chart"><MomentumLine line={lineOf(tiles)} size="long" slots={tiles.length} {cuts} /></div>
  {#if matchUps.length > 1}{@render whole(false)}{/if}
  {#each matchUps as { from, to, board }, i (from)}
    <div class="row" class:sel={board && scope === -from}>
      {#if board}
        <button class="teams" aria-pressed={scope === -from} onclick={() => onscope(-from)}>
          {@render side(board.me, 'me')}
          <span class="vs">{w().vs}</span>
          {@render side(board.them, 'them')}
          <b><WinLoss value={board.score.join('-')} /></b>
          {#if sameFaces(matchUps[i - 1]?.board, board)}
            <span class="fuses">{#each [board.me, board.them] as players}<Fuse name={players.find((p) => p.fuse)?.fuse ?? ''} />{/each}</span>
          {/if}
        </button>
      {:else}
        {@render whole(true)}
      {/if}
      <div class="games">
        {#each tiles.slice(from - 1, to) as tile, k (k)}
          {@const n = from + k}
          <GameTile {tile} brief note={notes[n]} picked={scope === n} onpick={() => onscope(n)} />
        {/each}
      </div>
    </div>
  {/each}
</div>

<style>
  .long {
    margin: 0 0 18px;
  }
  .chart {
    padding: 8px 10px 8px 6px;
    background: var(--panel);
  }
  button {
    border: 0;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -3px;
  }
  .whole {
    display: block;
    width: 100%;
    box-sizing: border-box;
    margin-top: 4px;
    padding: 7px;
    background: var(--panel);
    color: var(--dim);
    font: italic 700 13px var(--disp);
    letter-spacing: 0.12em;
  }
  .whole.one {
    margin: 0;
    padding: 10px 12px;
    background: none;
    box-shadow: inset 0 0 0 1px var(--line);
    letter-spacing: 0.1em;
  }
  .whole:hover {
    color: var(--txt);
  }
  .whole.sel {
    box-shadow: inset 0 0 0 2px var(--lime);
    color: var(--lime);
  }
  .row {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 14px;
    margin-top: 4px;
    padding: 6px 10px 6px 6px;
    background: var(--panel);
  }
  .row.sel {
    box-shadow: inset 0 0 0 2px var(--lime);
  }
  .teams {
    /* Two faces wide, so the scores and the games line up when a team has one. */
    --team: 88px;
    display: grid;
    grid-template-columns: var(--team) auto var(--team) minmax(74px, auto);
    align-items: center;
    gap: 4px 8px;
    padding: 0;
    background: none;
  }
  .teams:hover {
    filter: brightness(1.15);
  }
  .team {
    display: flex;
    gap: 4px;
  }
  .vs {
    color: var(--dim);
    font: italic 700 12px var(--disp);
  }
  .teams b {
    color: var(--dim);
    font: italic 700 28px/1 var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
    text-align: center;
  }
  .fuses {
    grid-column: 1 / 4;
    display: flex;
    justify-content: space-between;
    gap: 8px;
    --fuse: 9px;
  }
  .fuses :global(.fuse) {
    gap: 4px;
    margin: 0;
    letter-spacing: 0.04em;
  }
  .fuses :global(img) {
    width: 16px;
    height: 16px;
  }
  .games {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(34px, 1fr));
    gap: 3px;
  }
  :global(html.phone) .row {
    grid-template-columns: minmax(0, 1fr);
    gap: 6px;
    padding: 8px;
  }
  :global(html.phone) .teams {
    --team: 56px;
    grid-template-columns: var(--team) auto var(--team) minmax(0, 1fr);
  }
  :global(html.phone) .teams b {
    text-align: right;
  }
  :global(html.phone) .fuses {
    grid-column: 1 / -1;
    justify-content: flex-start;
    gap: 14px;
  }
  :global(html.phone) .games :global(.t) {
    height: 40px;
  }
</style>
