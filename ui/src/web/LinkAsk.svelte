<script lang="ts">
  // What the Windows app opens the site for: may it be linked to whoever is signed in here.
  import { t } from '../lib/i18n/lang.svelte';
  import Box from './Box.svelte';
  import Button from './Button.svelte';

  let { riotId, late, busy, onyes, onno }: { riotId: string; late: boolean; busy: boolean; onyes: () => void; onno: () => void } = $props();

  let w = $derived(t().web);
</script>

<div class="ask">
  <Box title={w.linkAsk}>
    {#if late}
      <p>{w.linkLate}</p>
    {:else}
      <p>{w.linkAskWho[0]}<b>{riotId}</b>{w.linkAskWho[1]}</p>
      <Button disabled={busy} onclick={onyes}>{w.linkYes}</Button>
      <Button kind="ghost" disabled={busy} onclick={onno}>{w.linkNo}</Button>
    {/if}
  </Box>
</div>

<style>
  .ask {
    max-width: 460px;
    margin: 34px auto 40px;
    padding: 0 18px;
  }
  b {
    color: #fff;
    overflow-wrap: anywhere;
  }
</style>
