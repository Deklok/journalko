<script lang="ts">
  import { fmt } from '../lib/i18n/en';
  import { t } from '../lib/i18n/lang.svelte';
  import { phone } from '../lib/phone.svelte';
  import { tooltip } from '../lib/tooltip.svelte';
  import { editionOf, isGold, rateOf, roundOf, wonLost } from '../lib/tourneys';
  import type { Bracket, BracketCard, SetTotal, TournamentDetail } from '../lib/types';
  import { dayLabel } from '../lib/when';
  import { whenSeen } from '../lib/whenSeen';
  import Face from './Face.svelte';
  import TeamArt from './TeamArt.svelte';
  import TourneyIcon from './TourneyIcon.svelte';
  import WinLoss from './WinLoss.svelte';

  // A series, or all of them: the record, by bracket where it has both, and a card for each bracket.
  let {
    detail,
    bracket,
    onbracket,
    onopen,
  }: {
    detail: TournamentDetail;
    bracket: Bracket | null;
    onbracket: (bracket: Bracket | null) => void;
    onopen: (seriesId: string, seriesKey: string) => void;
  } = $props();

  const CARDS = 20;
  const now = Date.now();
  let shown = $state(CARDS);
  let sentinel: HTMLElement | undefined = $state();

  let parts = $derived.by(() => {
    const words = t().brackets;
    const { main, side } = phone.current ? words.short : words;
    const split = detail.split;
    return split ? [{ of: null, name: t().allBrackets, total: split.all }, { of: 'main', name: main, total: split.main }, { of: 'side', name: side, total: split.side }] as const : [];
  });

  // The same page read again keeps the cards it has.
  let key = $derived(detail.key);
  $effect(() => {
    key;
    bracket;
    shown = CARDS;
  });

  $effect(() => {
    shown;
    return whenSeen(sentinel, () => (shown += CARDS));
  });

  const labelOf = ({ label }: BracketCard) => (label === null ? null : label.kind === 'event' ? label.name : t().brackets[label.kind]);

  function under({ finished, placement, entrants }: BracketCard): string {
    if (placement === null) return '';
    if (!finished) return t().soFar;
    return entrants === null ? '' : t().ofEntrants(fmt(entrants));
  }
</script>

