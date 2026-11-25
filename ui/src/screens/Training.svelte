<script lang="ts">
  import { onMount } from 'svelte';
  import { onJournalChanged, setMainTeam, trainingView } from '../lib/api';
  import { latest } from '../lib/latest';
  import type { Range, TrainingView } from '../lib/types';
  import LabCalendar from '../components/LabCalendar.svelte';
  import LabSessions from '../components/LabSessions.svelte';
  import LabTeams from '../components/LabTeams.svelte';

  // Training: lab time by team, the latest sessions, and a month
  // calendar with this week's, the shown month's and all-time active lab time. Active time only.
  let { onready }: { onready: () => void } = $props();

  const now = new Date();
  let range = $state<Range>('all');
  let year = $state(now.getFullYear());
  let month = $state(now.getMonth());
  let view = $state<TrainingView | null>(null);
  let failed = $state(false);
  const reads = latest();

  async function load() {
    const wanted = reads.start();
    try {
      const v = await trainingView(range, year, month);
      if (!wanted()) return;
      view = v;
      failed = false;
    } catch {
      if (wanted() && view === null) failed = true;
    }
  }

  function pick(r: Range) {
    range = r;
    load();
  }

  function shift(by: number) {
    const d = new Date(year, month + by, 1);
    year = d.getFullYear();
    month = d.getMonth();
    load();
  }

  async function star(team: string) {
    try {
      await setMainTeam(team);
    } catch {
      // Refused: the list stays as it was.
    }
    await load();
  }

  onMount(() => {
    // Dev builds only: `#range=7d` opens a range for the screenshots.
    if (import.meta.env.DEV) {
      const r = new URLSearchParams(window.location.hash.slice(1)).get('range');
      if (r === '7d' || r === '30d' || r === 'all') range = r;
    }
    load().then(() => requestAnimationFrame(() => requestAnimationFrame(() => onready())));
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(load, 250);
    });
    return () => {
      reads.stop();
      clearTimeout(timer);
      off();
    };
  });

  let current = $derived(year === now.getFullYear() && month === now.getMonth());
  let monthName = $derived(new Date(Date.UTC(year, month, 15)).toLocaleString('en-US', { month: 'long', timeZone: 'UTC' }));
</script>

<div class="training">
  {#if failed}
    <p class="note">The journal could not be read.</p>
  {:else if view}
    <div class="left">
      {#if view.empty}
        <p class="note">Lab time shows here after your first training session.</p>
      {:else}
        <LabTeams cards={view.cards} rows={view.rows} {range} onrange={pick} onstar={star} />
        {#if view.cards.length === 0}
          <p class="note">No lab time in this range.</p>
        {/if}
        <LabSessions latest={view.latest} total={view.sessionsTotal} />
      {/if}
    </div>
    <aside class="right">
      <LabCalendar
        days={view.calendar}
        {year}
        {month}
        today={current ? now.getDate() : 0}
        canNext={!current}
        onprev={() => shift(-1)}
        onnext={() => shift(1)}
      />
      <div class="totals">
        <div class="total"><b>{view.week}</b><small>Active lab time · this week</small></div>
        <div class="total"><b>{view.month}</b><small>Active lab time · {monthName}</small></div>
        <div class="total"><b>{view.allTime}</b><small>Active lab time · all time</small></div>
      </div>
    </aside>
  {/if}
</div>

<style>
  .training {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 290px;
    gap: 16px;
    padding: 6px 16px 30px;
    align-items: start;
  }
  .left {
    display: flex;
    flex-direction: column;
    gap: 16px;
    min-width: 0;
  }
  .right,
  .totals {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .total {
    display: flex;
    flex-direction: column;
    padding: 10px 14px;
    background: var(--panel);
    border-bottom: 2px solid var(--line);
  }
  .total b {
    color: var(--casual);
    font: italic 700 28px/1 var(--disp);
    font-stretch: 75%;
  }
  .total small {
    margin-top: 4px;
    color: var(--dim);
    font: italic 700 9px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .note {
    color: var(--dim);
    text-align: center;
    margin: 28px 0 8px;
  }
  @media (max-width: 1000px) {
    .training {
      grid-template-columns: minmax(0, 1fr);
    }
    .right {
      flex-direction: row;
      align-items: flex-start;
    }
    .right :global(.cal) {
      flex: 0 0 300px;
    }
    .totals {
      flex: 1 1 auto;
      min-width: 0;
    }
  }
</style>
