<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { DEMO } from '../lib/transport';
  import { dayLabel } from '../lib/when';
  import Box from './Box.svelte';
  import Button from './Button.svelte';
  import type { Import } from './server';

  let {
    progress: it,
    nowMs,
    busy,
    onpress,
  }: { progress: Import | null; nowMs: number; busy: boolean; onpress: (button: 'import' | 'pause' | 'continue') => void } = $props();

  const number = (n: number) => n.toLocaleString('en-US');
  let w = $derived(t().web);
  let games = $derived(it ? w.importing(number(it.done), number(it.total)) : '');
  let span = $derived(it?.fromMs && it.upToMs ? w.importSpan(dayLabel(it.fromMs, nowMs), dayLabel(it.upToMs, nowMs)) : '');
  // The demo's import is over in seconds.
  let fast = $derived(DEMO ? ` ${w.demoFast}` : '');
  let left = $derived(it?.state === 'running' && it.minutesLeft > 0 ? w.importLeft(it.minutesLeft) : '');
  let filled = $derived(it?.state === 'names' ? share(it.named, it.toName) : share(it?.done ?? 0, it?.total ?? 0));

  function share(part: number, whole: number): number {
    return whole > 0 ? Math.round((100 * part) / whole) : 0;
  }

  function goesBack(ms: number): string {
    const day = new Date(ms);
    return w.goesBack(w.goesBackDay(dayLabel(ms, nowMs), day.getDate(), t().monthsLong[day.getMonth()]));
  }
</script>

{#snippet bar()}<div class="bar"><i style:width="{filled}%"></i></div>{/snippet}
{#snippet pause()}<Button kind="ghost" disabled={busy} onclick={() => onpress('pause')}>{w.pause}</Button>{/snippet}

{#if it === null || it.state === 'listing'}
  <Box title={w.importTitle}>
    <p>{w.importWhat}{fast}</p>
    {#if it?.trouble}<p class="gold">{w.riotDown}</p>{/if}
    <Button disabled={busy || it !== null} onclick={() => onpress('import')}>{w.importStart}</Button>
  </Box>
{:else if it.state === 'done'}
  <Box title={w.imported(number(it.done))}>
    <p>{it.cutOff ? '' : `${w.everyGame} `}{it.fromMs ? goesBack(it.fromMs) : ''}</p>
  </Box>
{:else if it.state === 'paused'}
  <Box title={w.paused(games)}>
    {@render bar()}
    <p>{span}</p>
    <Button disabled={busy} onclick={() => onpress('continue')}>{w.resume}</Button>
  </Box>
{:else if it.state === 'names'}
  <Box title={w.naming}>
    {@render bar()}
    <p>{w.named(number(it.total), number(it.named), number(it.toName))}</p>
    {#if it.trouble}<p class="gold">{w.riotDown}</p>{/if}
  </Box>
{:else}
  <Box title={it.state === 'waiting' ? w.waiting : games}>
    {@render bar()}
    {#if it.trouble}
      <p class="gold">{w.riotDown}</p>
    {:else}
      <p>{it.state === 'waiting' ? w.ahead(it.ahead) : `${span}${left}${fast && `.${fast}`}`}</p>
      {@render pause()}
    {/if}
  </Box>
{/if}

<style>
  .bar {
    height: 12px;
    margin: 10px 3px 8px;
    background: #20242c;
    transform: skewX(-20deg);
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--lime);
  }
  p.gold {
    color: var(--gold);
  }
</style>
