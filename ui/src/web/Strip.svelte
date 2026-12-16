<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import Button from './Button.svelte';
  import type { Trouble } from './server';

  let { trouble, onsignin, onretry }: { trouble: Trouble; onsignin: () => void; onretry: () => void } = $props();
  let w = $derived(t().web);
</script>

<div class="strip" role="status">
  {#if trouble === 'signed-out'}
    {w.signedOut} <Button kind="gold" onclick={onsignin}>{w.signIn}</Button>
  {:else}
    {trouble === 'busy' ? w.tooMany : w.unreachable} <Button kind="gold" onclick={onretry}>{w.retry}</Button>
  {/if}
</div>

<style>
  .strip {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    margin: 4px 14px 10px;
    padding: 10px 12px;
    border-left: 3px solid var(--gold);
    background: #2a220d;
    font-size: 14px;
  }
</style>
