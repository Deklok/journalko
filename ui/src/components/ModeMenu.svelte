<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { modeOf } from '../lib/tourneys';
  import type { SeriesName } from '../lib/types';
  import Menu from './Menu.svelte';

  // `onconnect`: there is a start.gg profile to connect.
  let {
    mode,
    series = [],
    onmode,
    onconnect,
  }: { mode?: string; series?: SeriesName[]; onmode: (mode?: string) => void; onconnect?: () => void } = $props();

  const CONNECT = 'connect';
</script>

<Menu label={t().mode} value={mode ?? ''} fit onpick={(value) => (value === CONNECT ? onconnect?.() : onmode(value || undefined))}>
  <option value="">{t().allModes}</option>
  <option value="casual">{t().casual}</option>
  <option value="private">{t().private}</option>
  {#if series.length > 0}
    <option value="tournament">{t().tournament}</option>
    <optgroup label={t().oneSeries}>
      {#each series as s (s.key)}<option value={modeOf(s)}>{s.name}</option>{/each}
    </optgroup>
  {/if}
  {#if onconnect}<hr /><option value={CONNECT}>{t().connectStartgg}</option>{/if}
</Menu>
