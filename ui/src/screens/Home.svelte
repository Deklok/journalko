<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { homeView, onJournalChanged, setDetail, setMainTeam, teamList } from '../lib/api';
  import { latest } from '../lib/latest';
  import type { HistoryFilter, HomeView, SetDetail, TeamRow } from '../lib/types';
  import { dayIndex, localDays, msToNextDay, whenLabel } from '../lib/when';
  import DayBlocks from '../components/DayBlocks.svelte';
  import RecentSets from '../components/RecentSets.svelte';
  import SetLine from '../components/SetLine.svelte';
  import TeamCard from '../components/TeamCard.svelte';
  import TeamRows from '../components/TeamRows.svelte';
  import VersusHeader from '../components/VersusHeader.svelte';

  // Home: the live set on top while one runs; the main team beside today and this week;
  // then the teams and the recent sets. `onhistory` goes to History with a set or a filter.
  let {
    onhistory,
    onrival,
    onready,
  }: {
    onhistory: (to: { filter?: HistoryFilter; seriesId?: string }) => void;
    onrival: (id: string) => void;
    onready: () => void;
  } = $props();

  let view = $state<HomeView | null>(null);
  let live = $state<SetDetail | null>(null);
  let allTeams = $state<TeamRow[] | null>(null);
  let failed = $state(false);
  let teamsEl: HTMLElement | undefined = $state();

  const reads = latest();
  // Today's column and the day the shown Home is for: Home moves to the new day by itself at local 00:00 (a
  // timer from each load), and on showing the window again if the day changed meanwhile (timers stop while the
  // PC sleeps).
  let todayIndex = $state(dayIndex(Date.now()));
  let shownDay = localDays(new Date()).today[0];
  let dayTimer: ReturnType<typeof setTimeout> | undefined;

  async function load() {
    const wanted = reads.start();
    const now = Date.now();
    try {
      const v = await homeView(new Date(now));
      const d = v.live ? await setDetail(v.live) : null;
      const all = allTeams !== null ? await teamList() : null;
      if (!wanted()) return;
      view = v;
      live = d;
      // "Fewer" pressed while this load was on its way keeps the list closed.
      if (all !== null && allTeams !== null) allTeams = all;
      failed = false;
      todayIndex = dayIndex(now);
      shownDay = localDays(new Date(now)).today[0];
    } catch {
      if (wanted() && view === null) failed = true;
    }
    clearTimeout(dayTimer);
    // At least a minute: a wrong day boundary must never turn into a reload loop.
    dayTimer = setTimeout(load, Math.max(msToNextDay(Date.now()), 60_000) + 1000);
  }

  function onvisible() {
    if (document.visibilityState === 'visible' && localDays(new Date()).today[0] !== shownDay) load();
  }

  async function star(team: string) {
    try {
      await setMainTeam(team);
    } catch {
      // A team with no games cannot be the main one; the list stays as it was.
    }
    await load();
  }

  async function showAll() {
    try {
      allTeams = await teamList();
    } catch {
      allTeams = null;
    }
  }

  async function change() {
    await tick();
    teamsEl?.scrollIntoView({ behavior: 'smooth', block: 'start' });
  }

  onMount(() => {
    load().then(() => requestAnimationFrame(() => requestAnimationFrame(() => onready())));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(load, 250);
    });
    document.addEventListener('visibilitychange', onvisible);
    return () => {
      reads.stop();
      clearTimeout(timer);
      clearTimeout(dayTimer);
      document.removeEventListener('visibilitychange', onvisible);
      off();
    };
  });

  let tiles = $derived(live?.tiles ?? []);
  let board = $derived(live?.boards[0] ?? null);
  let running = $derived(tiles.length > 0 && tiles[tiles.length - 1].state === 'running' ? tiles.length : null);
  let lastTile = $derived(tiles[tiles.length - 1]);
  let fallback = $derived({ myFaces: lastTile?.myFaces ?? [], theirFaces: lastTile?.theirFaces ?? [] });
  let started = $derived(live ? whenLabel(live.startedAtMs, Date.now())[1] : '');
  let nothing = $derived(view !== null && view.setsTotal === 0);
</script>

<div class="home">
  {#if failed}
    <p class="note">The journal could not be read.</p>
  {:else if view}
    {#if view.live && live}
      <div class="livebar">
        <span class="tag">● Live set</span>
        <span class="since">Started {started}{#if running} · game {running} in progress{/if}</span>
        <button class="open" onclick={() => onhistory({ seriesId: live?.seriesId })}><span>Open full set ▸</span></button>
      </div>
      <div class="live">
        <VersusHeader {board} {fallback} scope={0} label={false} {onrival} />
        <SetLine {tiles} scope={-1} onscope={() => {}} whole={false} />
      </div>
    {/if}

    {#if nothing}
      <p class="note">Your sets will show here after your first online set.</p>
    {/if}

    <div class="top" class:withcard={view.main !== null}>
      {#if view.main}<TeamCard card={view.main} large={!view.live} onchange={change} />{/if}
      <DayBlocks today={view.today} week={view.week} todayIndex={todayIndex} onopen={(seriesId) => onhistory({ seriesId })} />
    </div>

    {#if !nothing}
      <div class="bottom">
        <div bind:this={teamsEl}>
          {#if view.teams.length > 0}
            <TeamRows teams={view.teams} total={view.teamsTotal} all={allTeams} onstar={star} onall={showAll} onfewer={() => (allTeams = null)} />
          {/if}
        </div>
        <RecentSets
          rows={view.recent}
          total={view.setsTotal}
          live={view.live !== null}
          onopen={(seriesId) => onhistory({ seriesId })}
          onall={() => onhistory({})}
          {onrival}
        />
      </div>
    {/if}
  {/if}
</div>

<style>
  .home {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 6px 16px 30px;
    box-sizing: border-box;
  }
  .livebar {
    display: flex;
    align-items: center;
    gap: 12px;
    font: italic 700 11px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .tag {
    padding: 3px 9px;
    transform: skewX(-10deg);
    background: var(--gold);
    color: var(--ink);
  }
  .since {
    color: var(--dim);
  }
  .open {
    all: unset;
    cursor: pointer;
    margin-left: auto;
    color: var(--lime);
  }
  .live {
    display: flex;
    flex-direction: column;
    gap: 10px;
    border-top: 2px solid var(--gold);
  }
  .live :global(.wrap) {
    margin-bottom: 0;
  }
  .top {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: 14px;
  }
  .top.withcard {
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
  }
  .bottom {
    display: grid;
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: 18px;
    align-items: start;
  }
  .note {
    color: var(--dim);
    text-align: center;
    margin: 28px 0 8px;
  }
  @media (max-width: 1100px) {
    .top.withcard,
    .bottom {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
