<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import SetView from '../components/SetView.svelte';
  import { language, t } from '../lib/i18n/lang.svelte';
  import { latest } from '../lib/latest';
  import { UPDATING_MS, wholeSet, type Answer, type PublicSet } from './public';
  import { ask, session } from './session.svelte';

  let { riotId, id }: { riotId: string; id: string } = $props();

  let got: Answer<PublicSet> | undefined = $state();
  let scope = $state(0);
  let again: ReturnType<typeof setTimeout> | undefined;
  // The language of what is there, while the last read worked.
  let read = '';
  const reads = latest();

  async function load() {
    const wanted = reads.start();
    clearTimeout(again);
    try {
      const lang = language.current;
      const answer = await ask<Answer<PublicSet>>('public-set', { riotId, set: id, lang });
      if (!wanted()) return;
      read = lang;
      got = answer;
      if (answer && 'updating' in answer) again = setTimeout(load, UPDATING_MS);
    } catch {
      // The page's own strip says why, and this is asked again once it is gone.
      read = '';
    }
  }

  // Read again in another language, and once the site answers again.
  $effect(() => {
    if (session.trouble === null && read !== language.current) untrack(load);
  });
  onDestroy(() => {
    reads.stop();
    clearTimeout(again);
  });
</script>

{#if got === null}
  <p>{t().web.notShared}</p>
{:else if got && 'updating' in got}
  <p>{t().web.profileUpdating}</p>
{:else if got}
  <SetView set={wholeSet(got)} {scope} onscope={(n) => (scope = n)} hidden={t().web.statsHidden} />
{/if}

<style>
  p {
    margin: 48px 0;
    color: var(--dim);
    font-size: 16px;
    text-align: center;
  }
</style>
