<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { untrack, type Snippet } from 'svelte';
  import type { RivalEntry, RivalSort } from '../lib/types';
  import { dayLabel } from '../lib/when';
  import Face from './Face.svelte';
  import Ring from './Ring.svelte';

  let {
    rivals,
    under,
    sort,
    search,
    picked,
    all,
    onsort,
    onsearch,
    onpick,
    onall,
    everyone,
    emptyMode,
    menu,
  }: {
    rivals: RivalEntry[];
    under: number;
    sort: RivalSort;
    // What `rivals` is filtered by. A phone makes this list again on the way back from a rival.
    search: string;
    picked: string | null;
    all: boolean;
    onsort: (s: RivalSort) => void;
    onsearch: (text: string) => void;
    onpick: (id: string) => void;
    onall: (on: boolean) => void;
    // The 5-game cut doesn't apply.
    everyone: boolean;
    // Said when nobody is in the mode picked.
    emptyMode: string | null;
    // At the right of the title.
    menu: Snippet;
  } = $props();

  const SORTS: RivalSort[] = ['games', 'sets', 'winrate', 'recent'];
  const SHOWN = 60;
  const fmt = new Intl.NumberFormat('en-US');
  const now = Date.now();

  let text = $state(untrack(() => search));
  let more = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let searching = $derived(text.trim() !== '');
  let rows = $derived(more ? rivals : rivals.slice(0, SHOWN));
  let emptyText = $derived(searching ? t().noOpponentMatches : emptyMode && (all || everyone || under === 0) ? emptyMode : all ? t().noOpponentYet : t().noOpponentFive);

  function typed() {
    clearTimeout(timer);
    timer = setTimeout(() => onsearch(text.trim()), 250);
  }
  $effect(() => () => clearTimeout(timer));

  const half = (record: string, i: number) => record.split('-')[i] ?? '';
</script>

<section class="rl">
  <div class="h">
    {t().rivals} <small>{everyone ? t().everyoneYouMet : t().fivePlus}</small>
    {#if rivals.length > SHOWN}<button class="all" onclick={() => (more = !more)}>{more ? t().fewer : t().allN(fmt.format(rivals.length))}</button>{/if}
    <span class="menu">{@render menu()}</span>
  </div>
  <input class="search" type="search" placeholder={t().searchName} aria-label={t().searchNameLabel} bind:value={text} oninput={typed} />
  <div class="sorts">
    <span class="lbl">{t().sort}</span>
    <div class="seg" role="group" aria-label={t().sortRivals}>
      {#each SORTS as s (s)}
        <button class:on={s === sort} aria-pressed={s === sort} onclick={() => onsort(s)}><span>{t().sorts[s]}</span></button>
      {/each}
    </div>
  </div>
  <div class="rows">
    {#each rows as e (e.id)}
      <button class="row" class:sel={e.id === picked} aria-pressed={e.id === picked} onclick={() => onpick(e.id)}>
        <span class="faces">{#each e.faces as face, i (i)}<Face {face} size="xs" side="them" />{/each}</span>
        <span class="nm">{e.name}<small>{e.sets} · {dayLabel(e.lastAtMs, now)}</small></span>
        <span class="rec" class:none={e.win === null}
          ><b><span class="w">{half(e.record, 0)}</span>-<span class="l">{half(e.record, 1)}</span></b><Ring
            win={e.win}
            pct={e.pct}
            what="sets"
          /></span
        >
      </button>
    {:else}
      <p class="note">{emptyText}</p>
    {/each}
  </div>
  {#if under > 0}
    <button class="under" onclick={() => onall(true)}>{t().showUnder(fmt.format(under))}</button>
  {:else if all && !searching && !everyone}
    <button class="under" onclick={() => onall(false)}>{t().onlyFivePlus}</button>
  {/if}
</section>

<style>
  .rl {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .h,
  .lbl {
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .h {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding-right: 3px;
  }
  .menu {
    flex: none;
    margin-left: auto;
  }
  .all + .menu {
    margin-left: 0;
  }
  .h small {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--faint);
    font: 400 10px var(--font);
    letter-spacing: 0;
    text-transform: none;
  }
  .all {
    all: unset;
    flex: none;
    cursor: pointer;
    margin-left: auto;
    color: var(--lime);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .search {
    flex: none;
    height: 30px;
    margin: 8px 0 6px;
    box-sizing: border-box;
    padding: 0 10px;
    background: var(--panel);
    border: 1px solid var(--line);
    color: var(--txt);
    font: 400 12px var(--font);
  }
  .search::placeholder {
    color: var(--faint);
  }
  .search:focus {
    outline: none;
    border-color: #5a6273;
  }
  .sorts {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    margin-bottom: 8px;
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
  .rows {
    min-height: 0;
    overflow-y: auto;
  }
  .row {
    all: unset;
    box-sizing: border-box;
    display: grid;
    grid-template-columns: 55px minmax(0, 1fr) auto;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 42px;
    padding: 4px 12px 4px 6px;
    margin-bottom: 4px;
    cursor: pointer;
    background: var(--panel);
  }
  .row:hover {
    background: var(--panel2);
  }
  .row.sel {
    background: var(--panel2);
    box-shadow: inset 3px 0 0 var(--lime);
  }
  .row:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -1px;
  }
  .faces {
    display: flex;
    gap: 3px;
  }
  .nm {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: 600 13px var(--font);
  }
  .nm small {
    display: block;
    color: var(--dim);
    font: 400 11px var(--font);
  }
  .rec {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .rec b {
    font: italic 700 18px var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .w {
    color: var(--me);
  }
  .l {
    color: var(--them);
  }
  .none .w,
  .none .l {
    color: var(--dim);
  }
  .note {
    margin: 10px 2px;
    color: var(--dim);
  }
  .under {
    all: unset;
    flex: none;
    align-self: flex-start;
    margin-top: 6px;
    cursor: pointer;
    color: var(--lime);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .under:focus-visible,
  .all:focus-visible {
    outline: 1px solid var(--txt);
  }
  @media (max-width: 1099px) {
    .search {
      max-width: 300px;
    }
    .rows {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      column-gap: 8px;
      align-content: start;
      max-height: calc(4 * 46px);
    }
    .note {
      grid-column: 1 / -1;
    }
  }
  :global(html.phone) .search {
    max-width: none;
  }
  :global(html.phone) .rows {
    grid-template-columns: minmax(0, 1fr);
    max-height: none;
  }
  :global(html.phone) .under {
    padding: 8px 0;
  }
</style>
