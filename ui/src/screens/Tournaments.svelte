<script module lang="ts">
  import type { TourneySort } from '../lib/types';

  // Kept while the app is open: this screen is made again at every visit.
  let sort = $state<TourneySort>('recent');
</script>

<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { onJournalChanged, tournamentDetail, tournamentsView } from '../lib/api';
  import { t } from '../lib/i18n/lang.svelte';
  import { latest } from '../lib/latest';
  import { phone } from '../lib/phone.svelte';
  import { modeOf, nothingYet } from '../lib/tourneys';
  import { tournaments } from '../lib/tournaments.svelte';
  import type { Bracket, HistoryFilter, TournamentDetail, TournamentsView } from '../lib/types';
  import Back from '../components/Back.svelte';
  import TourneyList from '../components/TourneyList.svelte';
  import TourneyPage from '../components/TourneyPage.svelte';

  // `series`: the picked one's key, `''` for all of them. A phone shows the list or the page: `opened` says which.
  let {
    series,
    bracket,
    opened,
    onback,
    onseries,
    onbracket,
    onhistory,
    onready,
  }: {
    series: string;
    bracket: Bracket | null;
    opened: boolean;
    onback: () => void;
    onseries: (series: string, byItself?: boolean) => void;
    onbracket: (bracket: Bracket | null) => void;
    onhistory: (to: { filter?: HistoryFilter; seriesId?: string }) => void;
    onready: () => void;
  } = $props();

  let list = $state<TournamentsView | null>(null);
  let failed = $state(false);
  let detail = $state<TournamentDetail | null>(null);
  let detailFailed = $state(false);
  let page: HTMLElement | undefined = $state();
  let onPage = $derived(!phone.current || opened);
  const lists = latest();
  const details = latest();

  async function loadList() {
    const wanted = lists.start();
    try {
      const view = await tournamentsView(sort);
      if (!wanted()) return;
      list = view;
      failed = false;
    } catch {
      if (wanted() && list === null) failed = true;
    }
  }

  async function loadDetail() {
    const wanted = details.start();
    try {
      const view = await tournamentDetail(series || null, bracket);
      if (!wanted()) return;
      detailFailed = false;
      // Its last set was taken off it.
      if (view === null) onseries('', true);
      else detail = view;
    } catch {
      if (wanted()) [detail, detailFailed] = [null, true];
    }
  }

  $effect(() => {
    series;
    bracket;
    if (onPage) untrack(loadDetail);
  });

  $effect(() => {
    series;
    if (page) page.scrollTop = 0;
  });

  onMount(() => {
    loadList().then(() => requestAnimationFrame(() => requestAnimationFrame(() => onready())));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(() => {
        loadList();
        if (onPage) loadDetail();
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

{#if failed}
  <p class="note whole">{t().journalUnreadable}</p>
{:else if list && !list.all}
  <p class="note whole">{nothingYet(list.rebuilding, tournaments)}</p>
{:else if list}
  <div class="tourneys">
    {#if !phone.current || !opened}
      <aside class="side">
        <TourneyList
          view={list}
          {sort}
          picked={phone.current ? null : series}
          onsort={(to) => {
            sort = to;
            loadList();
          }}
          onpick={(key) => {
            if (detailFailed && key === series) loadDetail();
            else onseries(key);
          }}
        />
      </aside>
    {:else}<Back onclick={onback} />{/if}
    {#if onPage}
      <div class="page" bind:this={page}>
        {#if detailFailed}
          <p class="note">{t().tourneysUnreadable}</p>
        {:else if detail && (!phone.current || (detail.key ?? '') === series)}
          <TourneyPage {detail} {bracket} {onbracket} onopen={(seriesId, key) => onhistory({ filter: { lobby: modeOf({ key }) }, seriesId })} />
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .tourneys {
    display: grid;
    grid-template-columns: 420px minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
    gap: 18px;
    box-sizing: border-box;
    height: 100%;
    padding: 6px 16px 0;
  }
  .side {
    display: flex;
    flex-direction: column;
    min-height: 0;
    padding-bottom: 16px;
  }
  .side > :global(.tl) {
    flex: 1 1 auto;
  }
  .page {
    min-width: 0;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: 30px;
  }
  .note {
    margin: 14px 0;
    color: var(--dim);
  }
  .note.whole {
    margin: 48px 16px;
    text-align: center;
  }
  @media (max-width: 1099px) {
    .tourneys {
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
  :global(html.phone) .tourneys {
    gap: 6px;
    padding: 6px 14px 30px;
  }
</style>
