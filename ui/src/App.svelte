<script lang="ts">
  import { onMount, tick, untrack, type Snippet } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    dismissFirstStartNotice,
    dismissPastGames,
    dismissTrouble,
    dismissUpdate,
    installUpdate,
    onAboutRequested,
    onFeedbackRequested,
    onJournalChanged,
    onStartggChanged,
    onStatusChanged,
    onUpdateChanged,
    setDetail,
    shellView,
    takeAboutRequest,
    takeFeedbackRequest,
    useAccount,
  } from './lib/api';
  import { initialAccount, step as accountStep, type AccountState } from './lib/account';
  import { dismissFirstStart } from './lib/firstStart';
  import { t } from './lib/i18n/lang.svelte';
  import { latest } from './lib/latest';
  import { initial, isStep, narrowed, scrollAfter, step, tabs, undone, type Screen, type ScreenEvent, type Tab } from './lib/screen';
  import { oneAtATime } from './lib/oneAtATime.svelte';
  import { phone } from './lib/phone.svelte';
  import { connected, tournaments } from './lib/tournaments.svelte';
  import { caps } from './lib/transport';
  import type { HistoryFilter, ShellView } from './lib/types';
  import History from './screens/History.svelte';
  import Home from './screens/Home.svelte';
  import Characters from './screens/Characters.svelte';
  import Training from './screens/Training.svelte';
  import Rivals from './screens/Rivals.svelte';
  import Tournaments from './screens/Tournaments.svelte';
  import { parseDeepLink } from './lib/deeplink';
  import SetDetail from './screens/SetDetail.svelte';
  import FirstStartNotice from './components/FirstStartNotice.svelte';
  import Notice from './components/Notice.svelte';
  import FeedbackDialog from './components/FeedbackDialog.svelte';
  import AboutDialog from './components/AboutDialog.svelte';
  import TopBar from './components/TopBar.svelte';
  import TroubleStrip from './components/TroubleStrip.svelte';
  import UpdateStrip from './components/UpdateStrip.svelte';
  import Tooltip from './components/Tooltip.svelte';
  import { contextMenuAllowed } from './lib/tip';

  // What the web puts around the screens; the app has none of it.
  let {
    web,
  }: {
    web?: {
      // The tab it opens on, Home if none.
      start?: Tab;
      // In the top bar, where the app shows its account and status.
      note: Snippet;
      profile: Snippet<[onabout: () => void]>;
      // A phone's own way between the tabs.
      menu: Snippet<[tab: Tab | null, ontab: (tab: Tab) => void]>;
      // Why nothing can be read right now: the screen behind it is dimmed.
      strip: Snippet | null;
      // Stands in for the journal's own screens while they have nothing whole to show.
      cover: Snippet | null;
      // Over every screen, and of no tab.
      page: Snippet | null;
      onleave: () => void;
      onfind: () => void;
      finding: boolean;
      // The browser's Back: every step is told to it, with how to undo it. `over`: what is behind it stays.
      steps: { add: (undo: () => void, over?: boolean) => void; back: (otherwise: () => void) => void; clear: () => void };
    };
  } = $props();

  // Wide: list and picked set side by side. Narrower: a set opens full width, with Back.
  const WIDE = 1100;

  // svelte-ignore state_referenced_locally
  let screen: Screen = $state(web?.start ? step(initial, { t: 'tab', tab: web.start }) : initial);
  // Something of no tab's is over the screens.
  let covered = $derived(Boolean(web?.page));
  let lit = $derived(covered ? null : screen.tab);
  let width = $state(window.innerWidth);
  let wide = $derived(width >= WIDE);
  let shell: ShellView | null = $state(null);
  // Pinned by the first shell answer; moves only on a pick.
  let account: AccountState = $state(initialAccount);
  let newest: string | null = $state(null);
  let listScroll = 0;
  let tiles = 0;
  let pendingScope: number | null = null;
  let history: ReturnType<typeof History> | undefined = $state();
  // Report a bug is open. When the first-start notice is also due, the notice shows first.
  let feedbackOpen = $state(false);

  async function trayFeedback() {
    try {
      if (await takeFeedbackRequest()) feedbackOpen = true;
    } catch {
      // No request read: the tray item can be clicked again.
    }
  }

  // The first-start notice and Report a bug show before it.
  let aboutOpen = $state(false);
  // About opens on the start.gg field.
  let connecting = $state(false);

  async function trayAbout() {
    try {
      if (await takeAboutRequest()) openAbout();
    } catch {
      // The tray item can be clicked again.
    }
  }

  async function hideTrouble(id: string) {
    // An answer already on its way still holds the reason: it is dropped, and one asked after the
    // dismiss replaces it.
    shells.start();
    if (shell) shell = { ...shell, trouble: null };
    try {
      await dismissTrouble(id);
    } catch {
      // Not kept by the app: the strip shows again on the next shell answer, and × works again.
    }
    loadShell();
  }

  async function hideUpdate() {
    shells.start();
    if (shell) shell = { ...shell, update: null };
    try {
      await dismissUpdate();
    } catch {
      // Not kept by the app: the strip shows again on the next shell answer, and × works again.
    }
    loadShell();
  }

  // Marked installing at once, so a second click cannot reach the app; an answer already on its way
  // is dropped. The shell read after the ask says what the app holds, also when it did not take it.
  async function startUpdate() {
    shells.start();
    if (shell?.update) shell = { ...shell, update: { ...shell.update, installing: true } };
    try {
      await installUpdate();
    } catch {
      // Not taken: the read below turns the button back on.
    }
    loadShell();
  }

  // On a phone, Rivals, Characters and Tournaments show one of theirs or the list.
  const rivalPage = oneAtATime();
  const characterPage = oneAtATime();
  const tourneyPage = oneAtATime();
  let character: string | null = $state(null);
  let openedCharacter = $derived(characterPage.opened ? character : null);

  // What a step of Back returns to.
  function place() {
    return { screen, rival: rivalPage.opened, character: openedCharacter, tourney: tourneyPage.opened };
  }

  function undo(was: ReturnType<typeof place>) {
    const left = was.screen.tab !== screen.tab;
    if (left) newest = null;
    rivalPage.undo(was.rival, left);
    if (was.character) character = was.character;
    characterPage.undo(was.character !== null, left);
    tourneyPage.undo(was.tourney, left);
    show(undone(screen, was.screen));
  }

  // The page's own Back, and Escape: the same as the browser's where there is one.
  function goBack(close: () => void) {
    if (web) web.steps.back(close);
    else close();
  }

  function openCharacter(key: string) {
    const was = place();
    character = key;
    characterPage.open();
    web?.steps.add(() => undo(was));
  }

  function openAbout(startgg = false) {
    aboutOpen = true;
    connecting = startgg;
    web?.steps.add(() => (aboutOpen = false), true);
  }

  let onconnect = $derived.by(() => (shell?.startggToConnect ? () => openAbout(true) : undefined));

  async function show(next: Screen) {
    const was = screen;
    if (next.set?.seriesId !== was.set?.seriesId) tiles = 0;
    if (!wide && was.set === null && next.set !== null) listScroll = window.scrollY;
    screen = next;
    const scroll = scrollAfter(was, next);
    if (wide || scroll === 'stay') return;
    await tick();
    if (scroll === 'list' && was.set) history?.focusRow(was.set.seriesId);
    window.scrollTo(0, scroll === 'list' ? listScroll : 0);
  }

  function seeTourneys(series: string, filter: HistoryFilter) {
    screen = narrowed(screen, filter);
    send({ t: 'tourney', series });
  }

  // `byItself`: nobody asked for it, so Back doesn't undo it.
  function send(e: ScreenEvent, byItself = false) {
    const was = place();
    if (phone.current && e.t === 'rival') rivalPage.open(screen.tab === 'rivals');
    if (phone.current && (e.t === 'tab' || e.t === 'history')) rivalPage.leave();
    if (phone.current && e.t === 'tourney') tourneyPage.open(screen.tab === 'tournaments');
    if (tourneyPage.opened && (e.t === 'tab' || e.t === 'history')) tourneyPage.leave();
    if (characterPage.opened && (e.t === 'tab' || e.t === 'history' || e.t === 'rival')) characterPage.leave();
    if (e.t === 'scope') tiles = e.tiles;
    if (e.t === 'history' || e.t === 'tab' || e.t === 'account') {
      // A new list: its newest set is learned again.
      newest = null;
    }
    const next = step(screen, e);
    const asked = !byItself && (e.t === 'open' || e.t === 'tab' || e.t === 'history' || e.t === 'rival' || e.t === 'tourney');
    const turned = was.rival !== rivalPage.opened || was.character !== openedCharacter || was.tourney !== tourneyPage.opened;
    if (asked && (covered || turned || isStep(was.screen, next, wide))) web?.steps.add(() => undo(was));
    if (e.t === 'gone') web?.steps.clear();
    show(next);
  }

  // History, wide, with nothing picked: the newest set opens beside the list.
  $effect(() => {
    if (screen.tab === 'history' && wide && screen.set === null && newest !== null) send({ t: 'open', seriesId: newest }, true);
  });

  // The last of the training was taken back, or start.gg disconnected.
  $effect(() => {
    if (!tabs().includes(screen.tab)) send({ t: 'tab', tab: 'home' }, true);
  });

  // The window may be scrolled down for what was there before.
  $effect(() => {
    covered;
    untrack(() => web && window.scrollTo(0, 0));
  });

  // Keys typed into the search box or a menu stay there.
  function typing(target: EventTarget | null): boolean {
    return target instanceof HTMLElement && (target.isContentEditable || ['INPUT', 'SELECT', 'TEXTAREA'].includes(target.tagName));
  }

  function onkeydown(ev: KeyboardEvent) {
    // A dialog is open: the keys are its own, not the list's behind it.
    if (feedbackOpen || aboutOpen || shell?.firstStartNotice || typing(ev.target)) return;
    if (covered) {
      if (ev.key === 'Escape') web?.onleave();
      return;
    }
    if (screen.tab !== 'history') return;
    if (ev.key === 'Escape' || ev.key === 'Backspace') {
      // Wide: the set stays beside the list; there is nothing to go back to.
      if (!wide && screen.set !== null) goBack(() => send({ t: 'back' }));
    } else if (ev.key === 'ArrowLeft') send({ t: 'prev' });
    else if (ev.key === 'ArrowRight') send({ t: 'next', tiles });
  }

  const shells = latest();
  async function loadShell() {
    const wanted = shells.start();
    try {
      const view = await shellView();
      if (!wanted()) return;
      const next = accountStep(account, { t: 'shell', account: view.account, ids: view.accounts.map((a) => a.id) });
      // The account on screen is gone from the journal: the answer is already for the one that
      // played last, and what was picked under the old one goes.
      const moved = next.switches !== account.switches;
      account = next;
      useAccount(next.current);
      shell = view;
      if (view.startgg !== undefined) connected(view.startgg);
      if (moved) send({ t: 'account' });
    } catch {
      // The bar keeps what it had.
    }
  }

  function pickAccount(id: string) {
    const next = accountStep(account, { t: 'pick', id });
    if (next === account) return;
    account = next;
    useAccount(id);
    send({ t: 'account' });
    loadShell();
  }

  // As with the update strip: an answer on its way still has the line.
  async function hidePastGames() {
    shells.start();
    if (shell) shell = { ...shell, pastGames: 0 };
    try {
      await dismissPastGames();
    } catch {
      // Not kept: the line is back with the next answer, and can be put away again.
    }
    loadShell();
  }

  // `Got it` stores the choice; the notice goes away for this run even if storing failed.
  async function gotIt() {
    if (await dismissFirstStart(dismissFirstStartNotice) && shell) shell = { ...shell, firstStartNotice: false };
  }

  // The release build has no WebView menu on right click (Back, Refresh, Inspect...), except in text
  // fields for copy and paste. Dev builds keep it for Inspect.
  function oncontextmenu(ev: MouseEvent) {
    if (caps().desktop && import.meta.env.PROD && !contextMenuAllowed(ev.target)) ev.preventDefault();
  }

  onMount(() => {
    // Both listeners read once as soon as they are registered; outside the app, read here.
    const offJournal = onJournalChanged(loadShell);
    const offStatus = onStatusChanged(loadShell);
    const offUpdate = onUpdateChanged(loadShell);
    const offStartgg = onStartggChanged(loadShell);
    const offFeedback = onFeedbackRequested(trayFeedback);
    const offAbout = onAboutRequested(trayAbout);
    if (!('__TAURI_INTERNALS__' in window)) loadShell();
    // Dev builds only: the hash can name a set to open at load. The scope waits for the tile count.
    if (import.meta.env.DEV) {
      const hash = new URLSearchParams(window.location.hash.slice(1));
      const tab = hash.get('tab');
      if (tab) send({ t: 'tab', tab: tab as Tab }, true);
      // `rival=<id>` opens that rival's page; `opponent=<id>&name=<name>` opens History with the opponent chip.
      const rival = hash.get('rival');
      if (rival) send({ t: 'rival', id: rival }, true);
      const opponentId = hash.get('opponent');
      if (opponentId) send({ t: 'history', filter: { opponentId, opponentName: hash.get('name') ?? opponentId } }, true);
      const link = parseDeepLink(window.location.hash);
      if (link) {
        pendingScope = link.scope;
        // A set is opened under its own account, whichever one played last.
        setDetail(link.seriesId)
          .then((detail) => {
            if (detail) pickAccount(detail.account);
          })
          .catch(() => {})
          .finally(() => send({ t: 'history', seriesId: link.seriesId }, true));
      }
    }
    return () => {
      shells.stop();
      offJournal();
      offStatus();
      offUpdate();
      offStartgg();
      offFeedback();
      offAbout();
    };
  });

  function onscope(scope: number, count: number) {
    send({ t: 'scope', scope, tiles: count });
    if (pendingScope !== null) {
      const want = pendingScope;
      pendingScope = null;
      send({ t: 'scope', scope: want, tiles: count });
    }
  }

  let painted = false;
  function ready() {
    if (painted) return;
    painted = true;
    if ('__TAURI_INTERNALS__' in window) invoke('ui_ready');
  }
