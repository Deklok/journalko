<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { onMount } from 'svelte';
  import { characterDetail, charactersView, onJournalChanged } from '../lib/api';
  import { latest } from '../lib/latest';
  import type { CharacterDetail, CharSort, HistoryFilter, Range, RosterEntry } from '../lib/types';
  import CharacterPanel from '../components/CharacterPanel.svelte';
  import Roster from '../components/Roster.svelte';

  // Characters: the roster on the left, always all time; the picked character on the
  // right, over the range. On first open the top character of the sort is picked.
  let {
    onhistory,
    onrival,
    onready,
  }: {
    onhistory: (to: { filter?: HistoryFilter; seriesId?: string }) => void;
    onrival: (id: string) => void;
    onready: () => void;
  } = $props();

  // Preview only: the hash can pick the sort, the range and the character.
  const dev = import.meta.env.DEV ? new URLSearchParams(window.location.hash.slice(1)) : null;
  let sort = $state<CharSort>((dev?.get('sort') as CharSort | null) ?? 'games');
  let range = $state<Range>((dev?.get('range') as Range | null) ?? 'all');
  let roster = $state<RosterEntry[]>([]);
  let picked = $state<string | null>(dev?.get('char') ?? null);
  let detail = $state<CharacterDetail | null>(null);
  let failed = $state(false);

  const rosters = latest();
  const details = latest();

  async function loadRoster() {
    const wanted = rosters.start();
    try {
      const view = await charactersView(sort);
      if (!wanted()) return;
      roster = view.roster;
      failed = false;
      if (picked === null && roster.length > 0) picked = roster[0].key;
      if (detail === null) await loadDetail();
    } catch {
      if (wanted() && roster.length === 0) failed = true;
    }
  }

  async function loadDetail() {
    if (picked === null) return;
    const wanted = details.start();
    try {
      const d = await characterDetail(picked, range);
      if (wanted()) detail = d;
    } catch {
      // The panel keeps what it showed.
    }
  }

  function pick(slug: string) {
    picked = slug;
    loadDetail();
  }

  onMount(() => {
    Promise.all([loadRoster()]).then(() => requestAnimationFrame(() => requestAnimationFrame(() => onready())));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        loadRoster();
        loadDetail();
      }, 250);
    });
    return () => {
      rosters.stop();
      details.stop();
      clearTimeout(timer);
      off();
    };
  });
</script>

<div class="chars">
  {#if failed}
    <p class="note">{t().journalUnreadable}</p>
  {:else}
    <Roster
      {roster}
      {sort}
      {picked}
      onsort={(s) => {
        sort = s;
        loadRoster();
      }}
      onpick={pick}
    />
    {#if detail}
      <CharacterPanel
        {detail}
        {range}
        onrange={(r) => {
          range = r;
          loadDetail();
        }}
        onopen={(seriesId) => onhistory({ seriesId })}
        {onrival}
        onall={() => picked && onhistory({ filter: { character: picked, mine: true } })}
      />
    {/if}
  {/if}
</div>

<style>
  .chars {
    display: grid;
    /* The roster is at least 320 px and as wide as its sort row, whose Spanish words run longer. */
    grid-template-columns: minmax(320px, max-content) minmax(0, 1fr);
    gap: 18px;
    padding: 6px 16px 30px;
    align-items: start;
  }
  .note {
    grid-column: 1 / -1;
    color: var(--dim);
    text-align: center;
    margin: 48px 0;
  }
  /* A narrow window: the roster above the character's panel, so neither is squeezed. */
  @media (max-width: 900px) {
    .chars {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
