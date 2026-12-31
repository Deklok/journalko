<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { onMount } from 'svelte';
  import { mergeSets, notThisOne, setDetail, onJournalChanged } from '../lib/api';
  import type { SetDetail as Detail, SetTourney } from '../lib/types';
  import { latest } from '../lib/latest';
  import { scopeIn } from '../lib/matchUps';
  import Back from '../components/Back.svelte';
  import SetTourneys from '../components/SetTourneys.svelte';
  import SetView from '../components/SetView.svelte';

  let {
    seriesId,
    scope,
    onscope,
    onback,
    ongone,
    onrival,
    showBack = true,
  }: {
    seriesId: string;
    scope: number;
    onscope: (scope: number, tiles: number) => void;
    onback: () => void;
    ongone: () => void;
    onrival: (id: string) => void;
    // False beside the list (wide window): there is nothing to go back to.
    showBack?: boolean;
  } = $props();

  let detail = $state<Detail | null>(null);
  let failed = $state(false);

  let tiles = $derived(detail?.tiles ?? []);

  // The set's bracket sets, and those taken off it here, which keep their line until the page is left.
  let tourneys: SetTourney[] = $state([]);
  let removed: number[] = $state([]);

  async function take(bracketSet: number, off: boolean) {
    const was = removed;
    removed = off ? [...was, bracketSet] : was.filter((one) => one !== bracketSet);
    if (!(await notThisOne(bracketSet, !off))) removed = was;
  }

  // Merge or Split: the journal changes on its own, and the page loads it again (or goes, when this set became part of
  // the one before it). One press at a time.
  let merging = false;
  async function merge(withId?: string) {
    if (merging || !detail) return;
    merging = true;
    await mergeSets(detail.seriesId, withId).finally(() => (merging = false));
  }

  const asks = latest();

  async function load() {
    const wanted = asks.start();
    try {
      const d = await setDetail(seriesId);
      if (!wanted()) return;
      if (d === null) {
        ongone();
        return;
      }
      detail = d;
      const there = d.tourneys ?? [];
      const at = (of: SetTourney[], one: SetTourney) => of.some((other) => other.bracketSet === one.bracketSet);
      const kept = tourneys.filter((one) => at(there, one) || removed.includes(one.bracketSet));
      tourneys = [...kept, ...there.filter((one) => !at(kept, one))];
      failed = false;
      // Tells the app how many tiles there are, so Left and Right know where to stop, and that a match-up is gone, so
      // they start from the whole set shown in its place.
      onscope(scopeIn(d, scope), d.tiles.length);
    } catch {
      if (wanted() && !detail) failed = true;
    }
  }

  onMount(() => {
    window.scrollTo(0, 0);
    load();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(load, 250);
    });
    return () => {
      asks.stop();
      clearTimeout(timer);
      off();
    };
  });
</script>

<section>
  {#if showBack}<Back onclick={onback} />{/if}
  {#if failed}
    <div class="note">
      <p>{t().setUnreadable}</p>
      <button class="retry" onclick={load}><span>{t().tryAgain}</span></button>
    </div>
  {:else if detail}
    {#snippet under()}<SetTourneys
        {tourneys}
        {removed}
        onremove={(id) => take(id, true)}
        onundo={(id) => take(id, false)}
        mergeBefore={detail?.mergeBefore}
        mergeAfter={detail?.mergeAfter}
        playedAs={detail?.playedAs}
        onmerge={merge}
      />{/snippet}
    <SetView set={detail} {scope} onscope={(n) => onscope(n, tiles.length)} {onrival} {under} />
  {/if}
</section>

<style>
  section {
    max-width: 1060px;
    margin: 0 auto;
    padding: 18px 16px 30px;
    box-sizing: border-box;
  }
  .retry {
    padding: 6px 14px;
    background: var(--panel2);
    border: 1px solid var(--line);
    color: var(--txt);
    font: italic 700 12px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
  }
  .retry:focus-visible {
    outline: 1px solid var(--dim);
    outline-offset: 2px;
  }
  .note {
    color: var(--dim);
    text-align: center;
    margin: 32px 0;
  }
  :global(html.phone) section {
    padding: 0 14px 30px;
  }
</style>
