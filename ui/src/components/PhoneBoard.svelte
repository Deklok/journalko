<script lang="ts">
  // A set's numbers on a phone: the totals side against side, then a card per character.
  import { t } from '../lib/i18n/lang.svelte';
  import type { Board, Card } from '../lib/types';
  import Face from './Face.svelte';

  // `hidden`: said in place of the totals of a side that has none here.
  let { board, hidden = '' }: { board: Board; hidden?: string } = $props();

  let sameTotals = $derived(board.myTotalLabel === board.theirTotalLabel);
  let mine = $derived(board.rows.some((row) => row.mine));
  let theirs = $derived(board.rows.some((row) => row.theirs));
</script>

<h4>{sameTotals ? board.myTotalLabel : ''}</h4>
{#if mine || theirs}
  <div class="totals" class:one={!mine || !theirs}>
    {#if !mine}<p>{hidden}</p>{/if}
    <div class="rows">
      {#if !sameTotals}
        <div>
          {#if mine}<small>{board.myTotalLabel}</small>{/if}<span></span>{#if theirs}<small>{board.theirTotalLabel}</small>{/if}
        </div>
      {/if}
      {#each board.rows as row (row.label)}
        <div>
          {#if mine}<b class:w={row.lead === 'me'} class:low={row.lead === 'them'}>{row.mine}</b>{/if}
          <small>{row.label}</small>
          {#if theirs}<b class:l={row.lead === 'them'} class:low={row.lead === 'me'}>{row.theirs}</b>{/if}
        </div>
      {/each}
    </div>
    {#if !theirs}<p>{hidden}</p>{/if}
  </div>
{:else}
  <p>{hidden}</p>
{/if}

<h4>{t().byCharacter} <small>{t().swipe}</small></h4>
<div class="cards">
  {#each board.left as c}{@render card(c, 'me')}{/each}
  {#each board.right as c}{@render card(c, 'them')}{/each}
</div>

{#snippet card(c: Card, side: 'me' | 'them')}
  <section class="card {side}" class:no={c.cells.length === 0}>
    <Face face={c.face} size="lg" {side} />
    <b>{c.face.name}</b>
    {#if c.player}<small class="cut">{c.player}</small>{/if}
    {#if c.games}<small class="games">{c.games}</small>{/if}
    {#each c.cells.length ? board.rows : [] as row, i (row.label)}
      <span class:best={c.cells[i]?.best}><small>{row.label}</small>{c.cells[i]?.text ?? ''}</span>
    {/each}
    {#each c.special as [label, value] (label)}
      <span><small>{label}</small>{value}</span>
    {/each}
  </section>
{/snippet}

<style>
  h4 {
    margin: 18px 0 8px;
    font: italic 700 14px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  h4:empty {
    display: none;
  }
  h4 small {
    color: var(--dim);
    font: inherit;
    font-weight: 400;
    text-transform: none;
  }
  p {
    margin: 18px 0;
    color: var(--dim);
    font-size: 14px;
    line-height: 1.4;
    text-align: center;
  }
  /* The numbers of one side take the two thirds they have with both. */
  .one {
    display: grid;
    grid-template-columns: 2.2fr 1fr;
    align-items: center;
    gap: 8px;
  }
  .one:has(> p:first-child) {
    grid-template-columns: 1fr 2.2fr;
  }
  .rows > div {
    display: grid;
    grid-template-columns: 1fr 1.2fr 1fr;
    align-items: center;
    padding: 7px 0;
    border-bottom: 1px solid #1b1f27;
    text-align: center;
  }
  .one .rows > div {
    grid-template-columns: 1fr 1.2fr;
  }
  .one:has(> p:first-child) .rows > div {
    grid-template-columns: 1.2fr 1fr;
  }
  .totals b {
    font: italic 700 20px/1 var(--disp);
    font-variant-numeric: tabular-nums;
  }
  .totals small {
    color: #b7bdca;
    font: italic 700 13px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .w {
    color: var(--me);
  }
  .l {
    color: var(--them);
  }
  .low {
    color: var(--dim);
  }
  .cards {
    display: flex;
    gap: 8px;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .card {
    flex: 0 0 98px;
    min-width: 0;
    box-sizing: border-box;
    padding: 9px 6px;
    border-top: 3px solid var(--me);
    background: var(--panel);
    text-align: center;
  }
  .card.no {
    align-self: flex-start;
  }
  .card.them {
    border-color: var(--them);
  }
  .card :global(.face) {
    margin: 0 auto 4px;
  }
  .card b {
    display: block;
    font: italic 700 16px var(--disp);
    text-transform: uppercase;
  }
  .card span {
    display: block;
    padding: 3px 0;
    font-size: 14px;
    font-variant-numeric: tabular-nums;
  }
  .card small {
    display: block;
    color: var(--dim);
    font-size: 11px;
  }
  .card .best {
    color: var(--me);
    font-weight: 700;
  }
  .card.them .best {
    color: var(--them);
  }
  .card .best small {
    font-weight: 400;
  }
  .card .cut {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .card .games {
    color: var(--gold);
  }
</style>
