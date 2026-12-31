<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { momentum } from '../lib/momentum';
  import { phone } from '../lib/phone.svelte';

  // `line`: one letter per game ('w', 'l', 'n'). `size`: 'row' is the small line of a list row,
  // 'set' the full-width one on top of a set, 'long' the taller one of a long set, which fits its own range.
  // `slots`: columns to cut the width into, when there are more than games (a game still being played).
  // `cuts`: how many games come before each dotted line, on 'long'.
  let { line, size, slots, cuts = [] }: { line: string; size: 'row' | 'set' | 'long'; slots?: number; cuts?: number[] } = $props();

  // The drawing is sized to the container in pixels, never a stretched view box, so strokes and
  // dots keep their shape at any width.
  let width = $state(0);
  let set = $derived(size !== 'row');
  let long = $derived(size === 'long');
  let height = $derived(long ? (phone.current ? 84 : 104) : set ? 62 : 28);
  let stroke = $derived(set ? 3 : 2);
  let dot = $derived(set ? 4 : 3);
  let pad = $derived(dot + 1);
  // A row keeps its end dot inside the box. On a set each segment must sit exactly over its game's
  // tile, so the line spans the whole width and the last dot may reach past the edge.
  let m = $derived(momentum(line, set ? width : Math.max(0, width - pad), height, pad, slots, long));
  let marks = $derived(cuts.map((games) => m.segs[games].x1));
  let last = $derived(m.segs[m.segs.length - 1]);
  let color = (k: 'w' | 'l' | 'n') => (k === 'w' ? 'var(--me)' : k === 'l' ? 'var(--them)' : 'var(--dim)');
</script>

<div class="momentum" class:set style:height="{height}px" bind:clientWidth={width}>
  {#if width > 0}
    <svg {width} {height} aria-hidden="true">
      <line class="even" x1="0" y1={m.mid} x2={width} y2={m.mid} />
      {#each marks as x}
        <line class="cut" x1={x} y1="0" x2={x} y2={height} />
      {/each}
      {#if set}<text class="label" class:end={long} x={long ? width : 2} y={m.mid < 14 ? m.mid + 13 : m.mid - 5}>{t().even}</text>{/if}
      {#each m.segs as s, i (i)}
        <line x1={s.x1} y1={s.y1} x2={s.x2} y2={s.y2} stroke={color(s.kind)} stroke-width={stroke} stroke-linecap="round" />
      {/each}
      {#if set}
        {#each m.segs as s, i (i)}
          <circle cx={s.x2} cy={s.y2} r={dot} fill={color(s.kind)} />
        {/each}
      {:else if last}
        <circle cx={last.x2} cy={last.y2} r={dot} fill={color(last.kind)} />
      {/if}
    </svg>
  {/if}
</div>

<style>
  .momentum {
    width: 100%;
    min-width: 0;
    overflow: hidden;
  }
  .momentum.set {
    overflow: visible;
  }
  svg {
    display: block;
    overflow: visible;
  }
  .even {
    stroke: var(--line);
    stroke-width: 1;
    stroke-dasharray: 4 4;
  }
  .set .even {
    stroke: var(--faint);
    stroke-opacity: 0.6;
  }
  .cut {
    stroke: var(--gold);
    stroke-opacity: 0.55;
    stroke-dasharray: 3 3;
  }
  .label.end {
    text-anchor: end;
  }
  .label {
    fill: var(--faint);
    font: italic 700 9px var(--disp);
    letter-spacing: 0.1em;
  }
</style>
