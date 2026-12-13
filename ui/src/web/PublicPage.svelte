<script lang="ts">
  // A player's shared profile, or one of its sets. The profile stays behind the set, where it was.
  import { onDestroy, untrack } from 'svelte';
  import Back from '../components/Back.svelte';
  import Face from '../components/Face.svelte';
  import HistoryRow from '../components/HistoryRow.svelte';
  import Fuse from '../components/Fuse.svelte';
  import TeamArt from '../components/TeamArt.svelte';
  import Totals from '../components/Totals.svelte';
  import WinLoss from '../components/WinLoss.svelte';
  import { language, t } from '../lib/i18n/lang.svelte';
  import { latest } from '../lib/latest';
  import { phone } from '../lib/phone.svelte';
  import { follow, rowOf, UPDATING_MS, type Answer, type PublicProfile } from './public';
  import PublicSet from './PublicSet.svelte';
  import RiotId from './RiotId.svelte';
  import { ask, session } from './session.svelte';
  import { lastSets, layout } from './top';

  let {
    riotId,
    set = null,
    start,
    onback,
    onset,
  }: {
    riotId: string;
    set?: string | null;
    // An answer already in hand.
    start?: Answer<PublicProfile>;
    onback: () => void;
    onset: (id: string) => void;
  } = $props();

  // Not there until the first answer.
  // svelte-ignore state_referenced_locally
  let got = $state(start);
  let page = $derived(got && !('updating' in got) ? got : null);
  let rows = $derived(page?.sets?.rows ?? []);
  let at = $derived(page && layout(page));
  let lead = $derived(at?.lead === 'team' ? page!.mainTeam!.faces : at?.lead === 'most' ? [page!.characters![0].face] : []);
  let last = $derived(lastSets(rows));
  const CARDS = 6;
  // Half-body cards for the most played when nothing is under them; small tiles for the rest.
  let cards = $derived(at?.chars === 'cards' ? page!.characters!.slice(0, CARDS) : []);
  let tiles = $derived(at && at.chars !== 'none' ? page!.characters!.slice(cards.length) : []);
  let section: HTMLElement | undefined = $state();
  let sentinel: HTMLElement | undefined = $state();
  // How far down the page was, and its scrolling part on a computer.
  let left = { page: 0, main: 0 };
  let again: ReturnType<typeof setTimeout> | undefined;
  // The language of what is there, while the last read worked.
  let read = '';
  const reads = latest();

  async function load(before: number | null) {
    const wanted = reads.start();
    clearTimeout(again);
    try {
      const lang = language.current;
      const answer = await ask<Answer<PublicProfile>>('public', { riotId, before, lang });
      if (!wanted()) return;
      read = lang;
      if (before !== null && page?.sets && answer && !('updating' in answer) && answer.sets && follow(answer.sets.rows, before)) {
        page.sets.rows.push(...answer.sets.rows);
        page.sets.nextBefore = answer.sets.nextBefore;
      } else got = answer;
      if (answer && 'updating' in answer) again = setTimeout(() => load(null), UPDATING_MS);
    } catch {
      // The page's own strip says why, and this is asked again once it is gone.
      read = '';
    }
  }

  function open(id: string) {
    left = { page: window.scrollY, main: section?.closest('main')?.scrollTop ?? 0 };
    onset(id);
  }

  $effect(() => {
    const to = set === null ? left : { page: 0, main: 0 };
    window.scrollTo(0, to.page);
    section?.closest('main')?.scrollTo(0, to.main);
  });

  $effect(() => {
    rows.length;
    if (!sentinel) return;
    const seen = new IntersectionObserver((entries) => {
      const next = page?.sets?.nextBefore;
      if (next != null && entries.some((e) => e.isIntersecting)) load(next);
    });
    seen.observe(sentinel);
    return () => seen.disconnect();
  });

  // Read again in another language, and once the site answers again.
  $effect(() => {
    if (session.trouble === null && read !== language.current) untrack(() => load(null));
  });
  onDestroy(() => {
    reads.stop();
    clearTimeout(again);
  });
</script>

