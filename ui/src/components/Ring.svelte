<script lang="ts">
  import { tooltip } from '../lib/tooltip.svelte';
  import { ringArc, ringLabel, RING_STROKE } from '../lib/ring';

  // A win-rate ring beside a record; its percentage shows on hover (and is read out to screen readers).
  let {
    win,
    pct,
    what,
    size = 14,
  }: { win: number | null; pct: string | null; what: 'sets' | 'games'; size?: number } = $props();
  let arc = $derived(ringArc(win, size));
  let label = $derived(ringLabel(pct, what));
</script>

<span class="ring" use:tooltip={label} role="img" aria-label={label} style:width="{size}px" style:height="{size}px">
  <svg width={size} height={size} viewBox="0 0 {size} {size}" aria-hidden="true">
    <circle class:lost={arc.decided} class="track" cx={size / 2} cy={size / 2} r={arc.r} stroke-width={RING_STROKE} />
    {#if arc.won > 0}
      <circle
        class="won"
        cx={size / 2}
        cy={size / 2}
        r={arc.r}
        stroke-width={RING_STROKE}
        stroke-dasharray="{arc.won} {arc.circle}"
        transform="rotate(-90 {size / 2} {size / 2})"
      />
    {/if}
  </svg>
</span>

<style>
  .ring {
    display: inline-block;
    flex: none;
    line-height: 0;
    cursor: default;
  }
  circle {
    fill: none;
  }
  .track {
    stroke: var(--line);
  }
  .track.lost {
    stroke: var(--them);
  }
  .won {
    stroke: var(--me);
  }
</style>
