<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { Face as FaceT, Totals as TotalsT } from '../lib/types';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';
  import TeamArt from './TeamArt.svelte';
  import Totals from './Totals.svelte';

  // `large`: the art card, with no set running; small faces under a live set.
  let {
    team,
    totals,
    lab = null,
    share,
    large,
  }: {
    team: { faces: FaceT[]; fuse: string | null };
    totals?: TotalsT;
    lab?: string | null;
    share?: string;
    large: boolean;
  } = $props();

  // About as many letters as one line of numbers holds on a computer: past it they take two.
  const LINE = 30;
  let rows = $derived(!!totals && (totals.sets + totals.gamesRecord + totals.played + (lab ?? '')).length > LINE);
</script>

{#snippet star()}<span class="star">{t().mainTeamStar}</span>{/snippet}
{#snippet names()}<h2>{#each team.faces as face, i (i)}{#if i > 0}<i>+</i><wbr />{/if}{face.name}{/each}</h2>{/snippet}

{#if large}
  <section class="big" class:one={team.faces.length === 1} class:four={lab !== null} class:rows>
    <div class="art"><TeamArt faces={team.faces} under /></div>
    <div class="copy">
      {@render star()}
      {@render names()}
      {#if share}<small class="share">{share}</small>{/if}
      {#if team.fuse}<Fuse name={team.fuse} />{/if}
      {#if totals}<div class="nums"><Totals {totals} {lab} ring={24} /></div>{/if}
    </div>
  </section>
{:else}
  <section class="card">
    <div class="faces">
      {#each team.faces as face, i (i)}<Face {face} size="xl" side="me" />{/each}
    </div>
    <div class="info">
      <div class="top">
        {@render star()}
        {#if share}<small class="share">{share}</small>{/if}
      </div>
      {@render names()}
      {#if team.fuse}<Fuse name={team.fuse} />{/if}
      {#if totals}<div class="nums"><Totals {totals} {lab} /></div>{/if}
    </div>
  </section>
{/if}

<style>
  h2 i {
    margin: 0 6px;
    color: var(--dim);
    font-size: 0.6em;
  }
  .star {
    color: var(--gold);
  }
  .card {
    display: flex;
    align-items: center;
    gap: 22px;
    min-width: 0;
    padding: 16px 18px;
    background: linear-gradient(90deg, rgba(205, 245, 100, 0.1), transparent 70%), var(--panel);
    border-left: 3px solid var(--me);
  }
  .faces {
    display: flex;
    gap: 10px;
    flex: none;
  }
  .info {
    min-width: 0;
    flex: 1 1 auto;
  }
  .top {
    display: flex;
    align-items: baseline;
    gap: 12px;
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .card .star {
    font-size: 13px;
  }
  .card .share {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--dim);
    font: inherit;
  }
  .card h2 {
    margin: 2px 0 0;
    font: italic 700 26px/1.05 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .card .nums {
    margin-top: 10px;
  }
  .big {
    --ground: #11140f;
    container-type: inline-size;
    position: relative;
    display: grid;
    min-width: 0;
    min-height: 310px;
    box-sizing: border-box;
    overflow: hidden;
    background: var(--ground);
    border-left: 4px solid var(--me);
  }
  /* The art's width comes from the card's, and the words beside it end before the first face starts. */
  .big > * {
    --art: min(450px, 64cqw);
  }
  .big.one > * {
    --art: min(310px, 54cqw);
  }
  /* Two lines of numbers: the art ends above them. */
  .big.rows {
    min-height: 330px;
  }
  .big.rows.one > * {
    --art: 265px;
  }
  .art {
    position: absolute;
    inset: 0 0 0 auto;
    width: var(--art);
  }
  .rows .art {
    bottom: 65px;
    mask-image: linear-gradient(#000 75%, transparent);
  }
  .copy {
    --fuse: 16px;
    --num: 29px;
    --num-label: 13px;
    --num-gap: 10px 16px;
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    padding: 20px 22px;
    text-shadow: 0 2px 10px #000;
  }
  .copy > :not(.nums) {
    max-width: calc(100% - var(--art) * 0.9 + 22px);
  }
  .copy .star {
    font: italic 700 18px var(--disp);
    letter-spacing: 0.09em;
    text-transform: uppercase;
  }
  .copy h2 {
    margin: 4px 0 8px;
    font: italic 700 clamp(30px, 6.2cqw, 42px) / 1 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
  }
  .copy .share {
    color: var(--dim);
    font: italic 700 13px/1.3 var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .copy .nums {
    margin-top: auto;
    padding-top: 12px;
  }
  :global(html.phone) .card {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: 0 14px;
    padding: 12px 14px;
  }
  :global(html.phone) .info,
  :global(html.phone) .top {
    display: contents;
  }
  :global(html.phone) .faces {
    grid-area: 1 / 1 / span 4;
    gap: 4px;
  }
  :global(html.phone) .faces :global(.face) {
    --px: 76px !important;
  }
  :global(html.phone) .card .star {
    align-self: end;
    font-size: 14px;
  }
  :global(html.phone) .card h2 {
    font-size: 24px;
    white-space: normal;
  }
  :global(html.phone) .card .share,
  :global(html.phone) .card :global(.fuse) {
    order: 1;
  }
  :global(html.phone) .share {
    font: 400 12px var(--font);
    letter-spacing: 0;
    text-transform: none;
    white-space: normal;
  }
  :global(html.phone) .card :global(.fuse) {
    margin-top: 0;
  }
  :global(html.phone) .card .nums {
    grid-column: 1 / -1;
    order: 2;
    margin-top: 12px;
  }
  :global(html.phone) .big {
    --ground: #0b0d0a;
    min-height: 0;
    border-left-width: 3px;
  }
  :global(html.phone) .big > * {
    --art: max(200px, 52cqw);
  }
  :global(html.phone) .big.one > * {
    --art: 270px;
  }
  :global(html.phone) .art {
    inset: 0 0 auto;
    width: auto;
    height: var(--art);
    mask-image: none;
  }
  :global(html.phone) .copy {
    --fuse: 15px;
    --num: 25px;
    --num-gap: 10px 8px;
    padding: calc(var(--art) * 0.71) 14px 13px;
  }
  :global(html.phone) .big.one .copy {
    padding-top: calc(var(--art) * 0.79);
  }
  :global(html.phone) .copy > :not(.nums) {
    max-width: 100%;
  }
  :global(html.phone) .copy .star {
    font-size: 16px;
  }
  :global(html.phone) .copy h2 {
    margin: 1px 0 3px;
    font-size: 30px;
  }
  :global(html.phone) .copy .nums {
    align-self: stretch;
    margin-top: 0;
  }
  /* Two and two, or one under the other when a number is wider than half. */
  :global(html.phone) .four .nums :global(.nums > div) {
    flex: 1 0 calc(50% - 4px);
  }
</style>