{#snippet who({ face, games }: NonNullable<PublicProfile['characters']>[number])}
  <div><b>{face.name}</b><span>{t().web.characterGames(games)}</span></div>
{/snippet}

<section bind:this={section}>
  <Back onclick={onback} />
  {#if set !== null}{#key set}<PublicSet {riotId} id={set} />{/key}{/if}
  <div hidden={set !== null}>
    {#if got === null}
      <p>{t().web.notShared}</p>
    {:else if got && !page}
      <p>{t().web.profileUpdating}</p>
    {:else if page && at}
      {@const name = page.riotId.split('#')}
      <header class:slim={at.lead === 'none'} class:tall={at.tall} class:one={lead.length === 1} style:--len={name[0].length + name[1].length / 2}>
        {#if lead.length > 0}<div class="art"><TeamArt faces={lead} under /></div>{/if}
        <div class="copy">
          <h2><RiotId riotId={page.riotId} /></h2>
          <div>
            {#if lead.length > 0}
              <span class="star">{at.lead === 'team' ? t().mainTeamStar : t().web.mostPlayed}</span>
              <h3>{#each lead as face, i (i)}{#if i > 0}<i>+</i><wbr />{/if}{face.name}{/each}</h3>
              {#if at.lead === 'team' && page.mainTeam?.fuse}<Fuse name={page.mainTeam.fuse} />{/if}
            {/if}
            {#if at.marked}<span class="star whose">{t().web.overall}</span>{/if}
            {#if at.nums === 'team'}<div class="nums"><Totals totals={page.mainTeam!.totals!} ring={24} /></div>
            {:else if at.nums === 'overall'}<div class="nums"><Totals totals={page.overall!} ring={24} /></div>
            {:else if at.nums === 'last'}
              <div class="nums last">
                <div><b><WinLoss value={last} /></b><small>{last.results.length === 1 ? t().lastSet : t().web.lastSets(last.results.length)}</small></div>
                <div class="form" aria-hidden="true">{#each last.results as result, i (i)}<i class={result}></i>{/each}</div>
              </div>
            {/if}
          </div>
        </div>
      </header>
      {#if at.empty}<p>{t().web.nothingYet}</p>{/if}
      {#if at.overallBar}<div class="bar"><h4>{t().web.overall}</h4><Totals totals={page.overall!} ring={20} /></div>{/if}
      {#if at.chars !== 'none'}
        <h4>{t().tabs.characters}</h4>
        {#if cards.length > 0}
          <div class="cards">
            {#each cards as it, i (i)}
              <div class="ch" style:--share="{it.share}%"><TeamArt faces={[it.face]} />{@render who(it)}</div>
            {/each}
          </div>
        {/if}
        {#if tiles.length > 0}
          <div class="tiles">
            {#each tiles as it, i (i)}
              <div class="ch" style:--share="{it.share}%"><Face face={it.face} size={phone.current ? 'md' : 'ml'} side="me" />{@render who(it)}</div>
            {/each}
          </div>
        {/if}
      {/if}
      {#if rows.length > 0}
        <h4>{t().web.recentSets}</h4>
        {#each rows as row (row.id)}
          <HistoryRow row={rowOf(row)} showMine roomy dated onopen={open} />
        {/each}
        {#if page.sets?.nextBefore != null}<div class="sentinel" bind:this={sentinel}></div>{/if}
      {/if}
    {/if}
  </div>
</section>

<style>
  section {
    max-width: 1060px;
    margin: 0 auto;
    padding: 12px 16px 28px;
    box-sizing: border-box;
  }
  header {
    --ground: #11140f;
    container-type: inline-size;
    position: relative;
    display: grid;
    min-height: 350px;
    overflow: hidden;
    background: var(--ground);
    border-left: 4px solid var(--me);
    clip-path: polygon(0 0, 100% 0, 100% calc(100% - 22px), calc(100% - 22px) 100%, 0 100%);
  }
  header.tall {
    min-height: 470px;
  }
  header.slim {
    min-height: 0;
    background: linear-gradient(100deg, #1a1e14, #12151a 46%, #0e1014);
  }
  /* The art's width comes from the page's, and the words beside it end before the first face starts. */
  header > * {
    --art: min(690px, 62cqw);
    --beside: calc(100cqw - var(--art) * 0.9 - 30px);
  }
  header.one > * {
    --art: min(430px, 50cqw);
  }
  header.slim > * {
    --beside: calc(100cqw - 60px);
  }
  .art {
    position: absolute;
    inset: 0 0 0 auto;
    width: var(--art);
  }
  .copy {
    --fuse: 17px;
    --num: clamp(33px, 5cqw, 40px);
    --num-label: 14px;
    --num-gap: 6px 36px;
    position: relative;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 18px;
    min-width: 0;
    padding: 24px 30px;
    text-shadow: 0 2px 12px #000;
  }
  .slim .copy {
    --num: 52px;
    --num-gap: 12px 60px;
  }
  h2,
  h3,
  .star {
    max-width: var(--beside);
  }
  /* `--len`: the letters of the Riot ID, its small ones as halves; a letter is about half as wide as it is tall. */
  h2 {
    margin: 0;
    font: italic 700 clamp(34px, calc(var(--beside) / var(--len) * 1.9), 68px) / 0.95 var(--disp);
    font-stretch: 75%;
    overflow-wrap: anywhere;
  }
  h2 :global(small) {
    font-size: 0.42em;
  }
  h3 {
    margin: 3px 0 4px;
    font: italic 700 clamp(26px, 4cqw, 36px) / 1 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
  }
  h3 i {
    margin: 0 8px;
    color: var(--dim);
    font-size: 0.6em;
  }
  .star {
    display: block;
    color: var(--gold);
    font: italic 700 16px var(--disp);
    letter-spacing: 0.09em;
    text-transform: uppercase;
  }
  .whose {
    margin: 12px 0 -10px;
    color: var(--dim);
  }
  .nums {
    margin-top: 16px;
  }
  .last {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: var(--num-gap);
  }
  .last b {
    display: block;
    font: italic 700 var(--num) / 1 var(--disp);
    font-stretch: 75%;
  }
  .last small {
    display: block;
    margin-top: 3px;
    color: var(--dim);
    font: italic 700 var(--num-label) var(--disp);
    letter-spacing: 0.12em;
    text-transform: uppercase;
  }
  .form {
    display: flex;
    align-items: flex-end;
    gap: 4px;
    max-width: 100%;
    height: 34px;
  }
  .form i {
    width: 15px;
    min-width: 0;
    height: 24px;
    transform: skewX(-12deg);
    background: var(--faint);
  }
  .form .win {
    height: 34px;
    background: var(--me);
  }
  .form .loss {
    background: var(--them);
  }
  h4 {
    margin: 24px 0 10px;
    font: italic 700 19px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .bar {
    --num: 30px;
    --num-label: 14px;
    --num-gap: 8px 54px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--num-gap);
    margin-top: 12px;
    padding: 15px 30px;
    background: var(--panel);
    border-left: 4px solid #3a4150;
  }
  .bar h4 {
    margin: 0;
    color: var(--dim);
    font-size: 18px;
  }
  .cards,
  .tiles {
    display: grid;
    grid-template-columns: repeat(6, minmax(0, 1fr));
    gap: 8px;
  }
  .cards + .tiles {
    margin-top: 8px;
  }
  .ch {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    padding: 7px 8px 7px 7px;
    background: var(--panel);
  }
  .ch::after {
    content: '';
    position: absolute;
    left: 0;
    bottom: 0;
    width: var(--share);
    height: 3px;
    background: var(--me);
  }
  .ch div {
    min-width: 0;
  }
  .ch b {
    display: block;
    font: italic 700 18px/1.1 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
  }
  .ch span {
    color: var(--dim);
    font-size: 14px;
    white-space: nowrap;
  }
  .cards .ch {
    --panel-art: linear-gradient(170deg, #262b35, #12151a 75%);
    display: grid;
    align-items: end;
    height: 270px;
    padding: 0;
    overflow: hidden;
  }
  .cards .ch div {
    position: relative;
    padding: 34px 12px 11px;
    background: linear-gradient(transparent, rgba(8, 9, 11, 0.93) 55%);
  }
  .cards b {
    font-size: 23px;
  }
  p {
    margin: 48px 0;
    color: var(--dim);
    font-size: 16px;
    text-align: center;
  }
  .sentinel {
    height: 1px;
  }
  @media (max-width: 980px) {
    .cards,
    .tiles {
      grid-template-columns: repeat(3, minmax(0, 1fr));
    }
  }
  :global(html.phone) section {
    padding: 0 14px 28px;
  }
  :global(html.phone) header {
    --ground: #08090b;
    min-height: 0;
    margin: 0 -14px;
    border-left: 0;
    border-bottom: 3px solid var(--me);
    clip-path: none;
  }
  :global(html.phone) header > * {
    --art: max(290px, 60cqw);
    --beside: calc(100cqw - 32px);
  }
  :global(html.phone) header.one > * {
    --art: 290px;
  }
  :global(html.phone) header.tall > * {
    --art: max(380px, 60cqw);
  }
  :global(html.phone) .art {
    inset: 0 0 auto;
    width: auto;
    height: var(--art);
  }
  :global(html.phone) .copy {
    --fuse: 15px;
    --num: 26px;
    --num-label: 13px;
    --num-gap: 8px 12px;
    gap: 8px;
    padding: calc(var(--art) * 0.79) 16px 16px;
  }
  :global(html.phone) .slim .copy {
    --num-gap: 8px 10px;
    padding-top: 22px;
  }
  :global(html.phone) h2 {
    font-size: clamp(30px, calc(var(--beside) / var(--len) * 1.9), 46px);
  }
  :global(html.phone) h3 {
    margin: 2px 0;
    font-size: 27px;
  }
  :global(html.phone) .star {
    font-size: 15px;
  }
  :global(html.phone) .nums {
    margin-top: 12px;
  }
  :global(html.phone) h4 {
    margin: 20px 0 8px;
    font-size: 17px;
  }
  :global(html.phone) .bar {
    --num: 25px;
    --num-label: 13px;
    --num-gap: 8px 14px;
    display: block;
    padding: 11px 14px;
  }
  :global(html.phone) .bar h4 {
    margin: 0 0 8px;
    font-size: 16px;
  }
  :global(html.phone) .cards,
  :global(html.phone) .tiles {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  :global(html.phone) .cards .ch {
    height: 200px;
  }
</style>