</script>

<svelte:window bind:innerWidth={width} {onkeydown} {oncontextmenu} />

{#snippet pastGames()}
  {#if shell?.pastGames}<Notice text={t().pastGamesIn(shell.pastGames)} button={t().gotIt} onbutton={hidePastGames} />{/if}
{/snippet}

<div class="app" class:wide>
  <TopBar {shell} tab={lit} ontab={(tab) => send({ t: 'tab', tab })} onaccount={pickAccount} onfeedback={() => (feedbackOpen = true)} onabout={() => openAbout()} note={web?.note} onfind={web?.onfind} finding={web?.finding} />
  {#if shell?.trouble}
    {@const trouble = shell.trouble}
    <TroubleStrip reason={trouble.text} onreport={() => (feedbackOpen = true)} ondismiss={() => hideTrouble(trouble.id)} />
  {/if}
  {#if shell?.update}
    {@const offer = shell.update}
    <UpdateStrip version={offer.version} notes={offer.notes} installing={offer.installing} oninstall={startUpdate} ondismiss={hideUpdate} />
  {/if}
  {@render web?.strip?.()}
  <div class="screen" class:dimmed={web?.strip}>
  <!-- Rebuilt on a switch of account, so no filter, search or place in a list carries over. -->
  {#key account.switches}
  {#if web?.page}
    <main class="full">{@render web.page()}</main>
  {:else if web && screen.tab === 'profile'}
    <main class="full">{@render web.profile(() => openAbout())}</main>
  {:else if web?.cover}
    <main class="full">{@render web.cover()}</main>
  {:else if screen.tab === 'home'}
    <main class="full">
      <Home {pastGames} onrival={(id) => send({ t: 'rival', id })} onhistory={(to) => send({ t: 'history', ...to })} onready={ready} />
    </main>
  {:else if screen.tab === 'tournaments'}
    <main class="full">
      <Tournaments
        series={screen.tourney ?? ''}
        bracket={screen.bracket}
        opened={tourneyPage.opened}
        onback={() => goBack(tourneyPage.back)}
        onseries={(series, byItself) => send({ t: 'tourney', series }, byItself)}
        onbracket={(bracket) => send({ t: 'bracket', bracket })}
        onhistory={(to) => send({ t: 'history', ...to })}
        onready={ready}
      />
    </main>
  {:else if screen.tab === 'characters'}
    <main class="full">
      <Characters opened={openedCharacter} onopen={openCharacter} onback={() => goBack(characterPage.back)} onrival={(id) => send({ t: 'rival', id })} onhistory={(to) => send({ t: 'history', ...to })} onready={ready} {onconnect} {shell} />
    </main>
  {:else if screen.tab === 'training'}
    <main class="full">
      <Training onready={ready} />
    </main>
  {:else if screen.tab === 'rivals'}
    <main class="full">
      <Rivals
        rival={screen.rival}
        opened={rivalPage.opened}
        onback={() => goBack(rivalPage.back)}
        onrival={(id, byItself) => send({ t: 'rival', id }, byItself)}
        onhistory={(to) => send({ t: 'history', ...to })}
        onready={ready}
        {onconnect}
        {shell}
      />
    </main>
  {:else}
  <!-- History is unmounted on every tab change, so it reloads each time you come back: the list is fresh and
       its scroll and selection are not kept (the newest set opens again when wide). Keeping its place is a
       possible change. -->
  <main class="split">
    <div class="list" hidden={!wide && screen.set !== null}>
      {#key screen.preset?.n ?? 0}
        <History
          bind:this={history}
          {pastGames}
          {shell}
          compact={wide || phone.current}
          picked={wide ? (screen.set?.seriesId ?? null) : null}
          preset={screen.preset}
          onopen={(seriesId) => send({ t: 'open', seriesId })}
          onrival={(id) => send({ t: 'rival', id })}
          onnewest={(id) => (newest = id)}
          onready={ready}
          {onconnect}
          onsee={tournaments.there ? seeTourneys : undefined}
        />
      {/key}
    </div>
    {#if screen.set}
      {#key screen.set.seriesId}
        <div class="detail">
          <SetDetail
            seriesId={screen.set.seriesId}
            scope={screen.set.scope}
            {onscope}
            onback={() => goBack(() => send({ t: 'back' }))}
            ongone={() => send({ t: 'gone' })}
            onrival={(id) => send({ t: 'rival', id })}
            showBack={!wide}
          />
        </div>
      {/key}
    {/if}
  </main>
  {/if}
  {/key}
  </div>
</div>
{#if shell?.firstStartNotice}<FirstStartNotice ondismiss={gotIt} />
{:else if feedbackOpen && shell}<FeedbackDialog prefill={shell.trouble ? t().appSaid(shell.trouble.text) : ''} onclose={() => (feedbackOpen = false)} />
{:else if aboutOpen}<AboutDialog {connecting} onclose={() => goBack(() => (aboutOpen = false))} />{/if}
{#if phone.current}{@render web?.menu(lit, (tab) => send({ t: 'tab', tab }))}{/if}
<Tooltip />

<style>
  .app.wide {
    display: flex;
    flex-direction: column;
    height: 100vh;
  }
  .screen {
    display: contents;
  }
  .screen.dimmed > :global(*) {
    opacity: 0.35;
  }
  .wide main.full {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
  }
  .wide main.split {
    flex: 1 1 auto;
    min-height: 0;
    display: grid;
    grid-template-columns: 420px minmax(0, 1fr);
  }
  .wide .list,
  .wide .detail {
    min-height: 0;
    overflow-y: auto;
  }
  .wide .list {
    border-right: 1px solid var(--line);
  }
  .list[hidden] {
    display: none;
  }
</style>
