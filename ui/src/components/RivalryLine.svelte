<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { hitColumns, monthMarks, rivalryPoints } from '../lib/rivalry';
  import { tooltip } from '../lib/tooltip.svelte';
  import type { RivalStep } from '../lib/types';
  import { dayLabel } from '../lib/when';

  // Every set against them in time order: up for a set won, down for a set lost, flat and
  // grey for an even set, from the dashed "even" line. Month labels under the steps; each step's column
  // shows its score and day on hover. The journal sends at most the last 40; `total` is all of them.
  let { steps, total }: { steps: RivalStep[]; total: number } = $props();

  const LINE = 64; // the line's own height
  const PAD = 5; // room for the dots at the top, bottom and right
  const LEFT = 6;
  const MONTHS = 14; // the month labels' row
  const fmt = new Intl.NumberFormat('en-US');

  let width = $state(0);
  let inner = $derived(Math.max(0, width - LEFT - PAD));
  let mid = $derived(PAD + (LINE - 2 * PAD) / 2);
  let points = $derived(
    rivalryPoints(steps, inner, LINE - 2 * PAD).map((p) => ({ ...p, x: p.x + LEFT, y: p.y + PAD })),
  );
  let marks = $derived(monthMarks(steps));
  let cols = $derived(hitColumns(steps.length, LEFT, inner));
  const now = Date.now();
  const color = (k: 'w' | 'l' | 'e') => (k === 'w' ? 'var(--me)' : k === 'l' ? 'var(--them)' : 'var(--dim)');
</script>

<section class="riv">
  <div class="h">
    {t().everySet} <small>{t().everySetSub}</small>
    {#if total > steps.length}<span class="cut">{t().lastNofM(fmt.format(steps.length), fmt.format(total))}</span>{/if}
  </div>
  <div class="box" style:height="{LINE + MONTHS}px" bind:clientWidth={width}>
    {#if width > 0}
      <svg {width} height={LINE + MONTHS} aria-hidden="true">
        <line class="even" x1="0" y1={mid} x2={width} y2={mid} />
        <text class="label" x="2" y={mid - 5}>{t().even}</text>
        {#each points as p, i (i)}
          <line
            x1={i === 0 ? LEFT : points[i - 1].x}
            y1={i === 0 ? mid : points[i - 1].y}
            x2={p.x}
            y2={p.y}
            stroke={color(p.kind)}
            stroke-width="3"
            stroke-linecap="round"
          />
        {/each}
        {#each points as p, i (i)}
          <circle cx={p.x} cy={p.y} r="4" fill={color(p.kind)} />
        {/each}
        {#each marks as m (m.index)}
          <text class="month" x={points[m.index]?.x ?? 0} y={LINE + MONTHS - 3} text-anchor={m.index === steps.length - 1 ? 'end' : 'middle'}
            >{m.label}</text
          >
        {/each}
      </svg>
      {#each steps as s, i (s.seriesId)}
        <span
          class="hit"
          style:left="{cols[i].left}px"
          style:width="{cols[i].width}px"
          style:height="{LINE}px"
          use:tooltip={`${s.score} · ${dayLabel(s.startedAtMs, now)}`}
          role="img"
          aria-label={`${s.score} · ${dayLabel(s.startedAtMs, now)}`}
        ></span>
      {/each}
    {/if}
  </div>
</section>

<style>
  .riv {
    margin: 10px 0;
    padding: 8px 12px 4px;
    background: var(--panel);
  }
  .h {
    display: flex;
    align-items: baseline;
    gap: 8px;
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .h small {
    color: var(--faint);
    font: 400 10px var(--font);
    letter-spacing: 0;
    text-transform: none;
  }
  .cut {
    margin-left: auto;
    color: var(--faint);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.08em;
  }
  .box {
    position: relative;
    width: 100%;
    min-width: 0;
    overflow: hidden;
  }
  svg {
    display: block;
    overflow: visible;
  }
  .even {
    stroke: var(--faint);
    stroke-opacity: 0.6;
    stroke-width: 1;
    stroke-dasharray: 4 4;
  }
  .label,
  .month {
    fill: var(--faint);
    font: italic 700 9px var(--disp);
    letter-spacing: 0.1em;
  }
  .hit {
    position: absolute;
    top: 0;
    cursor: default;
  }
</style>
