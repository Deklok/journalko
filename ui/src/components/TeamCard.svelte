<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { MainCard } from '../lib/types';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';
  import Ring from './Ring.svelte';
  import WinLoss from './WinLoss.svelte';

  // The main team: large portraits with everything about the team beside them.
  // `large`: with no set running; small under a live set.
  let { card, large }: { card: MainCard; large: boolean } = $props();
  let row = $derived(card.row);
</script>

<section class="card" class:large>
  <div class="faces">
    {#each row.faces as face, i (i)}<Face {face} size={large ? 'xxl' : 'xl'} side="me" />{/each}
  </div>
  <div class="info">
    <div class="top">
      <span class="star">{t().mainTeamStar}</span>
      <small class="share">{card.share}</small>
    </div>
    <h2>{#each row.faces as face, i (i)}{#if i > 0}<i>+</i>{/if}{face.name}{/each}</h2>
    {#if row.fuse}<Fuse name={row.fuse} />{/if}
    <div class="nums">
      <div>
        <span class="rv"><b><WinLoss value={row.sets} /></b><Ring win={row.setsWin} pct={row.setsPct} what="sets" size={large ? 20 : 18} /></span><small>{t().sets}</small>
      </div>
      <div>
        <span class="rv"><b><WinLoss value={row.gamesRecord} /></b><Ring win={row.gamesWin} pct={row.gamesPct} what="games" size={large ? 20 : 18} /></span><small>{t().games}</small>
      </div>
      <div><b>{row.played}</b><small>{t().played}</small></div>
      {#if row.lab}<div><b class="lab">{row.lab}</b><small>{t().inTheLab}</small></div>{/if}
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
    align-items: baseline;
    gap: 12px;
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .star {
    color: var(--gold);
    font-size: 13px;
  }
  .large .star {
    font-size: 15px;
  }
  .share {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--dim);
    font: inherit;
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
  .lab {
    color: var(--casual);
  }
</style>
