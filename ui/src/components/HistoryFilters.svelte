<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { untrack } from 'svelte';
  import type { Face, HistoryFilter } from '../lib/types';

  // Two lines, nothing wraps. Line 1: the opponent search and which faces the rows show.
  // Line 2: result, mode, character. Typing waits 250 ms; the other controls apply at once.
  let {
    filter,
    onfilter,
    showMine,
    onshowmine,
    roster,
    total,
  }: {
    filter: HistoryFilter;
    onfilter: (f: HistoryFilter) => void;
    showMine: boolean;
    onshowmine: (on: boolean) => void;
    roster: Face[];
    total: number | null;
  } = $props();

  // The box owns its text while typing; the filter only starts it.
  let text = $state(untrack(() => filter.opponent ?? ''));
  let timer: ReturnType<typeof setTimeout> | undefined;

  function typed() {
    clearTimeout(timer);
    timer = setTimeout(() => onfilter({ ...filter, opponent: text.trim() ? text : undefined }), 250);
  }

  $effect(() => () => clearTimeout(timer));

  const set = (patch: HistoryFilter) => onfilter({ ...filter, ...patch });

  // The opponent chip: one rival by player id, in place of the search box. ✕ drops it and
  // the search starts empty.
  function clearOpponent() {
    clearTimeout(timer);
    text = '';
    onfilter({ ...filter, opponentId: undefined, opponentName: undefined, opponent: undefined });
  }
  const fmt = new Intl.NumberFormat('en-US');
</script>

<div class="filters">
  <div class="line">
    {#if filter.opponentId}
      <span class="chip"
        ><span class="who">{t().opponentChip(filter.opponentName ?? filter.opponentId ?? '')}</span><button
          aria-label={t().showEveryOpponent}
          onclick={clearOpponent}>✕</button
        ></span
      >
      <span class="grow"></span>
    {:else}
      <input
        class="search"
        type="search"
        placeholder={t().searchOpponent}
        aria-label={t().searchOpponentLabel}
        bind:value={text}
        oninput={typed}
      />
    {/if}
    <div class="seg" role="group" aria-label={t().charactersShown}>
      <button class:on={!showMine} aria-pressed={!showMine} onclick={() => onshowmine(false)}><span>{t().opponent}</span></button>
      <button class:on={showMine} aria-pressed={showMine} onclick={() => onshowmine(true)}><span>{t().myTeam}</span></button>
    </div>
  </div>
  <div class="line">
    <div class="seg" role="group" aria-label={t().result}>
      <button class:on={!filter.result} aria-pressed={!filter.result} onclick={() => set({ result: undefined })}
        ><span>{t().all}{#if total !== null}&nbsp;{fmt.format(total)}{/if}</span></button
      >
      <button class:on={filter.result === 'win'} aria-pressed={filter.result === 'win'} onclick={() => set({ result: 'win' })}
        ><span>{t().wins}</span></button
      >
      <button class:on={filter.result === 'loss'} aria-pressed={filter.result === 'loss'} onclick={() => set({ result: 'loss' })}
        ><span>{t().losses}</span></button
      >
    </div>
    <label class="menu" class:on={filter.lobby}>
      <select
        aria-label={t().mode}
        value={filter.lobby ?? ''}
        onchange={(e) => set({ lobby: (e.currentTarget.value || undefined) as HistoryFilter['lobby'] })}
      >
        <option value="">{t().mode}</option>
        <option value="casual">{t().casual}</option>
        <option value="private">{t().private}</option>
      </select>
    </label>
    <label class="menu" class:on={filter.character}>
      <select
        aria-label={t().character}
        value={filter.character ?? ''}
        onchange={(e) => set({ character: e.currentTarget.value || undefined, mine: undefined })}
      >
        <option value="">{t().character}</option>
        {#each roster as face (face.slug)}<option value={face.slug}
            >{filter.mine && filter.character === face.slug ? t().playedByMe(face.name) : face.name}</option
          >{/each}
      </select>
    </label>
  </div>
</div>

<style>
  .filters {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 12px;
  }
  /* A filter that does not fit moves to the next line rather than squeezing its words. */
  .line {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 8px;
    min-width: 0;
  }
  .search {
    /* From zero, so the search gives way first and the buttons beside it stay on its line. */
    flex: 1 1 0;
    min-width: 0;
    height: 28px;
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
  .chip {
    display: flex;
    flex: 0 1 auto;
    align-items: center;
    min-width: 0;
    height: 28px;
    box-sizing: border-box;
    padding: 0 4px 0 11px;
    transform: skewX(-10deg);
    background: rgba(205, 245, 100, 0.14);
    border: 1px solid var(--lime);
    color: var(--lime);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .chip .who {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    transform: skewX(10deg);
  }
  .chip button {
    all: unset;
    flex: none;
    cursor: pointer;
    padding: 0 7px;
    margin-left: 4px;
    color: var(--dim);
    font-style: normal;
    transform: skewX(10deg);
  }
  .chip button:hover {
    color: var(--txt);
  }
  .chip button:focus-visible {
    outline: 1px solid var(--txt);
  }
  .grow {
    flex: 1 1 auto;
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
    padding: 5px 11px;
    font: italic 700 11px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
    white-space: nowrap;
  }
  .seg button span {
    display: block;
    transform: skewX(10deg);
  }
  .seg button:hover {
    color: var(--txt);
  }
  .seg button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -2px;
  }
  .seg button.on {
    background: var(--lime);
    color: var(--ink);
  }
  .menu {
    flex: none;
    transform: skewX(-10deg);
    border: 1px solid var(--line);
    background: var(--panel);
  }
  .menu.on {
    border-color: var(--lime);
  }
  .menu select {
    all: unset;
    display: block;
    transform: skewX(10deg);
    max-width: 130px;
    padding: 5px 22px 5px 11px;
    cursor: pointer;
    font: italic 700 11px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    background: linear-gradient(45deg, transparent 50%, var(--dim) 50%) right 11px center / 5px 5px no-repeat,
      linear-gradient(135deg, var(--dim) 50%, transparent 50%) right 7px center / 5px 5px no-repeat;
  }
  .menu.on select {
    color: var(--lime);
  }
  .menu select:focus-visible {
    outline: 1px solid var(--txt);
  }
  .menu option {
    background: var(--panel2);
    color: var(--txt);
    font-style: normal;
    text-transform: none;
  }
</style>
