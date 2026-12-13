<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { Board, Card } from '../lib/types';
  import Face from './Face.svelte';

  // `hidden`: said in place of the numbers of a player who has none here.
  let { board, hidden = '' }: { board: Board; hidden?: string } = $props();

  // Cards are at least 88 px and grow to their longest champion stat name (Spanish runs longer) while
  // the panel has room; past that a name wraps. None is cut.
  let cols = $derived(
    [
      board.left.length ? `repeat(${board.left.length}, minmax(88px, max-content))` : '',
      '74px 118px 74px',
      board.right.length ? `repeat(${board.right.length}, minmax(88px, max-content))` : '',
    ]
      .filter(Boolean)
      .join(' '),
  );
  let hasSpecial = $derived([...board.left, ...board.right].some((c) => c.special.length > 0));

  // Where a run of characters without numbers starts, and how long it is.
  const hiddenRun = (cards: Card[], at: number) => {
    const none = (c: Card | undefined) => c?.cells.length === 0;
    if (!none(cards[at]) || none(cards[at - 1])) return 0;
    const after = cards.slice(at).findIndex((c) => !none(c));
    return after < 0 ? cards.length - at : after;
  };
  let totalOf = $derived({ mine: board.rows.some((row) => row.mine), theirs: board.rows.some((row) => row.theirs) });

  function side(lead: 'me' | 'them' | 'none', mine: boolean): string {
    if (lead === 'none') return '';
    return (lead === 'me') === mine ? (mine ? 'lead-m' : 'lead-t') : 'lose';
  }
</script>

