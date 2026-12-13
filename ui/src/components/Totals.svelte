<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { Totals } from '../lib/types';
  import Ring from './Ring.svelte';
  import WinLoss from './WinLoss.svelte';

  let { totals, lab = null, ring = 18 }: { totals: Totals; lab?: string | null; ring?: number } = $props();
</script>

<div class="nums">
  <div>
    <span class="rv"><b><WinLoss value={totals.sets} /></b><Ring win={totals.setsWin} pct={totals.setsPct} what="sets" size={ring} /></span><small>{t().sets}</small>
  </div>
  <div>
    <span class="rv"><b><WinLoss value={totals.gamesRecord} /></b><Ring win={totals.gamesWin} pct={totals.gamesPct} what="games" size={ring} /></span><small>{t().games}</small>
  </div>
  <div><b>{totals.played}</b><small>{t().played}</small></div>
  {#if lab}<div><b class="lab">{lab}</b><small>{t().inTheLab}</small></div>{/if}
</div>

<style>
  .nums {
    display: flex;
    flex-wrap: wrap;
    gap: var(--num-gap, 6px 22px);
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
  b {
    font: italic 700 var(--num, 24px) / 1 var(--disp);
    font-variant-numeric: tabular-nums;
    font-stretch: 75%;
    white-space: nowrap;
  }
  small {
    margin-top: 3px;
    color: var(--dim);
    font: italic 700 var(--num-label, 9px) var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .lab {
    color: var(--casual);
  }
  :global(html.phone) .nums {
    justify-content: space-between;
  }
</style>
