<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { seenLabel } from './around';
  import Box from './Box.svelte';
  import Button from './Button.svelte';
  import type { Pc } from './server';

  let {
    pcs,
    failed,
    nowMs,
    busy,
    onunlink,
  }: { pcs: Pc[]; failed: boolean; nowMs: number; busy: boolean; onunlink: (id: string) => void } = $props();

  let w = $derived(t().web);
</script>

<Box title={pcs.length > 0 ? w.linkedPcs : w.linkTitle}>
  {#each pcs as pc (pc.id)}
    <div class="pc">
      <span>{pc.name}<small>{seenLabel(pc.seenAtMs, nowMs, t())}</small></span>
      <Button kind="ghost" disabled={busy} onclick={() => onunlink(pc.id)}>{t().unlink}</Button>
    </div>
  {:else}
    <p>{w.linkWhat}</p>
    <p>{w.linkHow[0]}<b>{t().link}</b>{w.linkHow[1]}</p>
  {/each}
  <!-- The colour is the span's: Box has its own for every `p`. -->
  {#if failed}<p role="alert"><span class="no">{t().linkFailed.failed}</span></p>{/if}
  {#if pcs.length > 0}<p><small>{w.linkAnother}</small></p>{/if}
</Box>

<style>
  .pc {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin-top: 8px;
    padding: 10px 0 2px;
    border-top: 1px solid var(--line);
  }
  .pc span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  small {
    display: block;
    font-size: 13px;
    color: var(--dim);
  }
  p small {
    font-size: 14px;
  }
  .no {
    color: var(--gold);
  }
</style>
