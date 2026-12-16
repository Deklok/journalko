<script lang="ts">
  import { onMount } from 'svelte';
  import App from '../App.svelte';
  import LangSwitch from '../components/LangSwitch.svelte';
  import { t } from '../lib/i18n/lang.svelte';
  import type { Tab } from '../lib/screen';
  import { checkedLabel, pollEveryMs } from './around';
  import { standing, stepsOf } from './back';
  import Find from './Find.svelte';
  import { arrivalOf, handOver } from './link';
  import LinkAsk from './LinkAsk.svelte';
  import Outside from './Outside.svelte';
  import PhoneMenu from './PhoneMenu.svelte';
  import Profile from './Profile.svelte';
  import { addressOf, PLACES, placeAt, type Place } from './place';
  import PublicPage from './PublicPage.svelte';
  import { LOGIN, signInAt } from './login';
  import { ask, press, refresh, session, signOut } from './session.svelte';
  import Strip from './Strip.svelte';
  import Updating from './Updating.svelte';

  let busy = $state(false);
  // To the app: the question waits to be replaced. Only the question: they may stop the browser on the way.
  let going = $state(false);
  let me = $derived(session.me);
  let every = $derived(pollEveryMs(me));

  // Their own screens, whichever one is on.
  const OWN = import.meta.env.BASE_URL;

  // Read before anything else takes the address. It stays there while they sign in or connect.
  const { question, linked } = arrivalOf(location.search);
  let late = $derived(question !== null && session.nowMs >= question.untilMs);

  // What is over their own screens: the Windows app's question, the search, or someone's shared profile.
  let over = $state<'link' | 'find' | Place | null>(placeAt(PLACES, location.pathname + location.hash) ?? (question && 'link'));
  let searching = $state('');

  const steps = stepsOf(window, String(Date.now() + Math.random()), (address) => (over = placeAt(PLACES, address)));
  const at = (next: typeof over) => (next && typeof next === 'object' ? addressOf(PLACES, next) : OWN);
  if (linked !== null) steps.settle(OWN);

  function put(next: typeof over, undo: () => void = () => {}) {
    // Opening anything else is a no: the question goes, also from the address, so Back never asks it again.
    if (over === 'link') leave();
    const was = over;
    over = next;
    steps.add(() => {
      undo();
      over = was;
    }, at(next));
  }

  // Back from what is over their screens. Where no step led to it, its address was followed.
  function leave() {
    steps.back(() => {
      over = over && typeof over === 'object' && over.set !== null ? { ...over, set: null } : null;
      steps.settle(at(over));
    });
  }

  function find() {
    if (over === 'find') return;
    searching = '';
    put('find');
  }

  // A tab, or anything else of their own, opens under what was over it.
  const own = {
    ...steps,
    add: (undo: () => void, stays = false) => (stays || over === null ? steps.add(undo) : put(null, undo)),
  };

  // Disconnected or signed out: what could be gone back to isn't there any more.
  $effect(() => {
    if (!standing(me, session.trouble)) steps.clear();
  });

  async function pressed(...what: Parameters<typeof press>) {
    busy = true;
    await press(...what);
    busy = false;
  }

  async function linkWanted() {
    session.nowMs = Date.now();
    if (question === null || late) return;
    busy = true;
    going = await handOver(question, {
      code: async (proof) => (await ask<{ code: string }>('pc-code', { proof })).code,
      asked: () => over === 'link',
      settle: () => steps.settle(OWN),
      go: (address) => location.replace(address),
    });
    busy = false;
  }

  // The email login is Cloudflare's page before this one: a reload goes through it.
  function signIn() {
    if (LOGIN === 'riot') location.assign(signInAt(location));
    else location.reload();
  }

  function look() {
    if (document.visibilityState === 'visible') refresh();
  }

  $effect(() => {
    const timer = setInterval(look, every);
    return () => clearInterval(timer);
  });

  onMount(() => {
    refresh();
    document.addEventListener('visibilitychange', look);
    return () => document.removeEventListener('visibilitychange', look);
  });
</script>

{#snippet strip()}
  {#if session.trouble}<Strip trouble={session.trouble} onsignin={signIn} onretry={refresh} />{/if}
{/snippet}
{#snippet note()}
  {#if me?.state === 'ready'}<small>{import.meta.env.MODE === 'demo' ? t().web.demoNote : checkedLabel(me.checkedAtMs, session.nowMs, t())}</small>{/if}
{/snippet}
{#snippet profile(onabout: () => void)}
  {#if me?.state === 'ready'}<Profile
      {me}
      nowMs={session.nowMs}
      {busy}
      onpress={pressed}
      onchoose={(choices) => pressed('choices', { choices })}
      onshare={(on) => pressed('share', { on })}
      onopen={() => put({ riotId: me.riotId, set: null })}
      {onabout}
      linkFailed={linked === false}
      onunlink={(id) => pressed('pc-unlink', { id })}
      startggFailed={session.startggFailed}
      onstartgg={(ask) => pressed('startgg', ask)}
      onsignout={signOut}
    />{/if}
{/snippet}
{#snippet menu(tab: Tab | null, ontab: (tab: Tab) => void)}<PhoneMenu {tab} {ontab} />{/snippet}
{#snippet page()}
  {#if over === 'link'}
    {#if me?.state === 'ready'}<LinkAsk riotId={me.riotId} {late} busy={busy || going} onyes={linkWanted} onno={leave} />{/if}
  {:else if over === 'find'}
    <Find bind:text={searching} onopen={(riotId) => put({ riotId, set: null })} />
  {:else if over}
    {@const { riotId, set } = over}
    {#key riotId}<PublicPage {riotId} {set} onback={leave} onset={(id) => put({ riotId, set: id })} />{/key}
  {/if}
{/snippet}
{#snippet updating()}<Updating />{/snippet}

{#if me?.state === 'ready'}
  <App web={{ start: linked === null ? undefined : 'profile', note, profile, menu, strip: session.trouble ? strip : null, cover: me.rebuilding ? updating : null, page: over ? page : null, onleave: leave, onfind: find, finding: over === 'find', steps: own }} />
{:else}
  <header>
    <div class="brand">JOURNAL<b>KO</b></div>
    <LangSwitch />
  </header>
  {@render strip()}
  {#if LOGIN === 'riot' && over !== null && over !== 'link'}
    {@render page()}
  {:else if me}
    <Outside {me} left={session.left} unknownPlayer={session.unknownPlayer} {busy} onconnect={(share) => pressed('connect', { share })} onsignin={signIn} onfind={find} onsignout={signOut} />
  {/if}
{/if}

<style>
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 10px 16px;
    min-height: 48px;
    box-sizing: border-box;
  }
  .brand {
    font: italic 700 24px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.02em;
  }
  .brand b {
    color: var(--lime);
    font-weight: inherit;
  }
  small {
    color: var(--dim);
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
</style>
