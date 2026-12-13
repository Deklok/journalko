<script lang="ts">
  import { t as w } from '../lib/i18n/lang.svelte';
  import { tooltip } from '../lib/tooltip.svelte';
  import type { TeamRow } from '../lib/types';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';
  import Ring from './Ring.svelte';
  import WinLoss from './WinLoss.svelte';

  let {
    teams,
    total,
    all,
    onstar,
    onall,
    onfewer,
  }: {
    teams: TeamRow[];
    total: number;
    all: TeamRow[] | null;
    onstar: (team: string) => void;
    onall: () => void;
    onfewer: () => void;
  } = $props();

  let shown = $derived(all ?? teams);
  const fmt = new Intl.NumberFormat('en-US');
</script>

<section class="teams">
  <div class="head">
    <span class="h">{w().teams} <small>{w().picksMain}</small></span>
    {#if total > teams.length && all === null}
      <button class="all" onclick={onall}><span>{w().allTeams(fmt.format(total))}</span></button>
    {:else if all !== null}
      <button class="all" onclick={onfewer}><span>{w().fewerUp}</span></button>
    {/if}
  </div>
  <div class="list" class:open={all !== null}>
    {#each shown as t (t.team)}
      <div class="row" class:main={t.main}>
        <button
          class="star"
          class:on={t.main}
          aria-pressed={t.main}
          use:tooltip={t.main ? w().yourMainTeam : w().makeMain}
          aria-label={t.main ? w().yourMainTeam : w().makeMain}
          onclick={() => !t.main && onstar(t.team)}>{t.main ? '★' : '☆'}</button
        >
        <span class="faces">{#each t.faces as face, i (i)}<Face {face} size="sm" side="me" />{/each}</span>
        <span class="fuse">{#if t.fuse}<Fuse name={t.fuse} />{/if}</span>
        <span class="num"><small>{w().sets}</small><b><WinLoss value={t.sets} /></b><Ring win={t.setsWin} pct={t.setsPct} what="sets" /></span>
        <span class="num"><b class="g">{t.games}</b><small>{w().gamesLower}</small></span>
        <span class="num rec"><b><WinLoss value={t.gamesRecord} /></b><Ring win={t.gamesWin} pct={t.gamesPct} what="games" /></span>
      </div>
    {/each}
  </div>
</section>

<style>
  .teams {
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    margin-bottom: 6px;
  }
  .h {
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .h small {
    margin-left: 6px;
    letter-spacing: 0;
    text-transform: none;
    font-style: normal;
    font-weight: 400;
  }
  .all {
    all: unset;
    cursor: pointer;
    color: var(--lime);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .list.open {
    max-height: calc(8 * 50px);
    overflow-y: auto;
  }
  .row {
    display: grid;
    grid-template-columns: 22px auto minmax(0, 1fr) auto auto auto;
    align-items: center;
    gap: 12px;
    min-height: 46px;
    padding: 0 12px 0 8px;
    background: var(--panel);
    border-left: 3px solid transparent;
  }
  .row.main {
    border-left-color: var(--gold);
  }
  .star {
    all: unset;
    cursor: pointer;
    color: var(--faint);
    font-size: 15px;
    text-align: center;
  }
  .star.on {
    color: var(--gold);
    cursor: default;
  }
  .star:focus-visible {
    outline: 1px solid var(--txt);
  }
  .faces {
    display: flex;
    gap: 3px;
  }
  .fuse {
    min-width: 0;
    overflow: hidden;
  }
  .fuse :global(.fuse) {
    margin-top: 0;
  }
  .num {
    display: flex;
    align-items: baseline;
    gap: 5px;
    white-space: nowrap;
    font-variant-numeric: tabular-nums;
  }
  .num :global(.ring) {
    align-self: center;
    margin-left: 2px;
  }
  .num small {
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .num b {
    font: italic 700 15px var(--disp);
    font-stretch: 75%;
  }
  .num b.g {
    color: var(--dim);
    font-size: 12px;
  }
  .rec b {
    font-size: 17px;
  }
  :global(html.phone) .row {
    gap: 8px;
    grid-template-columns: 22px auto minmax(0, 1fr) auto auto;
  }
  /* The record says how many. */
  :global(html.phone) .num:has(.g) {
    display: none;
  }
  :global(html.phone) .fuse :global(.known) {
    font-size: 0;
  }
  :global(html.phone) .list.open {
    max-height: none;
  }
</style>
