<script lang="ts">
  import type { MainCard } from '../lib/types';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';
  import Ring from './Ring.svelte';

  // The main team: large portraits with everything about the team beside them.
  // `large`: with no set running; small under a live set.
  let { card, large, onchange }: { card: MainCard; large: boolean; onchange: () => void } = $props();
  let row = $derived(card.row);
</script>

<section class="card" class:large>
  <div class="faces">
    {#each row.faces as face, i (i)}<Face {face} size={large ? 'xxl' : 'xl'} side="me" />{/each}
  </div>
  <div class="info">
    <div class="top">
      <span class="star">★ Main team</span>
      <button class="change" onclick={onchange}><span>Change</span></button>
    </div>
    <small class="share">{card.share}</small>
    <h2>{#each row.faces as face, i (i)}{#if i > 0}<i>+</i>{/if}{face.name}{/each}</h2>
    {#if row.fuse}<Fuse name={row.fuse} />{/if}
    <div class="nums">
      <div>
        <span class="rv"><b><span class="w">{row.sets.split('-')[0]}</span>-<span class="l">{row.sets.split('-')[1]}</span></b><Ring win={row.setsWin} pct={row.setsPct} what="sets" size={large ? 20 : 18} /></span><small>Sets</small>
      </div>
      <div>
        <span class="rv"><b><span class="w">{row.gamesRecord.split('-')[0]}</span>-<span class="l">{row.gamesRecord.split('-')[1]}</span></b><Ring win={row.gamesWin} pct={row.gamesPct} what="games" size={large ? 20 : 18} /></span><small>Games</small>
      </div>
      <div><b>{row.played}</b><small>Played</small></div>
      {#if row.lab}<div><b class="lab">{row.lab}</b><small>In the lab</small></div>{/if}
    </div>
  </div>
</section>

<style>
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
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .star {
    color: var(--gold);
  }
  .change {
    all: unset;
    cursor: pointer;
    color: var(--dim);
  }
  .change:hover,
  .change:focus-visible {
    color: var(--txt);
  }
  .share {
    display: block;
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  h2 {
    margin: 2px 0 0;
    font: italic 700 26px/1.05 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .large h2 {
    font-size: 34px;
  }
  h2 i {
    margin: 0 6px;
    color: var(--dim);
    font-size: 0.6em;
  }
  .nums {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 22px;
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
    font: italic 700 24px/1 var(--disp);
    font-variant-numeric: tabular-nums;
    font-stretch: 75%;
    white-space: nowrap;
  }
  .large .nums b {
    font-size: 28px;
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
</style>
