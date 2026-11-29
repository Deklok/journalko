<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { fuseArt, fuseLabel } from '../lib/fuse';
  import { tooltip } from '../lib/tooltip.svelte';
  import type { TeamVsRow } from '../lib/types';
  import Face from './Face.svelte';
  import Ring from './Ring.svelte';

  // A rival page's team block: their teams, or yours against them. One row per team: faces,
  // fuse icon, names, sets and your set record with its ring. Three rows, then "All N" opens the rest in place.
  let { title, rows, side }: { title: string; rows: TeamVsRow[]; side: 'me' | 'them' } = $props();

  const SHOWN = 3;
  const fmt = new Intl.NumberFormat('en-US');
  let all = $state(false);
  let shown = $derived(all ? rows : rows.slice(0, SHOWN));
  const half = (record: string, i: number) => record.split('-')[i] ?? '';
  const names = (r: TeamVsRow) => r.faces.map((f) => f.name).join(' · ');
</script>

<section class="tv">
  <div class="h">
    {title}
    {#if rows.length > SHOWN}<button class="all" onclick={() => (all = !all)}>{all ? t().fewer : t().allN(fmt.format(rows.length))}</button>{/if}
  </div>
  {#each shown as r (r.key)}
    {@const art = r.fuse ? fuseArt(r.fuse) : null}
    <div class="row">
      <span class="faces">{#each r.faces as face, i (i)}<Face {face} size="xs" {side} />{/each}</span>
      <span class="fz">
        {#if art}<img src="/fuses/{art.slug}.png" alt={fuseLabel(r.fuse ?? '')} use:tooltip={fuseLabel(r.fuse ?? '')} />{/if}
      </span>
      <span class="tn" use:tooltip={r.fuse ? `${names(r)} · ${fuseLabel(r.fuse)}` : names(r)}>{names(r)}</span>
      <span class="cnt">{r.sets} {r.sets === '1' ? 'set' : 'sets'}</span>
      <span class="rec" class:none={r.win === null}
        ><b><span class="w">{half(r.record, 0)}</span>-<span class="l">{half(r.record, 1)}</span></b><Ring
          win={r.win}
          pct={r.pct}
          what="sets"
        /></span
      >
    </div>
  {/each}
</section>

<style>
  .tv {
    min-width: 0;
  }
  .h {
    display: flex;
    align-items: baseline;
    gap: 6px;
    margin-bottom: 6px;
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .all {
    all: unset;
    cursor: pointer;
    margin-left: auto;
    color: var(--lime);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .all:focus-visible {
    outline: 1px solid var(--txt);
  }
  .row {
    display: grid;
    grid-template-columns: auto 20px minmax(0, 1fr) auto auto;
    align-items: center;
    gap: 9px;
    min-height: 36px;
    padding: 2px 10px 2px 4px;
    margin-bottom: 4px;
    background: var(--panel);
    white-space: nowrap;
  }
  .faces {
    display: flex;
    gap: 3px;
  }
  .fz img {
    display: block;
    width: 20px;
    height: 20px;
  }
  .tn {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    font: italic 700 12px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .cnt {
    color: var(--dim);
    font: italic 700 10px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .rec {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .rec b {
    font: italic 700 17px var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
  }
  .w {
    color: var(--me);
  }
  .l {
    color: var(--them);
  }
  .none .w,
  .none .l {
    color: var(--dim);
  }
</style>
