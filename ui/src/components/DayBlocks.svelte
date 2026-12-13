<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { DayTotals, Outcome, Today, Week } from '../lib/types';
  import Face from './Face.svelte';
  import WinLoss from './WinLoss.svelte';

  // `todayIndex`: which column is today (0 = Monday).
  let {
    today,
    week,
    todayIndex,
    onopen,
  }: { today: Today; week: Week; todayIndex: number; onopen: (seriesId: string) => void } = $props();

  // Monday first; the language's list starts on Sunday.
  let days = $derived([...t().weekdays.slice(1), t().weekdays[0]]);
  const kind = (o: Outcome) => (o === 'win' ? 'w' : o === 'loss' ? 'l' : o === 'open' ? 'o' : o === 'even' ? 'e' : 'n');
</script>

{#snippet totalsLine(d: DayTotals, none: string)}
  <span class="line">
    {#if d.sets}<b><WinLoss value={d.sets} /></b> {t().totalsSets}{#if d.live > 0}<i>·</i><b class="live">{d.live}</b> {t().totalsLive}{/if}<i>·</i><b>{d.matches}</b> {t().totalsMatches}{:else}{none}{/if}{#if d.lab}<i>·</i><b class="lab">{d.lab}</b> {t().totalsLab}{/if}
  </span>
{/snippet}

<section class="days">
  <div class="head">
    <span class="h">{t().todayBySet}</span>
    {@render totalsLine(today.totals, t().noSetsToday)}
  </div>
  <div class="chips">
    {#each today.chips as chip (chip.seriesId)}
      <button class="chip {kind(chip.outcome)}" onclick={() => onopen(chip.seriesId)}>
        <span class="f">{#each chip.theirFaces as face, i (i)}<Face {face} size="xs" side="them" />{/each}</span>
        <b>{chip.score ? `${chip.score[0]}-${chip.score[1]}` : '–'}</b>
        {#if chip.outcome === 'open'}<i class="dot">●</i>{/if}
      </button>
    {/each}
    {#if today.more > 0}<span class="more">+{today.more}</span>{/if}
  </div>

  <div class="head week">
    <span class="h">{t().weekBySet}</span>
    {@render totalsLine(week.totals, t().noSetsWeek)}
  </div>
  <div class="cols">
    {#each week.days as day, i (i)}
      <div class="col" class:now={i === todayIndex}>
        <span class="rec">{#if day.record}<WinLoss value={day.record} />{/if}</span>
        {#if day.more > 0}<span class="more">+{day.more}</span>{/if}
        <div class="stack">
          {#each day.outcomes as o, j (j)}<i class="blk {kind(o)}"></i>{/each}
        </div>
        <span class="lbl">{days[i]}{#if day.lab}<small>lab {day.lab}</small>{/if}</span>
      </div>
    {/each}
  </div>
</section>

<style>
  .days {
    min-width: 0;
    padding: 12px 16px;
    background: var(--panel);
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
  }
  .head.week {
    margin-top: 14px;
  }
  .h,
  .line {
    font: italic 700 10px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .h {
    color: var(--dim);
  }
  .line {
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--dim);
  }
  .line b {
    color: var(--txt);
    font-size: 11px;
  }
  .line i {
    margin: 0 6px;
  }
  .line b.live {
    color: var(--gold);
  }
  .line b.lab {
    color: var(--casual);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: 8px;
    min-height: 34px;
  }
  .chip {
    all: unset;
    cursor: pointer;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 8px 3px 3px;
    transform: skewX(-10deg);
    background: var(--panel2);
    border-left: 3px solid var(--faint);
  }
  .chip > * {
    transform: skewX(10deg);
  }
  .chip .f {
    display: flex;
    gap: 2px;
  }
  .chip b {
    font: italic 700 16px var(--disp);
    font-stretch: 75%;
  }
  .chip.w {
    background: rgba(205, 245, 100, 0.14);
    border-color: var(--me);
  }
  .chip.w b {
    color: var(--me);
  }
  .chip.l {
    background: rgba(255, 70, 85, 0.16);
    border-color: var(--them);
  }
  .chip.l b {
    color: var(--them);
  }
  .chip.o {
    background: rgba(255, 200, 61, 0.12);
    border-color: var(--gold);
    outline: 1px solid var(--gold);
  }
  .chip.o b,
  .dot {
    color: var(--gold);
    font-style: normal;
  }
  .chip:focus-visible {
    outline: 1px solid var(--txt);
  }
  .more {
    align-self: center;
    color: var(--dim);
    font: italic 700 11px var(--disp);
  }
  .cols {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 8px;
    margin-top: 8px;
  }
  .col {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    min-width: 0;
  }
  .rec {
    height: 14px;
    text-align: center;
    font: italic 700 11px var(--disp);
    white-space: nowrap;
  }
  .col .more {
    text-align: center;
    font-size: 9px;
  }
  .stack {
    display: flex;
    flex-direction: column-reverse;
    gap: 3px;
    height: 104px;
    justify-content: flex-start;
    padding: 0 6px 4px;
    border-bottom: 2px solid var(--line);
  }
  .blk {
    display: block;
    height: 9px;
    background: var(--faint);
  }
  .blk.w {
    background: var(--me);
  }
  .blk.l {
    background: var(--them);
  }
  .blk.o {
    background: transparent;
    outline: 1px solid var(--gold);
    outline-offset: -1px;
  }
  .blk.e {
    background: var(--dim);
  }
  .lbl {
    display: flex;
    flex-direction: column;
    align-items: center;
    margin-top: 4px;
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .lbl small {
    color: var(--casual);
    letter-spacing: 0;
    text-transform: none;
  }
  .now .lbl {
    color: var(--lime);
  }
  :global(html.phone) .days {
    padding: 12px 14px;
  }
  :global(html.phone) .head {
    flex-wrap: wrap;
    gap: 4px 12px;
  }
  :global(html.phone) .h,
  :global(html.phone) .line {
    font-size: 12px;
    letter-spacing: 0.06em;
  }
  :global(html.phone) .line b {
    font-size: 13px;
  }
  :global(html.phone) .line {
    white-space: normal;
  }
  :global(html.phone) .cols {
    gap: 4px;
  }
</style>
