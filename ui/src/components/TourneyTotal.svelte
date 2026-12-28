<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { rateOf, wonLost } from '../lib/tourneys';
  import type { SetTotal } from '../lib/types';
  import Mode from './Mode.svelte';
  import WinLoss from './WinLoss.svelte';

  // The record over History's list while a tournament mode is picked.
  // `onsee`: to its page.
  let { name, total, onsee }: { name: string; total: SetTotal; onsee?: () => void } = $props();
</script>

<div class="total">
  <div class="top"><Mode text={name} kind="tournament" />{#if onsee}<button onclick={onsee}>{t().seeEachOne}</button>{/if}</div>
  <div class="cell">
    <b><WinLoss value={wonLost(total.won, total.lost)} /></b><span>{t().sets}</span>
  </div>
  <div class="cell"><b>{rateOf(total)}</b><span>{t().winRate}</span></div>
  <div class="cell small">
    <b><WinLoss value={wonLost(total.gamesWon, total.gamesLost)} /></b><span>{t().games}</span>
  </div>
</div>

<style>
  .total {
    display: grid;
    grid-template-columns: auto auto auto 1fr;
    align-items: end;
    gap: 4px 22px;
    margin: 2px 0 12px;
    padding: 10px 14px 11px;
    border-left: 4px solid var(--gold);
    background: linear-gradient(90deg, rgba(255, 200, 61, 0.14), rgba(255, 200, 61, 0.03) 70%), var(--panel);
  }
  .top {
    grid-column: 1 / -1;
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .top :global(.mode) {
    font-size: 15px;
    letter-spacing: 0.05em;
  }
  .top button {
    all: unset;
    flex: none;
    margin-left: auto;
    cursor: pointer;
    color: var(--lime);
    font: italic 700 13px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .top button:hover {
    text-decoration: underline;
  }
  .top button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 2px;
  }
  .cell {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .cell b {
    font: italic 700 36px / 1 var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .small b {
    font-size: 22px;
    line-height: 30px;
  }
  .cell span:last-child {
    color: var(--dim);
    font: italic 700 12px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  :global(html.phone) .total {
    gap: 4px 16px;
  }
  :global(html.phone) .top button {
    padding: 6px 0;
  }
</style>
