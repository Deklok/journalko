<script lang="ts">
  import { t as w } from '../lib/i18n/lang.svelte';
  import { tooltip } from '../lib/tooltip.svelte';
  import type { LabTeamCard, LabTeamRow, Range } from '../lib/types';
  import { RANGES } from '../lib/types';
  import { lastLabel } from '../lib/when';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';

  let {
    cards,
    rows,
    range,
    onrange,
    onstar,
  }: {
    cards: LabTeamCard[];
    rows: LabTeamRow[];
    range: Range;
    onrange: (r: Range) => void;
    onstar: (team: string) => void;
  } = $props();

  const ROWS = 4;
  let open = $state(false);
  let shown = $derived(open ? rows : rows.slice(0, ROWS));
  const now = Date.now();
  const fmt = new Intl.NumberFormat('en-US');
</script>

<section class="teams">
  <div class="head">
    <span class="h">{w().labByTeam} <small>{w().labByTeamSub}</small></span>
    <div class="seg" role="group" aria-label={w().range}>
      {#each RANGES as r (r)}
        <button class:on={r === range} aria-pressed={r === range} onclick={() => onrange(r)}><span>{w().ranges[r]}</span></button>
      {/each}
    </div>
  </div>

  {#each cards as c (c.team)}
    <div class="card" class:main={c.main}>
      <div class="faces">{#each c.faces as face, i (i)}<Face {face} size="lg" side="me" />{/each}</div>
      <div class="info">
        <h3>{#each c.faces as face, i (i)}{#if i > 0}<i>+</i><wbr />{/if}{face.name}{/each}</h3>
        {#if c.fuse}<Fuse name={c.fuse} />{/if}
        <div class="nums">
          <div><b class="lab">{c.lab}</b><small>{w().inTheLab}</small></div>
          <div><b>{c.matches}</b><small>{w().inMatches}</small></div>
          <div><b>{c.sessions}</b><small>{w().sessions}</small></div>
          <div><b>{lastLabel(c.lastMs, now)}</b><small>{w().lastLabbed}</small></div>
        </div>
      </div>
      <div class="side">
        <button
          class="star"
          class:on={c.main}
          aria-pressed={c.main}
          use:tooltip={c.main ? w().yourMainTeam : w().makeMain}
          aria-label={c.main ? w().yourMainTeam : w().makeMain}
          onclick={() => !c.main && onstar(c.team)}>{c.main ? '★' : '☆'}</button
        >
        {#if c.note}<p class="note">{c.note}</p>{/if}
      </div>
    </div>
  {/each}

  {#if rows.length > 0}
    <div class="head sub">
      <span class="h">{w().otherTeams}</span>
      <span class="cols"><span>{w().lab}</span><span>{w().matches}</span><span></span></span>
    </div>
    <div class="list" class:open>
      {#each shown as t (t.team)}
        <div class="row" class:main={t.main}>
          <span class="faces">{#each t.faces as face, i (i)}<Face {face} size="sm" side="me" />{/each}</span>
          <span class="fuse">{#if t.fuse}<Fuse name={t.fuse} />{/if}</span>
          <span class="meta">{w().sessionsLast(t.sessions, lastLabel(t.lastMs, now))}</span>
          <span class="cols">
            <b class="lab">{t.lab}</b>
            <b>{t.matches}</b>
            <button
              class="star"
              class:on={t.main}
              aria-pressed={t.main}
              use:tooltip={t.main ? w().yourMainTeam : w().makeMain}
          aria-label={t.main ? w().yourMainTeam : w().makeMain}
              onclick={() => !t.main && onstar(t.team)}>{t.main ? '★' : '☆'}</button
            >
          </span>
        </div>
      {/each}
    </div>
    {#if rows.length > ROWS}
      <button class="more" onclick={() => (open = !open)}>
        <span>{open ? w().fewerUp : w().showAllTeams(fmt.format(rows.length + cards.length))}</span>
      </button>
    {/if}
  {/if}
</section>

<style>
  .teams {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
    margin-bottom: 2px;
  }
  .head.sub {
    margin-top: 8px;
  }
  .h {
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    min-width: 0;
  }
  .h small {
    margin-left: 6px;
    letter-spacing: 0;
    text-transform: none;
    font-style: normal;
    font-weight: 400;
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
  .seg button:focus-visible,
  .star:focus-visible,
  .more:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -2px;
  }
  .card {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr) minmax(120px, 0.45fr);
    align-items: center;
    gap: 18px;
    padding: 12px 16px;
    background: linear-gradient(90deg, rgba(127, 214, 255, 0.08), transparent 70%), var(--panel);
    border-left: 3px solid var(--casual);
  }
  .card.main {
    border-left-color: var(--gold);
  }
  .card .faces {
    display: flex;
    gap: 8px;
  }
  .info {
    min-width: 0;
  }
  h3 {
    margin: 0;
    font: italic 700 24px/1.05 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  h3 i {
    margin: 0 6px;
    color: var(--dim);
    font-size: 0.6em;
  }
  .nums {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 22px;
    margin-top: 8px;
  }
  .nums div {
    display: flex;
    flex-direction: column;
  }
  .nums b {
    font: italic 700 22px/1 var(--disp);
    font-stretch: 75%;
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
  .lab {
    color: var(--casual);
  }
  .side {
    display: flex;
    flex-direction: column;
    align-items: flex-end;
    gap: 6px;
    min-width: 0;
  }
  .note {
    margin: 0;
    color: var(--dim);
    font-size: 12px;
    text-align: right;
  }
  .card.main .note {
    color: var(--txt);
  }
  .star {
    all: unset;
    cursor: pointer;
    color: var(--faint);
    font-size: 15px;
    text-align: center;
    width: 20px;
  }
  .star.on {
    color: var(--gold);
    cursor: default;
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .list.open {
    max-height: calc(8 * 46px);
    overflow-y: auto;
  }
  .row {
    display: grid;
    grid-template-columns: auto auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 12px;
    min-height: 42px;
    padding: 0 8px 0 10px;
    background: var(--panel);
    border-left: 3px solid transparent;
  }
  .row.main {
    border-left-color: var(--gold);
  }
  .row .faces {
    display: flex;
    gap: 3px;
  }
  .fuse :global(.fuse) {
    margin-top: 0;
  }
  .meta {
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cols {
    display: grid;
    grid-template-columns: 72px 64px 20px;
    align-items: center;
    justify-items: end;
    gap: 8px;
  }
  .head .cols span {
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .row .cols b {
    font: italic 700 16px var(--disp);
    font-stretch: 75%;
    white-space: nowrap;
  }
  .more {
    all: unset;
    cursor: pointer;
    align-self: center;
    margin-top: 2px;
    color: var(--lime);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  @media (max-width: 1000px) {
    .card {
      grid-template-columns: auto minmax(0, 1fr);
    }
    .side {
      grid-column: 1 / -1;
      flex-direction: row-reverse;
      justify-content: space-between;
      align-items: center;
    }
    .note {
      text-align: left;
    }
    .h small {
      display: none;
    }
  }
  :global(html.phone) h3 {
    white-space: normal;
  }
  :global(html.phone) .head.sub .h {
    letter-spacing: 0.04em;
    white-space: nowrap;
  }
  :global(html.phone) .row {
    grid-template-columns: auto minmax(0, 1fr) auto;
    gap: 8px;
  }
  :global(html.phone) .meta {
    display: none;
  }
  :global(html.phone) .cols {
    grid-template-columns: 46px 56px 20px;
    gap: 6px;
  }
  :global(html.phone) .list.open {
    max-height: none;
  }
</style>
