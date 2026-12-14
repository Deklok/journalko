<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { tooltip } from '../lib/tooltip.svelte';
  import type { HistoryRow } from '../lib/types';
  import { nameParts } from '../lib/names';
  import { phone } from '../lib/phone.svelte';
  import { rowSub } from '../lib/rowSub';
  import { saysOf, type Place } from '../lib/tourneys';
  import { whenLabel } from '../lib/when';
  import Face from './Face.svelte';
  import Mode from './Mode.svelte';
  import MomentumLine from './MomentumLine.svelte';
  import RivalName from './RivalName.svelte';

  // `compact`: the row of the narrow list beside an open set (the day is in the group header, so
  // only the time shows). `picked`: the set open beside the list.
  let {
    row,
    showMine,
    onopen,
    compact = false,
    picked = false,
    tag = null,
    tight = false,
    dated = false,
    roomy = false,
    mode,
    place,
    onrival,
  }: {
    row: HistoryRow;
    showMine: boolean;
    onopen: (seriesId: string) => void;
    compact?: boolean;
    picked?: boolean;
    // A label beside the name: Home's "Last set".
    tag?: string | null;
    // A half-width list (Home, Characters): no mode column, a shorter line.
    tight?: boolean;
    // A compact row in a list with no day headers (a character's sets): the short day in place of the time.
    dated?: boolean;
    // A shared profile's row: bigger names and faces. On a phone the name has the first line and both teams are under it.
    roomy?: boolean;
    // The list's: with one series, a set says only that one.
    mode?: string;
    // In History: what the row says of its tournaments follows the title over it.
    place?: Place;
    // Given: each opponent name with an id is a link to that rival's page. Left out (the Rivals tab's own rows): plain names.
    onrival?: (id: string) => void;
  } = $props();

  let when = $derived(whenLabel(row.startedAtMs, Date.now()));
  // No opponent means no stats were saved: the row stays, dim and compact.
  let bare = $derived(row.theirNames.length === 0 && row.theirFaces.length === 0);
  let parts = $derived(nameParts(row.theirNames, row.theirIds));
  let says = $derived(place || dated ? saysOf(row, mode, place ?? 'alone', phone.current) : null);
  // Home's computer row has the line, the tags and the time where the others say it.
  let under = $derived(tight && !compact ? saysOf(row, undefined, 'turns', true) : null);
  // Both names, or a name and its round, take the time's place and the chart's.
  let long = $derived(!!says?.name && !dated);
  let sub = $derived(rowSub(says ? { ...row, lobby: null } : row, Date.now(), long ? null : dated));
</script>

