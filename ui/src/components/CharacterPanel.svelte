<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { CharacterDetail, Range } from '../lib/types';
  import { RANGES } from '../lib/types';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';
  import HistoryRow from './HistoryRow.svelte';
  import Ring from './Ring.svelte';

  let {
    detail,
    range,
    onrange,
    onopen,
    onall,
    onrival,
    mode,
  }: {
    detail: CharacterDetail;
    range: Range;
    onrange: (r: Range) => void;
    onopen: (seriesId: string) => void;
    onall: () => void;
    onrival?: (id: string) => void;
    mode?: string;
  } = $props();

  const SHOWN = 3;
  const fmt = new Intl.NumberFormat('en-US');
  let allWith = $state(false);
  let allAgainst = $state(false);
  $effect(() => {
    detail.key;
    allWith = false;
    allAgainst = false;
  });
  let withRows = $derived(allWith ? detail.playedWith : detail.playedWith.slice(0, SHOWN));
  let againstRows = $derived(allAgainst ? detail.against : detail.against.slice(0, SHOWN));
  let emptyText = $derived(mode && range === 'all' ? t().noSetsInMode : t().noGamesWith(detail.face.name, range));
  const half = (record: string, i: number) => record.split('-')[i] ?? '';
</script>

<section class="panel">
  <header class="head">
    <Face face={detail.face} size="xxl" side="me" />
    <div class="info">
      <div class="top">
        <small class="share">{detail.share}</small>
        <div class="seg" role="group" aria-label={t().range}>
          {#each RANGES as r (r)}
            <button class:on={r === range} aria-pressed={r === range} onclick={() => onrange(r)}><span>{t().ranges[r]}</span></button>
          {/each}
        </div>
      </div>
      <h2>{detail.face.name}</h2>
      <div class="nums">
        <div>
          <span class="rv"><b><span class="w">{half(detail.sets, 0)}</span>-<span class="l">{half(detail.sets, 1)}</span></b><Ring win={detail.setsWin} pct={detail.setsPct} what="sets" size={18} /></span><small>{t().sets}</small>
        </div>
        <div>
          <span class="rv"><b><span class="w">{half(detail.games, 0)}</span>-<span class="l">{half(detail.games, 1)}</span></b><Ring win={detail.gamesWin} pct={detail.gamesPct} what="games" size={18} /></span><small>{t().games}</small>
        </div>
        <div><b>{detail.onPoint}</b><small>{t().onPoint}</small></div>
        <div><b>{detail.bestCombo}</b><small>{t().bestCombo}</small></div>
        {#if detail.lab}<div><b class="lab">{detail.lab}</b><small>{t().inTheLab}</small></div>{/if}
      </div>
    </div>
  </header>

  {#if detail.empty}
    <p class="note">{emptyText}</p>
  {:else}
    <div class="blocks">
      <div class="block">
        <div class="h">{t().perGame}</div>
        {#each detail.perGame as s (s.label)}
          <div class="stat"><span>{s.label}</span><b>{s.value}</b></div>
        {/each}
      </div>
      <div class="block">
        <div class="h">
          {t().playedWith}
          {#if detail.playedWith.length > SHOWN}<button class="all" onclick={() => (allWith = !allWith)}
              >{allWith ? t().fewer : t().allN(fmt.format(detail.playedWith.length))}</button
            >{/if}
        </div>
        {#each withRows as p (p.key)}
          <div class="pair">
            <Face face={p.face} size="xs" side="me" />
            <span class="fz">{#if p.fuse}<Fuse name={p.fuse} />{/if}</span>
            <span class="g">{p.games} {t().gamesLower}</span>
            <span class="rec">{p.record}</span>
            <Ring win={p.win} pct={p.pct} what="games" />
          </div>
        {/each}
        <div class="h gap">
          {t().against} <small>{t().mostFaced}</small>
          {#if detail.against.length > SHOWN}<button class="all" onclick={() => (allAgainst = !allAgainst)}
              >{allAgainst ? t().fewer : t().allN(fmt.format(detail.against.length))}</button
            >{/if}
        </div>
        {#each againstRows as v (v.key)}
          <div class="pair">
            <Face face={v.face} size="xs" side="them" />
            <span class="fz nm">{v.face.name}</span>
            <span class="g">{v.games} {t().gamesLower}</span>
            <span class="rec">{v.record}</span>
            <Ring win={v.win} pct={v.pct} what="games" />
          </div>
        {/each}
      </div>
      <div class="block sets">
        <div class="h">
          {t().setsWith(detail.face.name)}
          {#if detail.setsTotal > 0}<button class="all" onclick={onall}>{t().allNArrow(fmt.format(detail.setsTotal))}</button>{/if}
        </div>
        {#each detail.setsRows as row (row.seriesId)}
          <HistoryRow {row} showMine={false} {onopen} {onrival} {mode} compact dated />
        {/each}
      </div>
    </div>
  {/if}
</section>

<style>
  .panel {
    min-width: 0;
  }
  .head {
    display: flex;
    gap: 20px;
    align-items: center;
    padding: 14px 18px;
    background: linear-gradient(90deg, rgba(205, 245, 100, 0.1), transparent 70%), var(--panel);
    border-left: 3px solid var(--me);
  }
  .info {
    flex: 1 1 auto;
    min-width: 0;
  }
  .top {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 12px;
  }
  .share {
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .seg {
    display: flex;
    flex: none;
    transform: skewX(-10deg);
    border: 1px solid var(--line);
    background: var(--panel2);
  }
  .seg button {
    all: unset;
    cursor: pointer;
    padding: 3px 9px;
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
    background: var(--txt);
    color: var(--ink);
  }
  .seg button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -2px;
  }
  h2 {
    margin: 2px 0 0;
    font: italic 700 38px/1 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
  }
  .nums {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 24px;
    margin-top: 10px;
  }
  .nums div {
    display: flex;
    flex-direction: column;
  }
  .rv {
    display: flex;
    align-items: center;
    gap: 7px;
  }
  .nums b {
    font: italic 700 26px/1 var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .nums small {
    margin-top: 3px;
    color: var(--dim);
    font: italic 700 9px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .w {
    color: var(--me);
  }
  .l {
    color: var(--them);
  }
  .lab {
    color: var(--casual);
  }
  .note {
    color: var(--dim);
    text-align: center;
    margin: 40px 0;
  }
  .blocks {
    display: grid;
    grid-template-columns: minmax(150px, 0.7fr) minmax(0, 1.5fr) minmax(0, 1.3fr);
    gap: 14px;
    margin-top: 14px;
    align-items: start;
  }
  .h {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin-bottom: 6px;
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .h.gap {
    margin-top: 14px;
  }
  .h small {
    letter-spacing: 0;
    text-transform: none;
    font-style: normal;
    font-weight: 400;
  }
  .all {
    all: unset;
    cursor: pointer;
    margin-left: auto;
    color: var(--lime);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
  }
  .stat {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    padding: 6px 10px;
    margin-bottom: 3px;
    background: var(--panel);
  }
  .stat span {
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .stat b {
    font: italic 700 17px var(--disp);
    font-stretch: 75%;
  }
  .pair {
    display: grid;
    grid-template-columns: 26px minmax(0, 1fr) auto auto 14px;
    align-items: center;
    gap: 10px;
    min-height: 32px;
    padding: 2px 10px 2px 4px;
    margin-bottom: 3px;
    background: var(--panel);
    white-space: nowrap;
  }
  .fz {
    min-width: 0;
    overflow: hidden;
  }
  .fz :global(.fuse) {
    margin-top: 0;
  }
  .nm {
    font: italic 700 11px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    text-overflow: ellipsis;
  }
  .g {
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .rec {
    font: italic 700 13px var(--disp);
    font-variant-numeric: tabular-nums;
  }
  @media (max-width: 1250px) {
    .blocks {
      grid-template-columns: minmax(150px, 0.8fr) minmax(0, 1.6fr);
    }
    .blocks .sets {
      grid-column: 1 / -1;
    }
  }
  :global(html.phone) .head {
    gap: 14px;
    padding: 12px 14px;
  }
  :global(html.phone) .head > :global(.face) {
    align-self: flex-start;
    --px: 92px !important;
  }
  :global(html.phone) .share {
    white-space: normal;
  }
  :global(html.phone) .seg button {
    padding: 7px 9px;
  }
  :global(html.phone) h2 {
    font-size: 30px;
  }
  :global(html.phone) .blocks {
    grid-template-columns: minmax(0, 1fr);
  }
</style>
