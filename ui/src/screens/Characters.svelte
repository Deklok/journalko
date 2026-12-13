<script module lang="ts">
  // Kept while the app is open: this screen is made again at every visit.
  let mode = $state<string>();
</script>

<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { onMount, untrack } from 'svelte';
  import { characterDetail, charactersView, onJournalChanged } from '../lib/api';
  import { latest } from '../lib/latest';
  import { phone } from '../lib/phone.svelte';
  import { stillThere } from '../lib/tourneys';
  import type { CharacterDetail, CharSort, HistoryFilter, Range, RosterEntry, ShellView } from '../lib/types';
  import Back from '../components/Back.svelte';
  import CharacterPanel from '../components/CharacterPanel.svelte';
  import ModeMenu from '../components/ModeMenu.svelte';
  import Roster from '../components/Roster.svelte';

  // Roster: always all time. Panel: over the range. On first open the top character of the sort is picked.
  // A phone shows the roster or one character, never both: `opened` is that one.
  let {
    opened,
    onopen,
    onback,
    onhistory,
    onrival,
    onready,
    onconnect,
    shell,
  }: {
    opened: string | null;
    onopen: (key: string) => void;
    onback: () => void;
    onhistory: (to: { filter?: HistoryFilter; seriesId?: string }) => void;
    onrival: (id: string) => void;
    onready: () => void;
    onconnect?: () => void;
    shell: ShellView | null;
  } = $props();

  // Preview only: the hash can pick the sort, the range and the character.
  const dev = import.meta.env.DEV ? new URLSearchParams(window.location.hash.slice(1)) : null;
  let sort = $state<CharSort>((dev?.get('sort') as CharSort | null) ?? 'games');
  let range = $state<Range>((dev?.get('range') as Range | null) ?? 'all');
  let roster = $state<RosterEntry[]>([]);
  let picked = $state<string | null>(untrack(() => opened) ?? dev?.get('char') ?? null);
  let detail = $state<CharacterDetail | null>(null);
  let failed = $state(false);
  // The next roster is a new mode's: whoever is open and not in it gives way to its first.
  let modePicked = false;

  const rosters = latest();
  const details = latest();

  async function loadRoster() {
    const wanted = rosters.start();
    try {
      const view = await charactersView(sort, mode);
      if (!wanted()) return;
      roster = view.roster;
      failed = false;
      const repick = modePicked;
      modePicked = false;
      const gone = repick && opened === null && !roster.some((e) => e.key === picked && e.played);
      if ((picked === null || gone) && roster.length > 0) picked = roster[0].key;
      if (repick || detail === null) await loadDetail();
    } catch {
      if (wanted() && roster.length === 0) failed = true;
    }
  }

  async function loadDetail() {
    if (picked === null) return;
    const wanted = details.start();
    try {
      const d = await characterDetail(picked, range, mode);
      if (wanted()) detail = d;
    } catch {
      // The panel keeps what it showed.
    }
  }

  function pickMode(to?: string) {
    mode = to;
    modePicked = true;
    return loadRoster();
  }

  $effect(() => {
    if (shell && !stillThere(mode, shell.series)) untrack(pickMode);
  });

  function show(slug: string) {
    picked = slug;
    loadDetail();
  }

  function pick(slug: string) {
    if (phone.current) onopen(slug);
    show(slug);
  }

  // Back can reach a character that isn't the one last picked.
  $effect(() => {
    const open = opened;
    if (open !== null) untrack(() => open !== picked && show(open));
  });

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

{#snippet menu()}<ModeMenu {mode} series={shell?.series} {onconnect} onmode={pickMode} />{/snippet}

<div class="chars">
  {#if failed}
    <p class="note">{t().journalUnreadable}</p>
  {:else}
    {#if !phone.current || opened === null}<Roster
      {roster}
      {sort}
      {picked}
      onsort={(s) => {
        sort = s;
        loadRoster();
      }}
      onpick={pick}
      {menu}
    />{:else}<Back onclick={onback} />{/if}
    {#if detail && (!phone.current || (opened !== null && detail.key === picked))}
      <CharacterPanel
        {detail}
        {range}
        onrange={(r) => {
          range = r;
          loadDetail();
        }}
        onopen={(seriesId) => onhistory({ seriesId })}
        {onrival}
        onall={() => picked && onhistory({ filter: { character: picked, mine: true, lobby: mode } })}
        {mode}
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
  @media (max-width: 900px) {
    .chars {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  :global(html.phone) .chars {
    gap: 6px;
    padding: 6px 14px 30px;
  }
</style>
