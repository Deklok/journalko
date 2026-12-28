<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { rateOf, wonLost } from '../lib/tourneys';
  import type { SeriesEntry, TournamentsView, TourneySort } from '../lib/types';
  import { dayLabel } from '../lib/when';
  import TourneyIcon from './TourneyIcon.svelte';
  import WinLoss from './WinLoss.svelte';

  // `picked`: a series' key, `''` for all of them, null for neither.
  let {
    view,
    sort,
    picked,
    onsort,
    onpick,
  }: {
    view: TournamentsView;
    sort: TourneySort;
    picked: string | null;
    onsort: (sort: TourneySort) => void;
    onpick: (series: string) => void;
  } = $props();

  const SORTS: TourneySort[] = ['recent', 'sets', 'winrate'];
  const now = Date.now();
</script>

{#snippet row(entry: SeriesEntry, sub: string)}
  {@const key = entry.key ?? ''}
  <button class="row" class:all={entry.key === null} class:sel={key === picked} aria-pressed={key === picked} onclick={() => onpick(key)}>
    <TourneyIcon src={entry.icon} px={46} />
    <span class="nm"><b>{entry.name ?? t().allTourneys}</b><small>{sub}</small></span>
    <span class="rec"><WinLoss value={wonLost(entry.total.won, entry.total.lost)} /></span>
    <span class="rate">{rateOf(entry.total)}</span>
  </button>
{/snippet}

<section class="tl">
  <div class="h">
    <span class="lbl">{t().yourSeries}</span>
    <div class="seg" role="group" aria-label={t().sort}>
      {#each SORTS as s (s)}
        <button class:on={s === sort} aria-pressed={s === sort} onclick={() => onsort(s)}><span>{t().sorts[s]}</span></button>
      {/each}
    </div>
  </div>
  {#if view.all}{@render row(view.all, `${t().tourneyCount(view.all.tournaments)} · ${t().seriesCount(view.series.length)}`)}{/if}
  <div class="rows">
    {#each view.series as entry (entry.key)}
      {@render row(entry, `${t().tourneyCount(entry.tournaments)} · ${dayLabel(entry.lastAtMs, now)}`)}
    {/each}
  </div>
</section>

<style>
  .tl {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .h {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 8px;
    padding-right: 3px;
  }
  .lbl {
    color: var(--dim);
    font: italic 700 13px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .seg {
    display: flex;
    flex: none;
    transform: skewX(-10deg);
    border: 1px solid var(--line);
    background: var(--panel);
  }
  .seg button {
    all: unset;
    cursor: pointer;
    padding: 6px 11px;
    color: var(--dim);
    font: italic 700 12px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .seg button span {
    display: block;
    transform: skewX(10deg);
  }
  .seg button.on {
    background: var(--lime);
    color: var(--ink);
  }
  .rows {
    min-height: 0;
    overflow-y: auto;
  }
  .row {
    all: unset;
    box-sizing: border-box;
    display: grid;
    grid-template-columns: 46px minmax(0, 1fr) auto 56px;
    flex: none;
    align-items: center;
    gap: 0 12px;
    width: 100%;
    min-height: 60px;
    margin-bottom: 5px;
    padding: 8px 14px;
    cursor: pointer;
    background: var(--panel);
  }
  .row.all {
    min-height: 68px;
    background: linear-gradient(90deg, rgba(255, 200, 61, 0.16), transparent 80%), var(--panel);
  }
  .row:hover {
    background-color: var(--panel2);
  }
  .row.sel {
    background-color: var(--panel2);
    box-shadow: inset 4px 0 0 var(--gold);
  }
  .row:focus-visible,
  .seg button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -2px;
  }
  .nm {
    min-width: 0;
  }
  .nm b {
    display: -webkit-box;
    overflow: hidden;
    padding-right: 0.1em;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    font: italic 700 18px/1.1 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
  }
  .all .nm b {
    color: var(--gold);
  }
  .nm small {
    color: var(--dim);
    font-size: 13px;
    white-space: nowrap;
  }
  .rec,
  .rate {
    font: italic 700 24px/1 var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
    text-align: right;
    white-space: nowrap;
  }
  @media (max-width: 1099px) {
    .rows {
      max-height: calc(4 * 65px);
    }
  }
  :global(html.phone) .rows {
    max-height: none;
  }
  :global(html.phone) .seg button {
    padding-block: 10px;
  }
  /* The rate goes under the record, and the name gets its width. */
  :global(html.phone) .row {
    grid-template-columns: 46px minmax(0, 1fr) auto;
    gap: 2px 12px;
    padding: 8px 12px;
  }
  :global(html.phone) .row > :global(.icon),
  :global(html.phone) .nm {
    grid-row: 1 / 3;
  }
  :global(html.phone) .rec {
    align-self: end;
  }
  :global(html.phone) .rate {
    grid-column: 3;
    align-self: start;
    font-size: 18px;
  }
</style>
