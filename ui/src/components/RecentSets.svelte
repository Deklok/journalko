<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import type { HistoryRow as Row } from '../lib/types';
  import { phone } from '../lib/phone.svelte';
  import HistoryRow from './HistoryRow.svelte';

  // The newest sets, six at most; the newest carries "Last set" when no set is running.
  let {
    rows,
    total,
    live,
    onopen,
    onall,
    onrival,
  }: { rows: Row[]; total: number; live: boolean; onopen: (seriesId: string) => void; onall: () => void; onrival?: (id: string) => void } = $props();

  const fmt = new Intl.NumberFormat('en-US');
</script>

<section class="recent">
  <div class="head">
    <span class="h">{t().recentSets}</span>
    {#if total > 0}<button class="all" onclick={onall}><span>{t().allSets(fmt.format(total))}</span></button>{/if}
  </div>
  {#each rows as row, i (row.seriesId)}
    <HistoryRow {row} showMine={false} {onopen} {onrival} compact={phone.current} dated={phone.current} tight tag={i === 0 && !live ? t().lastSet : null} />
  {/each}
</section>

<style>
  .recent {
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    margin-bottom: 6px;
  }
  .h {
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .all {
    all: unset;
    cursor: pointer;
    color: var(--lime);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
</style>
