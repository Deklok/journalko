<script module lang="ts">
  // Kept while the app is open: this screen is made again at every visit.
  let mode = $state<string>();
</script>

<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { onMount, untrack } from 'svelte';
  import { onJournalChanged, rivalDetail, rivalsView } from '../lib/api';
  import { latest } from '../lib/latest';
  import { phone } from '../lib/phone.svelte';
  import { isTournament, modeOf, stillThere } from '../lib/tourneys';
  import type { HistoryFilter, Range, RivalDetail, RivalSort, RivalsView, ShellView } from '../lib/types';
  import Back from '../components/Back.svelte';
  import ModeMenu from '../components/ModeMenu.svelte';
  import RivalList from '../components/RivalList.svelte';
  import RivalPanel from '../components/RivalPanel.svelte';

  // `rival` is the picked rival; with none, the top row of the list is picked. A phone shows the list or
  // one rival, never both: `opened` says which, and nothing is picked on its own.
  let {
    rival,
    opened,
    onback,
    onrival,
    onhistory,
    onready,
    onconnect,
    shell,
  }: {
    rival: string | null;
    opened: boolean;
    onback: () => void;
    onrival: (id: string, byItself?: boolean) => void;
    onhistory: (to: { filter?: HistoryFilter; seriesId?: string }) => void;
    onready: () => void;
    onconnect?: () => void;
    shell: ShellView | null;
  } = $props();

  // Preview only: the hash can pick the sort, the range and whether the under-5 opponents show.
  const dev = import.meta.env.DEV ? new URLSearchParams(window.location.hash.slice(1)) : null;
  let sort = $state<RivalSort>((dev?.get('sort') as RivalSort | null) ?? 'games');
  let range = $state<Range>((dev?.get('range') as Range | null) ?? 'all');
  let all = $state(dev?.get('under') === 'all');
  let search = $state('');
  let view = $state<RivalsView | null>(null);
  let detail = $state<RivalDetail | null>(null);
  let missing = $state(false);
  let failed = $state(false);
  let detailFailed = $state(false);
  // The rival and range last asked for, so a pick made here is not asked for twice when it comes back as `rival`.
  let asked = '';
  // The next list is a new mode's: whoever is open and not in it gives way to its first.
  let modePicked = false;

  const lists = latest();
  const details = latest();

  async function loadList() {
    const wanted = lists.start();
    try {
      const v = await rivalsView(sort, all, search || undefined, mode);
      if (!wanted()) return;
      view = v;
      failed = false;
      const id = untrack(() => rival);
      const [repick, first] = [modePicked, v.rivals[0]?.id];
      modePicked = false;
      if (first !== undefined && !phone.current && (id === null || (repick && !v.rivals.some((r) => r.id === id)))) {
        onrival(first, true);
        await loadDetail(first);
      } else if (id !== null && (repick || detail === null)) await loadDetail(id);
    } catch {
      if (wanted() && view === null) failed = true;
    }
  }

  function pickMode(to?: string) {
    mode = to;
    asked = '';
    modePicked = true;
    return loadList();
  }

  // One opened by their name, from anywhere, can have no set in the mode that was kept.
  async function arrived() {
    if (!missing || !mode || (phone.current && !opened)) return;
    mode = undefined;
    await loadList();
  }

  $effect(() => {
    if (shell && !stillThere(mode, shell.series)) untrack(pickMode);
  });

  let modeName = $derived(
    mode === 'casual' ? t().casual : mode === 'private' ? t().private : (shell?.series?.find((s) => modeOf(s) === mode)?.name ?? t().inTournaments),
  );

  async function loadDetail(id: string | null) {
    if (id === null) return;
    asked = `${id}|${range}`;
    const wanted = details.start();
    try {
      const d = await rivalDetail(id, range, mode);
      if (!wanted()) return;
      detail = d;
      missing = d === null;
      detailFailed = false;
    } catch {
      // Not the rival the list lights: show that, and let a click on the row ask again.
      if (wanted()) {
        asked = '';
        detail = null;
        missing = false;
        detailFailed = true;
      }
    }
  }

  $effect(() => {
    const key = `${rival}|${range}`;
    const id = rival;
    untrack(() => {
      if (id !== null && key !== asked && view !== null) loadDetail(id).then(arrived);
    });
  });

  onMount(() => {
    loadList().then(arrived).then(() => requestAnimationFrame(() => requestAnimationFrame(() => onready())));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        loadList();
        loadDetail(untrack(() => rival));
      }, 250);
    });
    return () => {
      lists.stop();
      details.stop();
      clearTimeout(timer);
      off();
    };
  });
</script>

{#snippet menu()}<ModeMenu {mode} series={shell?.series} {onconnect} onmode={pickMode} />{/snippet}

<div class="rivals">
  {#if failed}
    <p class="note wide">{t().journalUnreadable}</p>
  {:else}
    {#if !phone.current || !opened}<aside class="side">
      {#if view}
        <RivalList
          rivals={view.rivals}
          under={view.under}
          {sort}
          {search}
          {all}
          picked={rival}
          onsort={(s) => {
            sort = s;
            loadList();
          }}
          onsearch={(text) => {
            search = text;
            loadList();
          }}
          onall={(on) => {
            all = on;
            loadList();
          }}
          onpick={(id) => onrival(id)}
          everyone={isTournament(mode)}
          emptyMode={mode ? t().noSetsInMode : null}
          {menu}
        />
      {/if}
    </aside>{:else}<Back onclick={onback} />{/if}
    {#if !phone.current || opened}<div class="page">
      {#if phone.current && detail && detail.id !== rival}
        <!-- The one looked at before: here no list says who is picked. -->
      {:else if detail && !missing}
        <RivalPanel
          {detail}
          {range}
          onrange={(r) => (range = r)}
          onopen={(seriesId) => onhistory({ seriesId })}
          onall={() => detail && onhistory({ filter: { opponentId: detail.id, opponentName: detail.name, lobby: mode } })}
          {mode}
          {modeName}
        />
      {:else if detailFailed}
        <p class="note">{t().rivalUnreadable}</p>
      {:else if missing}
        <p class="note">{mode ? t().noSetsInMode : t().noSetsAgainstPlayer}</p>
      {:else if view && rival === null && view.rivals.length === 0}
        <p class="note">{mode ? t().noSetsInMode : t().rivalsEmpty}</p>
      {/if}
    </div>{/if}
  {/if}
</div>

<style>
  .rivals {
    display: grid;
    grid-template-columns: 300px minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    gap: 18px;
    height: 100%;
    box-sizing: border-box;
    padding: 6px 16px 0;
  }
  .side {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding-bottom: 16px;
  }
  .side > :global(.rl) {
    flex: 1 1 auto;
  }
  .page {
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: 30px;
  }
  .note {
    color: var(--dim);
    margin: 14px 0;
  }
  .note.wide {
    grid-column: 1 / -1;
    text-align: center;
    margin: 48px 0;
  }
  @media (max-width: 1099px) {
    .rivals {
      grid-template-columns: minmax(0, 1fr);
      grid-template-rows: none;
      height: auto;
      padding-bottom: 30px;
    }
    .side,
    .page {
      overflow: visible;
      padding-bottom: 0;
    }
  }
  :global(html.phone) .rivals {
    gap: 6px;
    padding: 6px 14px 30px;
  }
</style>
