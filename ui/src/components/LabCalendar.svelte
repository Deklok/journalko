<script lang="ts">
  import { tooltip } from '../lib/tooltip.svelte';
  import type { CalendarDay } from '../lib/types';

  // A month of lab time, Monday first: brighter means more active minutes, in five steps;
  // today is outlined; a day's active time shows on hover. Next is disabled on the current month.
  let {
    days,
    year,
    month,
    today,
    canNext,
    onprev,
    onnext,
  }: {
    days: CalendarDay[];
    year: number;
    month: number;
    /** Day of the month that is today (1-based), or 0 when today is not in this month. */
    today: number;
    canNext: boolean;
    onprev: () => void;
    onnext: () => void;
  } = $props();

  const WEEK = ['M', 'T', 'W', 'T', 'F', 'S', 'S'];
  let name = $derived(new Date(Date.UTC(year, month, 15)).toLocaleString('en-US', { month: 'long', timeZone: 'UTC' }));
  let short = $derived(new Date(Date.UTC(year, month, 15)).toLocaleString('en-US', { month: 'short', timeZone: 'UTC' }));
  // Blank cells before the 1st: its weekday counted from Monday.
  let lead = $derived((new Date(Date.UTC(year, month, 1)).getUTCDay() + 6) % 7);
</script>

<section class="cal">
  <div class="head">
    <span class="h">{name}{#if year !== new Date().getFullYear()}&nbsp;{year}{/if}</span>
    <button class="nav" aria-label="Previous month" onclick={onprev}>◂</button>
    <button class="nav" aria-label="Next month" disabled={!canNext} onclick={onnext}>▸</button>
    <small>days you labbed</small>
  </div>
  <div class="grid" role="grid" aria-label="Lab time in {name}">
    {#each WEEK as d, i (i)}<span class="wd">{d}</span>{/each}
    {#each Array.from({ length: lead }) as _, i (`b${i}`)}<span></span>{/each}
    {#each days as day, i (i)}
      <span
        class="day l{day.level}"
        class:today={i + 1 === today}
        role="gridcell"
        use:tooltip={day.active ? `${short} ${i + 1} · ${day.active}` : `${short} ${i + 1} · no lab`}
        aria-label={day.active ? `${short} ${i + 1} · ${day.active}` : `${short} ${i + 1} · no lab`}>{i + 1}</span
      >
    {/each}
  </div>
  <small class="foot">Brighter = more active minutes.</small>
</section>

<style>
  .cal {
    padding: 12px 14px;
    background: var(--panel);
  }
  .head {
    display: flex;
    align-items: baseline;
    gap: 8px;
    margin-bottom: 10px;
  }
  .h {
    color: var(--txt);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .head small,
  .foot {
    color: var(--dim);
    font-size: 11px;
  }
  .nav {
    all: unset;
    cursor: pointer;
    color: var(--dim);
    padding: 0 3px;
  }
  .nav:hover,
  .nav:focus-visible {
    color: var(--txt);
  }
  .nav:disabled {
    color: var(--faint);
    opacity: 0.4;
    cursor: default;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(7, minmax(0, 1fr));
    gap: 4px;
  }
  .wd {
    color: var(--dim);
    font: italic 700 9px var(--disp);
    text-align: center;
  }
  .day {
    display: grid;
    place-items: center;
    aspect-ratio: 1;
    font: 600 10px var(--font);
    color: var(--faint);
    background: transparent;
  }
  .l1 {
    background: rgba(127, 214, 255, 0.16);
    color: var(--dim);
  }
  .l2 {
    background: rgba(127, 214, 255, 0.34);
    color: var(--txt);
  }
  .l3 {
    background: rgba(127, 214, 255, 0.58);
    color: var(--ink);
  }
  .l4 {
    background: var(--casual);
    color: var(--ink);
  }
  .today {
    outline: 2px solid var(--txt);
    outline-offset: -2px;
  }
  .foot {
    display: block;
    margin-top: 10px;
  }
</style>
