<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { untrack } from 'svelte';
  import { phone } from '../lib/phone.svelte';
  import type { Face, HistoryFilter, SeriesName } from '../lib/types';
  import Menu from './Menu.svelte';
  import ModeMenu from './ModeMenu.svelte';

  let {
    filter,
    onfilter,
    showMine,
    onshowmine,
    roster,
    series,
    onconnect,
    total,
  }: {
    filter: HistoryFilter;
    onfilter: (f: HistoryFilter) => void;
    showMine: boolean;
    onshowmine: (on: boolean) => void;
    roster: Face[];
    series?: SeriesName[];
    onconnect?: () => void;
    // How many sets the other filters leave.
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

  function clearOpponent() {
    clearTimeout(timer);
    text = '';
    onfilter({ ...filter, opponentId: undefined, opponentName: undefined, opponent: undefined });
  }
  const fmt = new Intl.NumberFormat('en-US');
</script>

{#snippet modes()}<ModeMenu mode={filter.lobby} {series} {onconnect} onmode={(lobby) => set({ lobby })} />{/snippet}

{#snippet characters()}
  <Menu label={t().character} value={filter.character ?? ''} onpick={(value) => set({ character: value || undefined, mine: undefined })}>
    <option value="">{t().character}</option>
    {#each roster as face (face.slug)}<option value={face.slug}
        >{filter.mine && filter.character === face.slug ? t().playedByMe(face.name) : face.name}</option
      >{/each}
  </Menu>
{/snippet}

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
    <!-- The other one has no room here, or under. -->
    {#if phone.current}{@render modes()}{:else}{@render characters()}{/if}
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
    {#if phone.current}{@render characters()}{:else}{@render modes()}{/if}
  </div>
</div>

<style>
  .filters {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin-bottom: 12px;
  }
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
    text-overflow: ellipsis;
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
  /* Smaller than 16 px, a phone zooms into the box being typed in. */
  :global(html.phone) .seg button {
    padding-block: 9px;
    font-size: 12px;
  }
  :global(html.phone) .search {
    flex-basis: 100%;
  }
</style>
