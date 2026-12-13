<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { Range, RivalDetail } from '../lib/types';
  import { RANGES } from '../lib/types';
  import { dayLabel } from '../lib/when';
  import Face from './Face.svelte';
  import HistoryRow from './HistoryRow.svelte';
  import Ring from './Ring.svelte';
  import RivalryLine from './RivalryLine.svelte';
  import TeamVsRows from './TeamVsRows.svelte';

  // One rival over a range. The header's name, faces and first/last met are all time; the
  // range switch changes the numbers and every block under them, never the list.
  let {
    detail,
    range,
    onrange,
    onopen,
    onall,
    mode,
    modeName,
  }: {
    detail: RivalDetail;
    range: Range;
    onrange: (r: Range) => void;
    onopen: (seriesId: string) => void;
    onall: () => void;
    mode?: string;
    modeName: string;
  } = $props();

  const fmt = new Intl.NumberFormat('en-US');
  const now = Date.now();
  let emptyText = $derived(
    mode && range === 'all' ? t().noSetsInMode : t().noSetsAgainst(detail.name, range),
  );
  let met = $derived([dayLabel(detail.firstAtMs, now), dayLabel(detail.lastAtMs, now)]);
  const half = (record: string, i: number) => record.split('-')[i] ?? '';
</script>

<section class="panel">
  <header class="head">
    {#if detail.faces.length > 0}
      <span class="faces">{#each detail.faces as face, i (i)}<Face {face} size="xl" side="them" />{/each}</span>
    {/if}
    <div class="info">
      <small class="kick">{mode ? t().rivalKickIn(modeName, met[0], met[1]) : t().rivalKick(met[0], met[1])}</small>
      <h2>{detail.name}</h2>
      <div class="nums">
        <div>
          <span class="rv" class:none={detail.setsWin === null}
            ><b><span class="w">{half(detail.sets, 0)}</span>-<span class="l">{half(detail.sets, 1)}</span></b><Ring
              win={detail.setsWin}
              pct={detail.setsPct}
              what="sets"
              size={18}
            /></span
          ><small>{t().sets}</small>
        </div>
        <div>
          <span class="rv" class:none={detail.gamesWin === null}
            ><b><span class="w">{half(detail.games, 0)}</span>-<span class="l">{half(detail.games, 1)}</span></b><Ring
              win={detail.gamesWin}
              pct={detail.gamesPct}
              what="games"
              size={18}
            /></span
          ><small>{t().games}</small>
        </div>
        <div><b>{detail.setsPlayed}</b><small>{t().setsPlayed}</small></div>
        <div><b>{detail.gamesPlayed}</b><small>{t().gamesPlayed}</small></div>
      </div>
    </div>
    <div class="seg" role="group" aria-label={t().range}>
      {#each RANGES as r (r)}
        <button class:on={r === range} aria-pressed={r === range} onclick={() => onrange(r)}><span>{t().ranges[r]}</span></button>
      {/each}
    </div>
  </header>

  {#if detail.empty}
    <p class="note">{emptyText}</p>
  {:else}
    <RivalryLine steps={detail.steps} total={detail.stepsTotal} />
    {#key detail.id}
      <div class="blocks">
        <TeamVsRows title={t().theirTeams} rows={detail.theirTeams} side="them" />
        <TeamVsRows title={t().yourTeamsVs} rows={detail.myTeams} side="me" />
        <div class="sets">
          <div class="h">
            {t().sets}
            {#if detail.setsTotal > 0}<button class="all" onclick={onall}>{t().allNArrow(fmt.format(detail.setsTotal))}</button>{/if}
          </div>
          {#each detail.setsRows as row (row.seriesId)}
            <HistoryRow {row} showMine={false} {onopen} {mode} compact dated />
          {/each}
        </div>
      </div>
    {/key}
  {/if}
</section>

<style>
  .panel {
    min-width: 0;
  }
  .head {
    display: flex;
    gap: 16px;
    align-items: center;
    padding: 14px 18px;
    /* Over an opaque panel layer: a stop going from see-through red straight to the panel colour drew a white
       diagonal seam in WebView2's compositor. */
    background:
      linear-gradient(100deg, rgba(255, 70, 85, 0.16), rgba(255, 70, 85, 0.02) 50%, transparent),
      var(--panel);
    border-left: 3px solid var(--them);
  }
  .faces {
    display: flex;
    gap: 3px;
    flex: none;
  }
  .info {
    flex: 1 1 auto;
    min-width: 0;
  }
  .kick {
    display: block;
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.14em;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  h2 {
    margin: 4px 0 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: italic 700 40px/1 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
  }
  .nums {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 26px;
    margin-top: 10px;
  }
  .nums div {
    display: flex;
    flex-direction: column;
  }
  .rv {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .nums b {
    font: italic 700 28px/1 var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .nums small {
    margin-top: 4px;
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.14em;
    text-transform: uppercase;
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
  .seg {
    display: flex;
    flex: none;
    align-self: flex-start;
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
  .note {
    margin: 14px 0;
    color: var(--dim);
  }
  .blocks {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1.15fr);
    gap: 14px;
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
  .all {
    all: unset;
    cursor: pointer;
    margin-left: auto;
    color: var(--lime);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
  }
  .all:focus-visible {
    outline: 1px solid var(--txt);
  }
  @media (max-width: 1250px) {
    .blocks {
      grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    }
    .blocks .sets {
      grid-column: 1 / -1;
    }
  }
  :global(html.phone) .head {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0 14px;
    padding: 12px 14px;
  }
  :global(html.phone) .faces :global(.face) {
    --px: 64px !important;
  }
  :global(html.phone) .info {
    display: contents;
  }
  :global(html.phone) .faces {
    grid-row: 1 / span 2;
  }
  :global(html.phone) .kick,
  :global(html.phone) h2 {
    grid-column: 2;
  }
  :global(html.phone) .nums {
    grid-column: 1 / -1;
  }
  :global(html.phone) .seg {
    grid-column: 1 / -1;
    justify-self: start;
    margin: 12px 3px 0;
  }
  :global(html.phone) .kick {
    white-space: normal;
  }
  :global(html.phone) h2 {
    font-size: 28px;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  :global(html.phone) .seg button {
    padding: 7px 9px;
  }
  :global(html.phone) .blocks {
    grid-template-columns: minmax(0, 1fr);
  }
</style>
