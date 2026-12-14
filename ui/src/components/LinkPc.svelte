<script lang="ts">
  import DialogButton from './DialogButton.svelte';
  import { t } from '../lib/i18n/lang.svelte';
  import type { LinkInfo } from '../lib/types';

  let {
    info,
    busy,
    onlink,
    oncancel,
    onunlink,
  }: { info: LinkInfo; busy: boolean; onlink: () => void; oncancel: () => void; onunlink: () => void } = $props();

  let linked = $derived(info.state === 'linked' ? t().linkedTo : info.state === 'waiting' ? t().linkWaiting : null);
</script>

<section>
  {#if linked}
    <div class="row">
      <p>{linked[0]}<b>{info.riotId}</b>{linked[1]}</p>
      <DialogButton quiet disabled={busy} onclick={onunlink}>{t().unlink}</DialogButton>
    </div>
    {#if info.past.getting}
      <p class="under" role="status">{t().gettingPast(info.past.getting.have, info.past.getting.of)}</p>
    {:else if info.past.importMore}
      <p class="under">{t().importMore}</p>
    {/if}
  {:else}
    <h3>{t().linkTitle}</h3>
    {#if info.state === 'asking'}
      <div class="row">
        <p role="status">{t().linkAsking}</p>
        <DialogButton quiet disabled={busy} onclick={oncancel}>{t().cancel}</DialogButton>
      </div>
      <p class="elsewhere">{t().linkElsewhere} <span>{info.address}</span></p>
    {:else if info.state === 'linking'}
      <p role="status">{t().linking}</p>
    {:else}
      <p>{t().linkWhat}</p>
      <div class="press"><DialogButton disabled={busy} onclick={onlink}>{t().link}</DialogButton></div>
      {#if info.failed}
        <p class="failed" role="alert">{t().linkFailed[info.failed]}</p>
      {:else if info.state === 'refused'}
        <p class="under">{t().linkRefused}</p>
      {/if}
    {/if}
  {/if}
</section>

<style>
  section {
    margin: 12px 0;
    padding: 10px 0;
    border: solid var(--line);
    border-width: 1px 0;
  }
  h3 {
    margin: 0 0 4px;
    font: italic 700 15px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--me);
  }
  p {
    margin: 0;
    font: 400 12px/1.5 var(--font);
    color: var(--txt);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .row p {
    flex: 1;
    overflow-wrap: anywhere;
  }
  .press {
    margin-top: 10px;
  }
  .elsewhere,
  .failed,
  .under {
    margin-top: 8px;
  }
  .elsewhere {
    color: var(--dim);
    overflow-wrap: anywhere;
  }
  .elsewhere span {
    user-select: text;
    cursor: text;
  }
  .failed {
    color: #ff8c96;
  }
</style>
