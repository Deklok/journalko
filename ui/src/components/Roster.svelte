<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { Snippet } from 'svelte';
  import type { CharSort, RosterEntry } from '../lib/types';
  import Face from './Face.svelte';

  // The arrow keys move the pick while focus is in the grid.
  let {
    roster,
    sort,
    picked,
    onsort,
    onpick,
    menu,
  }: {
    roster: RosterEntry[];
    sort: CharSort;
    picked: string | null;
    onsort: (s: CharSort) => void;
    onpick: (slug: string) => void;
    // At the right of the title.
    menu: Snippet;
  } = $props();

  const SORTS: CharSort[] = ['games', 'sets', 'winrate', 'time', 'recent'];
  const COLUMNS = 4;
  let grid: HTMLElement | undefined = $state();

  function onkeydown(ev: KeyboardEvent) {
    const step = { ArrowLeft: -1, ArrowRight: 1, ArrowUp: -COLUMNS, ArrowDown: COLUMNS }[ev.key];
    if (step === undefined || roster.length === 0) return;
    ev.preventDefault();
    ev.stopPropagation();
    const at = Math.max(0, roster.findIndex((e) => e.key === picked));
    const next = Math.min(roster.length - 1, Math.max(0, at + step));
    onpick(roster[next].key);
    grid?.querySelectorAll<HTMLElement>('button.ch')[next]?.focus();
  }
</script>

<section class="roster">
  <div class="h title">{t().yourRoster}{@render menu()}</div>
  <div class="sorts">
    <span class="lbl">{t().sort}</span>
    <div class="seg" role="group" aria-label={t().sortRoster}>
      {#each SORTS as s (s)}
        <button class:on={s === sort} aria-pressed={s === sort} onclick={() => onsort(s)}><span>{t().sorts[s]}</span></button>
      {/each}
    </div>
  </div>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="grid" bind:this={grid} {onkeydown}>
    {#each roster as e (e.key)}
      <button
        class="ch"
        class:played={e.played}
        class:sel={e.key === picked}
        aria-pressed={e.key === picked}
        tabindex={e.key === picked ? 0 : -1}
        onclick={() => onpick(e.key)}
      >
        <Face face={e.face} size="lg" />
        {#if e.badge}<span class="badge">{e.badge}</span>{/if}
        <span class="nm">{e.face.name}</span>
      </button>
    {/each}
  </div>
</section>

<style>
  .roster {
    min-width: 0;
  }
  .h,
  .lbl {
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .title {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-right: 3px;
  }
  .sorts {
    display: flex;
    align-items: center;
    gap: 8px;
    margin: 6px 0 10px;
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
    padding: 4px 9px;
    font: italic 700 10px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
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
  .seg button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -2px;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(4, 72px);
    gap: 8px;
  }
  .ch {
    all: unset;
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    padding: 4px 0 5px;
    cursor: pointer;
    background: var(--panel);
    border: 2px solid transparent;
  }
  .ch:not(.played) {
    filter: grayscale(1);
    opacity: 0.4;
  }
  .ch.sel {
    border-color: var(--lime);
  }
  .ch:focus-visible {
    outline: 1px solid var(--txt);
  }
  .badge {
    position: absolute;
    top: 2px;
    right: 2px;
    padding: 0 4px;
    background: var(--lime);
    color: var(--ink);
    font: italic 700 10px var(--disp);
    white-space: nowrap;
  }
  .nm {
    max-width: 68px;
    overflow: hidden;
    text-overflow: ellipsis;
    font: italic 700 9px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  :global(html.phone) .grid {
    grid-template-columns: repeat(4, minmax(0, 1fr));
  }
</style>