<!-- The +N? mark sits beside the score, so a partly scored set keeps its two lines and the row its height. -->
{#snippet score()}
  <span class="top"
    ><b>{row.score ? `${row.score[0]}-${row.score[1]}` : '–'}</b>{#if row.unscored > 0}<i
        class="unscored"
        use:tooltip={t().gamesWithoutStats}
        aria-label={t().gamesWithoutStats}>+{row.unscored}?</i
      >{/if}</span
  >
{/snippet}

{#snippet bracket(said: { name: string; round: string })}
  {#if said.name}<i class="name">{said.name}</i>{/if}{#if said.round}<i class="round">{said.name && ' · '}{said.round}</i>{/if}
{/snippet}

{#snippet names()}
  {#if bare}{t().noStatsSaved}{:else}{#each parts as p, i}{#if i > 0}{' + '}{/if}<RivalName name={p.name} id={p.id} {onrival} />{/each}{/if}
{/snippet}

{#if roomy && phone.current}
  <button
    class="r stacked"
    data-series={row.seriesId}
    class:bare
    class:win={row.outcome === 'win'}
    class:loss={row.outcome === 'loss'}
    class:even={row.outcome === 'even'}
    onclick={() => onopen(row.seriesId)}
  >
    <span class="res">
      {@render score()}
      <small>{t().outcome[row.outcome]}</small>
    </span>
    <span class="in">
      {#if bare || parts.length > 0}<span class="nm">{bare ? t().noStatsSaved : row.theirNames.join(' + ')}</span>{/if}
      <span class="sides" class:long={row.duoPartner}>
        <span class="team">{#each row.myFaces as face}<Face {face} size="md" side="me" />{/each}</span>
        {#if !bare}
          <span class="vs">{t().vs}</span>
          <span class="team">{#each row.theirFaces as face}<Face {face} size="md" side="them" />{/each}</span>
        {/if}
        <small>{sub}</small>
      </span>
    </span>
  </button>
{:else if compact}
  <button
    class="c"
    data-series={row.seriesId}
    class:both={showMine}
    class:long
    class:bare
    class:picked
    aria-current={picked ? 'true' : undefined}
    class:win={row.outcome === 'win'}
    class:loss={row.outcome === 'loss'}
    class:even={row.outcome === 'even'}
    class:live={row.outcome === 'open'}
    onclick={() => onopen(row.seriesId)}
  >
    <span class="res">
      {@render score()}
      <small>{t().outcome[row.outcome]}</small>
    </span>
    {#if showMine}
      <span class="team">{#each row.myFaces as face}<Face {face} size="xs" side="me" />{/each}</span>
      <span class="vs">{bare ? '' : t().vs}</span>
    {/if}
    <span class="team">{#each row.theirFaces as face}<Face {face} size="xs" side="them" />{/each}</span>
    <span class="who">
      {#if bare || parts.length > 0}<span class="nm" use:tooltip={row.theirNames.join(' + ')}>{@render names()}</span>{/if}
      {#if says}
        <small class="tourney" use:tooltip={[says.name, says.round, sub].filter(Boolean).join(' · ')}
          >{@render bracket(says)}{#if sub}<span class:day={dated}>{' · '}{sub}</span>{/if}</small
        >
      {:else}
        <small class:tn={row.lobbyKind === 'tournament'} use:tooltip={sub}>{sub}</small>
      {/if}
    </span>
    {#if !long}<span class="ln"><MomentumLine line={row.line} size="row" /></span>{/if}
  </button>
{:else}
<button
  class="r"
  class:tight
  class:roomy
  class:long
  data-series={row.seriesId}
  class:both={showMine}
  class:bare
  class:win={row.outcome === 'win'}
  class:loss={row.outcome === 'loss'}
  class:even={row.outcome === 'even'}
  class:live={row.outcome === 'open'}
  onclick={() => onopen(row.seriesId)}
>
  <span class="res">
    {@render score()}
    <small>{t().outcome[row.outcome]}</small>
  </span>
  {#if showMine}
    <span class="team my">{#each row.myFaces as face}<Face {face} size={roomy ? 'ml' : 'md'} side="me" />{/each}</span>
    <span class="vs">{bare ? '' : t().vs}</span>
  {/if}
  <span class="team their">{#each row.theirFaces as face}<Face {face} size={roomy ? 'ml' : 'md'} side="them" />{/each}</span>
  {#if under}
    <span class="who">
      <span class="nm">{@render names()}</span>
      <small class="tourney" use:tooltip={[under.name, under.round].filter(Boolean).join(' · ')}>{@render bracket(under)}</small>
    </span>
  {:else}
    <span class="nm">{@render names()}</span>
  {/if}
  {#if !long}<span class="ln"><MomentumLine line={row.line} size="row" /></span>{/if}
  <span class="tags">
    {#if tag}<span class="tg last">{tag}</span>{/if}
    {#if row.swap}<span class="tg sw">{t().swapTag}</span>{/if}
    {#if row.duoPartner}<span class="tg du">{t().duoTag(row.duoPartner)}</span>{/if}
  </span>
  <span class="md"
    >{#if says}<Mode text={says.name} kept={[says.name && says.round ? '· ' : '', says.round].join('')} kind="tournament" />{:else if row.lobby}<Mode text={row.lobby} kind={row.lobbyKind} />{/if}</span
  >
  {#if !long}<span class="when"><b>{when[0]}</b>{when[1]}</span>{/if}
</button>
{/if}

<style>
  .r {
    display: grid;
    grid-template-columns: 74px 94px minmax(0, 1fr) 120px 150px 96px 62px;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 40px;
    box-sizing: border-box;
    background: linear-gradient(90deg, var(--panel), var(--panel) 60%, rgba(17, 19, 24, 0.6));
    border: 0;
    margin-bottom: 5px;
    padding: 5px 12px 5px 0;
    clip-path: polygon(0 0, 100% 0, calc(100% - 10px) 100%, 0 100%);
    cursor: pointer;
    font: inherit;
    color: inherit;
    text-align: left;
  }
  .r.both {
    grid-template-columns: 74px 94px 22px 94px minmax(0, 1fr) 120px 150px 96px 62px;
  }
  .r.tight {
    grid-template-columns: 80px 86px minmax(0, 1fr) 104px auto 64px;
    gap: 8px;
  }
  .r.tight .md {
    display: none;
  }
  .r:hover {
    background: var(--panel2);
  }
  .r:focus-visible {
    outline: none;
    background: var(--panel2);
    box-shadow: inset 0 0 0 1px #5a6273;
  }
  .res {
    align-self: stretch;
    display: flex;
    flex-direction: column;
    justify-content: center;
    padding-left: 14px;
    margin: -5px 0;
    border-left: 4px solid var(--line);
  }
  .res b {
    font: italic 700 24px/1 var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .res small {
    margin-top: 2px;
    font: italic 700 10px var(--disp);
    letter-spacing: 0.14em;
    white-space: nowrap;
  }
  .res small:empty {
    display: none;
  }
  .top {
    display: flex;
    align-items: baseline;
    gap: 3px;
    white-space: nowrap;
  }
  .unscored {
    color: var(--dim);
    font: italic 600 10px var(--disp);
    letter-spacing: 0.02em;
  }
  .c .unscored {
    font-size: 9px;
  }
  .win .res {
    border-color: var(--me);
    background: linear-gradient(90deg, rgba(205, 245, 100, 0.13), transparent);
  }
  .win .res small {
    color: var(--me);
  }
  .loss .res {
    border-color: var(--them);
    background: linear-gradient(90deg, rgba(255, 70, 85, 0.13), transparent);
  }
  .loss .res small {
    color: var(--them);
  }
  .even .res small {
    color: var(--dim);
  }
  .live .res {
    border-color: var(--gold);
    background: linear-gradient(90deg, rgba(255, 200, 61, 0.13), transparent);
  }
  .live .res small {
    color: var(--gold);
  }
  .team {
    display: flex;
    gap: 4px;
    min-width: 0;
    overflow: hidden;
  }
  .vs {
    font: italic 700 12px var(--disp);
    font-stretch: 75%;
    color: var(--dim);
    text-align: center;
  }
  .nm {
    font: 600 14px var(--font);
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tags {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    min-width: 0;
    overflow: hidden;
  }
  .tg {
    flex: none;
    max-width: 100%;
    box-sizing: border-box;
    overflow: hidden;
    text-overflow: ellipsis;
    padding: 2px 7px;
    transform: skewX(-10deg);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .tg.sw {
    background: rgba(255, 200, 61, 0.16);
    color: var(--gold);
  }
  .tg.last {
    background: var(--txt);
    color: var(--ink);
  }
  .tg.du {
    flex: 0 1 auto;
    background: rgba(205, 245, 100, 0.16);
    color: var(--me);
  }
  .md {
    min-width: 0;
  }
  .r.long .md {
    grid-column: span 3;
  }
  .when {
    text-align: right;
    color: var(--dim);
    font-size: 11px;
    line-height: 1.25;
    white-space: nowrap;
  }
  .when b {
    display: block;
    color: var(--txt);
    font-size: 12px;
    font-weight: 600;
  }
  .r.bare {
    opacity: 0.55;
  }
  .r.bare .res b {
    font-size: 16px;
    color: var(--dim);
  }
  .r.bare .nm {
    font: 400 12px var(--font);
    color: var(--dim);
  }
  .c {
    display: grid;
    grid-template-columns: 66px auto minmax(0, 1fr) 104px;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 38px;
    box-sizing: border-box;
    background: var(--panel);
    border: 0;
    margin-bottom: 4px;
    padding: 4px 8px 4px 0;
    cursor: pointer;
    font: inherit;
    color: inherit;
    text-align: left;
  }
  .c.both {
    grid-template-columns: 66px auto 14px auto minmax(0, 1fr) 84px;
  }
  .c:hover {
    background: var(--panel2);
  }
  .c:focus-visible {
    outline: none;
    background: var(--panel2);
    box-shadow: inset 0 0 0 1px #5a6273;
  }
  .c.picked {
    background: var(--panel2);
    box-shadow: inset 0 0 0 1px rgba(205, 245, 100, 0.55);
  }
  .c .res {
    padding-left: 10px;
    margin: -4px 0;
  }
  .c .res b {
    font-size: 20px;
  }
  .c .res small {
    font-size: 9px;
  }
  .c .vs {
    font-size: 10px;
  }
  .c .team {
    gap: 3px;
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.25;
  }
  .c .who .nm {
    font-size: 13px;
  }
  .who small {
    color: var(--dim);
    font-size: 11px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .who .tourney {
    display: flex;
  }
  .tourney > * {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: pre;
  }
  .who .tn,
  .tourney i {
    color: var(--gold);
    font-style: normal;
  }
  /* What gives way first: the tags after the round, then the name. */
  .tourney .name {
    flex-shrink: 1000;
  }
  /* Even a part of a pixel taken from the round would end it in "…". */
  .r .tourney .round {
    flex-shrink: 0;
    max-width: 100%;
  }
  .tourney span:not(.day) {
    flex-shrink: 1000000;
  }
  .c.long .who {
    grid-column: -3 / -1;
  }
  .c.bare {
    opacity: 0.55;
  }
  .c.bare .res b {
    font-size: 15px;
    color: var(--dim);
  }
  .c.bare .nm {
    font: 400 12px var(--font);
    color: var(--dim);
  }
  .ln {
    min-width: 0;
  }
  @media (max-width: 640px) {
    .r {
      gap: 6px;
      grid-template-columns: 72px 88px minmax(0, 1fr) 70px 84px 56px;
    }
    .r.both {
      grid-template-columns: 72px 88px 16px 88px minmax(0, 1fr) 70px 84px 56px;
    }
    .res {
      padding-left: 10px;
    }
    .md {
      display: none;
    }
  }
  :global(html.phone) .c {
    grid-template-columns: 66px auto minmax(0, 1fr) 58px;
    min-height: 48px;
    margin-bottom: 5px;
  }
  :global(html.phone) .c.both {
    grid-template-columns: 66px auto 14px auto minmax(0, 1fr);
  }
  :global(html.phone) .c.both .ln {
    display: none;
  }
  :global(html.phone) .c.both .who {
    grid-column: auto;
  }
  :global(html.phone) .c:not(.both) .team :global(.face) {
    --px: 36px !important;
  }
  :global(html.phone) .c .res b {
    font-size: 23px;
  }
  :global(html.phone) .c .res small {
    font-size: 11px;
    letter-spacing: 0.06em;
  }
  :global(html.phone) .who .nm {
    font-size: 14px;
  }
  .r.roomy {
    grid-template: auto / 92px 108px 24px 108px minmax(0, 1fr) 104px 120px 84px 78px;
    min-height: 64px;
    margin-bottom: 6px;
    padding: 6px 14px 6px 0;
  }
  .r.roomy .res {
    margin: -6px 0;
  }
  .roomy .res b {
    font-size: 28px;
  }
  .roomy .res small,
  .roomy .vs,
  .roomy .unscored {
    font-size: 13px;
  }
  .r.roomy:not(.bare) .nm {
    font-size: 20px;
    line-height: 1.15;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .roomy .tags {
    flex-wrap: wrap;
  }
  .roomy .tg {
    font-size: 12px;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .roomy .when {
    font-size: 14px;
  }
  .roomy .when b {
    font-size: 15px;
  }
  /* Two lines beside the faces: the name and the day, then the line, the tags and the lobby. */
  @media (max-width: 1040px) {
    .r.roomy {
      grid-template: 'res my vs their name name when' auto 'res my vs their line tags lobby' auto / 80px 108px 22px 108px 84px minmax(0, 1fr) 84px;
      gap: 4px 8px;
    }
    .roomy .res {
      grid-area: res;
    }
    .roomy .my {
      grid-area: my;
    }
    .roomy .vs {
      grid-area: vs;
    }
    .roomy .their {
      grid-area: their;
    }
    .roomy .nm {
      grid-area: name;
    }
    .roomy .ln {
      grid-area: line;
    }
    .roomy .tags {
      grid-area: tags;
      justify-content: flex-start;
    }
    .roomy .md {
      display: block;
      grid-area: lobby;
      justify-self: end;
    }
    .roomy .when {
      grid-area: when;
    }
  }
  .r.stacked {
    grid-template-columns: 74px minmax(0, 1fr);
    gap: 10px;
    margin-bottom: 6px;
    padding: 8px 12px 8px 0;
    clip-path: none;
  }
  .stacked .res {
    margin: -8px 0;
    padding-left: 12px;
  }
  .stacked .res b {
    font-size: 27px;
  }
  .stacked .res small {
    font-size: 13px;
  }
  .in {
    display: grid;
    gap: 6px;
    min-width: 0;
  }
  .r.stacked:not(.bare) .nm {
    font-size: 18px;
    line-height: 1.2;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .sides {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .sides .team {
    flex: none;
    gap: 3px;
  }
  .sides small {
    flex: 1 1 60px;
    color: var(--dim);
    font-size: 14px;
    line-height: 1.25;
    text-align: right;
  }
  .sides.long small {
    flex-basis: 100%;
    text-align: left;
  }
  @media (max-width: 375px) {
    .sides .team :global(.face) {
      --px: 37px !important;
    }
  }
</style>