<div class="scroll">
  <div class="board" style:grid-template-columns={cols}>
    {#each board.left as c}
      <div class="cd hd m">
        <Face face={c.face} size="lg" side="me" />
        <b>{c.face.name}</b>
        {#if c.player}<small class="pn">{c.player}</small>{/if}
        {#if c.games}<small class="gl">{c.games}</small>{/if}
      </div>
    {/each}
    <div class="tot hd">{totalOf.mine ? board.myTotalLabel : ''}</div>
    <div class="lb hd"></div>
    <div class="tot hd">{totalOf.theirs ? board.theirTotalLabel : ''}</div>
    {#each board.right as c}
      <div class="cd hd t">
        <Face face={c.face} size="lg" side="them" />
        <b>{c.face.name}</b>
        {#if c.player}<small class="pn">{c.player}</small>{/if}
        {#if c.games}<small class="gl">{c.games}</small>{/if}
      </div>
    {/each}

    {#each board.rows as row, i}
      {@render numbers(board.left, i, 'm')}
      <div class="tot {side(row.lead, true)}">{row.mine}</div>
      <div class="lb">{row.label}</div>
      <div class="tot {side(row.lead, false)}">{row.theirs}</div>
      {@render numbers(board.right, i, 't')}
    {/each}

    {#if hasSpecial}
      {#each board.left.filter((c) => c.cells.length) as c}
        {@render special(c.special, 'm')}
      {/each}
      <div class="gap"></div>
      <div class="lb spl">{t().champSpecific}</div>
      <div class="gap"></div>
      {#each board.right.filter((c) => c.cells.length) as c}
        {@render special(c.special, 't')}
      {/each}
    {/if}
  </div>
</div>

<!-- A run without numbers is one cell from the first row to the last. -->
{#snippet numbers(cards: Card[], i: number, s: 'm' | 't')}
  {#each cards as c, at}
    {@const run = hiddenRun(cards, at)}
    {#if c.cells.length}
      <div class="cd {s}"><span class:best={c.cells[i]?.best}>{c.cells[i]?.text ?? ''}</span></div>
    {:else if i === 0 && run}
      <div class="cd no" style:grid-column="span {run}" style:grid-row="span {board.rows.length + (hasSpecial ? 1 : 0)}">{hidden}</div>
    {/if}
  {/each}
{/snippet}

{#snippet special(stats: [string, string][], s: 'm' | 't')}
  <div class="cd sp {s}" class:none={stats.length === 0}>
    {#each stats as [k, v]}
      <span class="st"><em>{k}</em><b>{v}</b></span>
    {:else}
      –
    {/each}
  </div>
{/snippet}

<style>
  .scroll {
    overflow-x: auto;
    padding-bottom: 4px;
  }
  .board {
    display: grid;
    width: max-content;
    max-width: 100%;
    margin: 0 auto;
    column-gap: 6px;
    font-variant-numeric: tabular-nums;
  }
  .board > div {
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 0;
    height: 28px;
    font-size: 13px;
  }
  .board > .cd {
    background: var(--panel);
  }
  .board > .cd.hd {
    height: auto;
    min-height: 106px;
    box-sizing: border-box;
    flex-direction: column;
    justify-content: flex-start;
    gap: 3px;
    padding: 6px 4px 5px;
    border-top: 3px solid var(--me);
    background: linear-gradient(180deg, rgba(205, 245, 100, 0.14), var(--panel) 70%);
  }
  .board > .cd.hd.t {
    border-top-color: var(--them);
    background: linear-gradient(180deg, rgba(255, 70, 85, 0.14), var(--panel) 70%);
  }
  .cd.hd b {
    max-width: 100%;
    box-sizing: border-box;
    padding: 0 0.15em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: italic 700 13px/1.3 var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .cd.hd small {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font: 700 9px var(--disp);
    letter-spacing: 0.08em;
    line-height: 11px;
  }
  .cd.hd small.pn {
    color: var(--dim);
    font-weight: 400;
    letter-spacing: 0.02em;
    font-size: 10px;
  }
  .cd.hd small.gl {
    color: var(--gold);
  }
  /* Its words wrap to the columns and don't widen them. */
  .board > .cd.no {
    contain: inline-size;
    height: auto;
    box-sizing: border-box;
    padding: 8px;
    color: var(--dim);
    font-size: 12px;
    line-height: 1.4;
    text-align: center;
  }
  .cd .best {
    display: inline-block;
    padding: 1px 8px;
    transform: skewX(-10deg);
    font-weight: 700;
  }
  .cd.m .best {
    background: rgba(205, 245, 100, 0.22);
    color: var(--me);
  }
  .cd.t .best {
    background: rgba(255, 70, 85, 0.22);
    color: var(--them);
  }
  .board > .tot {
    font: italic 700 17px var(--disp);
    font-stretch: 75%;
  }
  .board > .tot.hd {
    height: auto;
    align-items: flex-end;
    padding-bottom: 6px;
    font-size: 10px;
    color: var(--dim);
    letter-spacing: 0.14em;
  }
  .board > .lb.hd {
    height: auto;
  }
  .tot.lead-m {
    color: var(--me);
  }
  .tot.lead-t {
    color: var(--them);
  }
  .tot.lose {
    color: var(--faint);
    font-weight: 400;
  }
  .board > .lb {
    font: italic 700 11px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.14em;
    color: var(--dim);
    text-transform: uppercase;
    text-align: center;
    white-space: nowrap;
  }
  .board > .cd.sp {
    height: auto;
    min-height: 40px;
    box-sizing: border-box;
    flex-direction: column;
    justify-content: flex-start;
    gap: 3px;
    padding: 7px 6px 8px;
    margin-top: 4px;
    border-top: 1px dashed var(--line);
  }
  .board > .cd.sp.none {
    justify-content: center;
    color: #3a404c;
    font-size: 11px;
  }
  .board > .gap {
    height: auto;
  }
  .board > .lb.spl {
    height: auto;
    align-items: flex-start;
    padding-top: 12px;
  }
  .st {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    width: 100%;
    gap: 6px;
    font-size: 11px;
  }
  .st em {
    font-style: normal;
    font-size: 10px;
    line-height: 1.2;
    color: var(--dim);
  }
  .st b {
    flex: none;
    font-weight: 700;
  }
</style>