{#snippet record({ won, lost }: SetTotal)}<WinLoss value={wonLost(won, lost)} />{/snippet}

<section class="tp">
  <header class="head">
    {#if detail.faces.length > 0}<div class="art"><TeamArt faces={detail.faces} under /></div>{/if}
    <div class="info">
      <h2>{#if detail.key !== null}<TourneyIcon src={detail.icon} px={phone.current ? 64 : 68} />{/if}<span>{detail.name ?? t().allTourneys}</span></h2>
      <div class="nums">
        <div><b>{@render record(detail.total)}</b><small>{t().sets}</small></div>
        <div><b>{rateOf(detail.total)}</b><small>{t().winRate}</small></div>
        <div class="sm">
          <b><WinLoss value={wonLost(detail.total.gamesWon, detail.total.gamesLost)} /></b><small>{t().games}</small>
        </div>
        {#if detail.best !== null}<div class="sm best"><b>{t().placeOf(detail.best)}</b><small>{t().bestResult}</small></div>{/if}
      </div>
    </div>
  </header>
  {#if parts.length > 0}
    <div class="parts">
      {#each parts as { of, name, total } (of)}
        <button class:on={of === bracket} aria-pressed={of === bracket} onclick={() => onbracket(of)}>
          <small>{name}</small><b>{@render record(total)}</b><i>{rateOf(total)}</i>
        </button>
      {/each}
    </div>
  {/if}
  <p class="cap">{t().tourneyCounts}</p>
  {#each detail.cards.slice(0, shown) as card (card.id)}
    {@const edition = editionOf(card.tourney)}
    {@const label = labelOf(card)}
    <article class="card" class:gold={isGold(card)} class:mixed={detail.key === null}>
      <div class="nm">
        {#if detail.key === null}<TourneyIcon src={card.icon} px={52} />{/if}
        <div>
          {#if detail.key === null}<span class="series">{card.series}</span>{/if}
          {#if detail.key !== null || edition !== card.series}<b>{edition}</b>{/if}
          {#if label}<span class="label" class:side={card.side}>{label}</span>{/if}
          <small>{dayLabel(card.atMs, now)}</small>
        </div>
      </div>
      <div class="place">{#if card.placement !== null}<b>{t().placeOf(card.placement)}</b><small>{under(card)}</small>{/if}</div>
      <div class="rec">{@render record(card.total)}</div>
      <div class="run">
        {#each card.sets as set (set.seriesId)}
          {@const names = set.names.join(' + ')}
          <button class="tile {set.outcome}" onclick={() => onopen(set.seriesId, card.seriesKey)}>
            <span class="top"
              >{#each set.faces as face, i (i)}<Face {face} size={phone.current ? 'sm' : 'md'} side="them" />{/each}<b>{set.score?.join('-') ?? '–'}</b></span
            >
            <span class="who" use:tooltip={names}>{names || '–'}</span>
            <small>{roundOf(set.rounds.map((round) => ({ round })), true)}</small>
          </button>
        {/each}
      </div>
    </article>
  {/each}
  {#if detail.cards.length > shown}<div class="sentinel" bind:this={sentinel}></div>{/if}
</section>

<style>
  /* The cards follow the page's own width, which is not the window's beside the list. */
  .tp {
    container-type: inline-size;
    min-width: 0;
  }
  .head {
    --ground: var(--panel);
    position: relative;
    overflow: hidden;
    min-height: 176px;
    box-sizing: border-box;
    padding: 20px;
    border-left: 4px solid var(--gold);
    background: var(--panel);
  }
  .art {
    position: absolute;
    inset: 0 0 0 auto;
    width: max(32%, calc(100% - 590px));
  }
  .info {
    position: relative;
  }
  h2 {
    display: flex;
    align-items: center;
    gap: 14px;
    max-width: 62%;
    margin: 0 0 14px;
    font: italic 700 34px/1.05 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
    text-wrap: balance;
  }
  h2 span {
    min-width: 0;
    overflow-wrap: break-word;
  }
  .nums {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 12px 30px;
  }
  .nums div {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .nums b,
  .parts b,
  .parts i,
  .place b,
  .rec,
  .top b {
    font: italic 700 60px/0.95 var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .nums .sm b {
    font-size: 32px;
    line-height: 1.1;
  }
  .best b,
  .gold .place b {
    color: var(--gold);
  }
  .nums small,
  .parts small {
    color: var(--dim);
    font: italic 700 13px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .parts {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 5px;
    margin-top: 6px;
  }
  .parts button {
    all: unset;
    box-sizing: border-box;
    display: grid;
    grid-template-columns: auto 1fr;
    align-items: baseline;
    gap: 5px 12px;
    min-width: 0;
    padding: 10px 14px 11px;
    cursor: pointer;
    border-bottom: 3px solid transparent;
    background: var(--panel);
  }
  .parts button:hover {
    background: var(--panel2);
  }
  .parts button.on {
    border-color: var(--gold);
    background: var(--panel2);
  }
  .parts small {
    grid-column: 1 / -1;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .parts b {
    font-size: 30px;
    line-height: 1;
  }
  .parts i {
    color: var(--dim);
    font-size: 20px;
    line-height: 1;
  }
  .parts button:focus-visible,
  .tile:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -2px;
  }
  .cap {
    margin: 10px 0 14px;
    color: var(--dim);
    font-size: 14px;
  }
  .card {
    display: grid;
    grid-template-columns: 128px 96px 54px minmax(0, 1fr);
    align-items: center;
    gap: 12px;
    margin-bottom: 6px;
    padding: 12px 14px;
    border-left: 4px solid var(--line);
    background: var(--panel);
  }
  .card.mixed {
    grid-template-columns: 216px 96px 54px minmax(0, 1fr);
  }
  .card.gold {
    border-color: var(--gold);
  }
  .nm {
    display: flex;
    gap: 12px;
    min-width: 0;
  }
  .nm div {
    min-width: 0;
    overflow-wrap: break-word;
  }
  .nm b,
  .series {
    display: block;
    font: italic 700 22px/1.1 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
  }
  .series {
    color: var(--gold);
    font-size: 15px;
  }
  .label {
    display: block;
    margin: 2px 0;
    color: var(--gold);
    font: 600 13px/1.2 var(--font);
  }
  .label.side {
    color: #c9a7ff;
  }
  .nm small,
  .place small,
  .tile small {
    color: var(--dim);
    font-size: 13px;
  }
  .place b {
    display: block;
    font-size: 30px;
    line-height: 1;
  }
  .rec {
    font-size: 26px;
    line-height: 1;
  }
  .run {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(146px, 1fr));
    gap: 6px;
  }
  .tile {
    all: unset;
    box-sizing: border-box;
    min-width: 0;
    padding: 6px 7px 7px;
    cursor: pointer;
    border-bottom: 3px solid var(--line);
    background: var(--panel2);
  }
  .tile:hover {
    background: #242833;
  }
  .tile.win {
    border-color: var(--me);
  }
  .tile.loss {
    border-color: var(--them);
  }
  .top {
    display: flex;
    align-items: center;
    gap: 3px;
  }
  .top b {
    margin-left: auto;
    font-size: 24px;
    line-height: 1;
  }
  .win .top b {
    color: var(--me);
  }
  .loss .top b {
    color: var(--them);
  }
  .who,
  .tile small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .who {
    margin-top: 6px;
    font: 600 14px var(--font);
  }
  .sentinel {
    height: 1px;
  }
  @container (max-width: 760px) {
    .nums {
      column-gap: 20px;
    }
    .card,
    .card.mixed {
      grid-template-columns: minmax(0, 1fr) auto auto;
      gap: 10px 16px;
      padding: 12px;
    }
    .place {
      text-align: right;
    }
    .run {
      grid-column: 1 / -1;
    }
  }
  :global(html.phone) .head {
    --art: 190px;
    min-height: 0;
    padding: 150px 14px 16px;
    border-top: 4px solid var(--gold);
    border-left: 0;
  }
  :global(html.phone) .head:not(:has(.art)) {
    padding-top: 16px;
  }
  :global(html.phone) .art {
    inset: 0 0 auto;
    width: 100%;
    height: var(--art);
  }
  :global(html.phone) h2 {
    max-width: none;
    margin-bottom: 12px;
    font-size: 30px;
  }
  :global(html.phone) .nums {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 12px 16px;
  }
  :global(html.phone) .nums b {
    font-size: 52px;
  }
  :global(html.phone) .nums .sm b {
    font-size: 27px;
  }
  :global(html.phone) .parts button {
    padding: 9px 10px 10px;
  }
  :global(html.phone) .parts b {
    font-size: 26px;
  }
  :global(html.phone) .parts i {
    font-size: 17px;
  }
  :global(html.phone) .place b {
    font-size: 26px;
  }
  :global(html.phone) .run {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
</style>
