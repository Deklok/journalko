<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { momentum } from '../lib/momentum';

  // `line`: one letter per game ('w', 'l', 'n'). `size`: 'row' is the small line of a list row,
  // 'set' the full-width one on top of a set. `slots`: columns to cut the width into, when there
  // are more than games (a game still being played).
  let { line, size, slots }: { line: string; size: 'row' | 'set'; slots?: number } = $props();

  // The drawing is sized to the container in pixels, never a stretched view box, so strokes and
  // dots keep their shape at any width.
  let width = $state(0);
  let set = $derived(size === 'set');
  let height = $derived(set ? 62 : 28);
  let stroke = $derived(set ? 3 : 2);
  let dot = $derived(set ? 4 : 3);
  let pad = $derived(dot + 1);
  // A row keeps its end dot inside the box. On a set each segment must sit exactly over its game's
  // tile, so the line spans the whole width and the last dot may reach past the edge.
  let m = $derived(momentum(line, set ? width : Math.max(0, width - pad), height, pad, slots));
  let last = $derived(m.segs[m.segs.length - 1]);
  let color = (k: 'w' | 'l' | 'n') => (k === 'w' ? 'var(--me)' : k === 'l' ? 'var(--them)' : 'var(--dim)');
</script>

<div class="momentum" class:set style:height="{height}px" bind:clientWidth={width}>
  {#if width > 0}
    <svg {width} {height} aria-hidden="true">
      <line class="even" x1="0" y1={m.mid} x2={width} y2={m.mid} />
      {#if set}<text class="label" x="2" y={m.mid - 5}>{t().even}</text>{/if}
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
  .label {
    fill: var(--faint);
    font: italic 700 9px var(--disp);
    letter-spacing: 0.1em;
  }
</style>
