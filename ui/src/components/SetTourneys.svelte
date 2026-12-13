<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { roundOf } from '../lib/tourneys';
  import type { SetTourney } from '../lib/types';
  import Mode from './Mode.svelte';

  // Each bracket set a set was. `removed`: those just taken off it, which can be put back.
  let {
    tourneys,
    removed,
    onremove,
    onundo,
  }: { tourneys: SetTourney[]; removed: number[]; onremove: (bracketSet: number) => void; onundo: (bracketSet: number) => void } = $props();
</script>

{#each tourneys as one (one.bracketSet)}
  <div class="line">
    {#if removed.includes(one.bracketSet)}
      <span class="gone">{t().removed}</span>
      <button onclick={() => onundo(one.bracketSet)}>{t().undo}</button>
    {:else}
      <!-- The arrow stays beside the last word. -->
      <a href={one.url} target="_blank" rel="noopener"><Mode kind="tournament" text={`${[one.name, roundOf([one])].filter(Boolean).join(' · ')} ↗`} /></a>
      <button onclick={() => onremove(one.bracketSet)}>{t().notThisOne}</button>
    {/if}
  </div>
{/each}

<style>
  .line {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 9px 14px;
    border-left: 3px solid var(--gold);
    background: rgba(255, 200, 61, 0.09);
  }
  .line + .line {
    margin-top: 2px;
  }
  a {
    min-width: 0;
    color: inherit;
    text-decoration: none;
  }
  .line :global(.mode),
  .gone {
    font: italic 700 15px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .gone {
    color: var(--dim);
  }
  a:hover {
    text-decoration: underline;
    text-decoration-color: var(--gold);
  }
  button {
    all: unset;
    flex: none;
    margin-left: auto;
    cursor: pointer;
    color: var(--dim);
    font: 400 14px var(--font);
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  button:hover {
    color: var(--txt);
  }
  a:focus-visible,
  button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 2px;
  }
  :global(html.phone) .line :global(.txt) {
    white-space: normal;
  }
  :global(html.phone) button {
    padding: 6px 0;
  }
</style>
