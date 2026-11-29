<script lang="ts">
  import { language, t } from '../lib/i18n/lang.svelte';
  import { untrack } from 'svelte';
  import { labSessionsPage } from '../lib/api';
  import type { LabSession } from '../lib/types';
  import { landed, listFor, refreshed, type LabList } from '../lib/labList';
  import { whenLabel } from '../lib/when';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';

  // Latest sessions: the two newest, then "All N sessions" expanding in place into a list
  // that loads 50 at a time as it scrolls. No bot setting (it is not in the kept log lines).
  let { latest, total }: { latest: LabSession[]; total: number } = $props();

  let open = $state(false);
  let list = $state<LabList>(untrack(() => listFor(latest, 0, language.current)));
  let loading = $state(false);
  let listEl: HTMLElement | undefined = $state();
  let shown = $derived(open ? list.rows : latest);
  const fmt = new Intl.NumberFormat('en-US');

  async function more() {
    if (loading || list.done) return;
    loading = true;
    const gen = list.gen;
    try {
      const page = await labSessionsPage(list.next ?? undefined);
      list = landed(list, gen, page);
    } catch {
      if (gen === list.gen) list = { ...list, done: true };
    } finally {
      loading = false;
    }
    // A restart while the page was on its way: the open list asks again for its first page.
    if (open && gen !== list.gen && list.rows.length === 0) more();
  }

  async function toggle() {
    open = !open;
    if (open && list.rows.length === 0) await more();
  }

  function onscroll() {
    if (!listEl) return;
    if (listEl.scrollTop + listEl.clientHeight >= listEl.scrollHeight - 80) more();
  }

  // Starts the open list again when a new session arrived or the language switched; a growing newest
  // session is updated in place.
  $effect(() => {
    const next = refreshed(untrack(() => list), latest, language.current);
    untrack(() => {
      if (next === list) return;
      const restarted = next.gen !== list.gen;
      list = next;
      if (restarted && open && !loading) more();
    });
  });
</script>

<section class="sessions">
  <div class="head">
    <span class="h">{t().latestSessions}</span>
    {#if total > latest.length}
      <button class="all" onclick={toggle}><span>{open ? t().fewerUp : t().allSessions(fmt.format(total))}</span></button>
    {/if}
  </div>
  <div class="list" class:open bind:this={listEl} {onscroll}>
    {#each shown as s (s.key)}
      {@const [day, time] = whenLabel(s.startedAtMs, Date.now())}
      <div class="row">
        <span class="when"><b>{day}</b><small>{time}</small></span>
        <span class="faces">{#each s.faces as face, i (i)}<Face {face} size="sm" side="me" />{/each}</span>
        <span class="fuse">{#if s.fuse}<Fuse name={s.fuse} />{/if}</span>
        <b class="active">{s.active}</b>
      </div>
    {/each}
  </div>
</section>

<style>
  .sessions {
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    margin-bottom: 6px;
  }
  .h {
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .all {
    all: unset;
    cursor: pointer;
    color: var(--lime);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .all:focus-visible {
    outline: 1px solid var(--txt);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .list.open {
    max-height: calc(8 * 46px);
    overflow-y: auto;
  }
  .row {
    display: grid;
    grid-template-columns: 76px auto minmax(0, 1fr) auto;
    align-items: center;
    gap: 14px;
    min-height: 42px;
    padding: 0 14px 0 10px;
    background: var(--panel);
    border-left: 3px solid var(--casual);
  }
  .when {
    display: flex;
    flex-direction: column;
    line-height: 1.15;
  }
  .when b {
    font: 600 12px var(--font);
  }
  .when small {
    color: var(--dim);
    font-size: 11px;
  }
  .faces {
    display: flex;
    gap: 3px;
  }
  .fuse {
    min-width: 0;
    overflow: hidden;
  }
  .fuse :global(.fuse) {
    margin-top: 0;
  }
  .active {
    color: var(--casual);
    font: italic 700 17px var(--disp);
    font-stretch: 75%;
    white-space: nowrap;
  }
</style>
