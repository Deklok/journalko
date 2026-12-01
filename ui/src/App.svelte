<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { invoke } from '@tauri-apps/api/core';
  import {
    dismissFirstStartNotice,
    dismissTrouble,
    dismissUpdate,
    installUpdate,
    onAboutRequested,
    onFeedbackRequested,
    onJournalChanged,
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
  import { initial, step, type Screen, type ScreenEvent } from './lib/screen';
  import type { ShellView } from './lib/types';
  import History from './screens/History.svelte';
  import Home from './screens/Home.svelte';
  import Characters from './screens/Characters.svelte';
  import Training from './screens/Training.svelte';
  import Rivals from './screens/Rivals.svelte';
  import { parseDeepLink } from './lib/deeplink';
  import SetDetail from './screens/SetDetail.svelte';
  import FirstStartNotice from './components/FirstStartNotice.svelte';
  import FeedbackDialog from './components/FeedbackDialog.svelte';
  import AboutDialog from './components/AboutDialog.svelte';
  import TopBar from './components/TopBar.svelte';
  import TroubleStrip from './components/TroubleStrip.svelte';
  import UpdateStrip from './components/UpdateStrip.svelte';
  import Tooltip from './components/Tooltip.svelte';
  import { contextMenuAllowed } from './lib/tip';

  // Wide: list and picked set side by side. Narrower: a set opens full width, with Back.
  const WIDE = 1100;

  let screen: Screen = $state(initial);
  let width = $state(window.innerWidth);
  let wide = $derived(width >= WIDE);
  let shell: ShellView | null = $state(null);
  // Pinned by the first shell answer; moves only on a pick.
  let account: AccountState = $state(initialAccount);
  let newest: string | null = $state(null);
  let listScroll = 0;
  let openedId = '';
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

  async function trayAbout() {
    try {
      if (await takeAboutRequest()) aboutOpen = true;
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

  async function send(e: ScreenEvent) {
    const before = screen.set;
    if (!wide && before === null) listScroll = window.scrollY;
    if (e.t === 'open') {
      openedId = e.seriesId;
      tiles = 0;
    }
    if (e.t === 'scope') tiles = e.tiles;
    if (e.t === 'history' || e.t === 'tab' || e.t === 'account') {
      // A new list: its newest set is learned again; a named set opens as soon as it is shown.
      newest = null;
      if (e.t === 'history' && e.seriesId) {
        openedId = e.seriesId;
        tiles = 0;
      }
    }
    const next = step(screen, e);
    screen = next;
    // Narrow: the list stays mounted (hidden) while a set is open; put the scroll back when it returns.
    if (!wide && before !== null && next.set === null) {
      await tick();
      history?.focusRow(openedId);
      window.scrollTo(0, listScroll);
    }
  }

  // History, wide, with nothing picked: the newest set opens beside the list.
  $effect(() => {
    if (screen.tab === 'history' && wide && screen.set === null && newest !== null) send({ t: 'open', seriesId: newest });
  });

  // Keys typed into the search box or a menu stay there.
  function typing(target: EventTarget | null): boolean {
    return target instanceof HTMLElement && (target.isContentEditable || ['INPUT', 'SELECT', 'TEXTAREA'].includes(target.tagName));
  }

  function onkeydown(ev: KeyboardEvent) {
    // A dialog is open: the keys are its own, not the list's behind it.
    if (feedbackOpen || aboutOpen || shell?.firstStartNotice || typing(ev.target) || screen.tab !== 'history') return;
    if (ev.key === 'Escape' || ev.key === 'Backspace') {
      // Wide: the set stays beside the list; there is nothing to go back to.
      if (!wide) send({ t: 'back' });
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

  // `Got it` stores the choice; the notice goes away for this run even if storing failed.
  async function gotIt() {
    if (await dismissFirstStart(dismissFirstStartNotice) && shell) shell = { ...shell, firstStartNotice: false };
  }

  // The release build has no WebView menu on right click (Back, Refresh, Inspect...), except in text
  // fields for copy and paste. Dev builds keep it for Inspect.
  function oncontextmenu(ev: MouseEvent) {
    if (import.meta.env.PROD && !contextMenuAllowed(ev.target)) ev.preventDefault();
  }

  onMount(() => {
    // Both listeners read once as soon as they are registered; outside the app, read here.
    const offJournal = onJournalChanged(loadShell);
    const offStatus = onStatusChanged(loadShell);
    const offUpdate = onUpdateChanged(loadShell);
    const offFeedback = onFeedbackRequested(trayFeedback);
    const offAbout = onAboutRequested(trayAbout);
    if (!('__TAURI_INTERNALS__' in window)) loadShell();
    // Dev builds only: the hash can name a set to open at load. The scope waits for the tile count.
    if (import.meta.env.DEV) {
      const hash = new URLSearchParams(window.location.hash.slice(1));
      const tab = hash.get('tab');
      if (tab === 'characters' || tab === 'history' || tab === 'training' || tab === 'rivals') send({ t: 'tab', tab });
      // `rival=<id>` opens that rival's page; `opponent=<id>&name=<name>` opens History with the opponent chip.
      const rival = hash.get('rival');
      if (rival) send({ t: 'rival', id: rival });
      const opponentId = hash.get('opponent');
      if (opponentId) send({ t: 'history', filter: { opponentId, opponentName: hash.get('name') ?? opponentId } });
      const link = parseDeepLink(window.location.hash);
      if (link) {
        pendingScope = link.scope;
        // A set is opened under its own account, whichever one played last.
        setDetail(link.seriesId)
          .then((detail) => {
            if (detail) pickAccount(detail.account);
          })
          .catch(() => {})
          .finally(() => send({ t: 'history', seriesId: link.seriesId }));
      }
    }
    return () => {
      shells.stop();
      offJournal();
      offStatus();
      offUpdate();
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

<div class="app" class:wide>
  <TopBar {shell} tab={screen.tab} ontab={(tab) => send({ t: 'tab', tab })} onaccount={pickAccount} onfeedback={() => (feedbackOpen = true)} onabout={() => (aboutOpen = true)} />
  {#if shell?.trouble}
    {@const trouble = shell.trouble}
    <TroubleStrip reason={trouble.text} onreport={() => (feedbackOpen = true)} ondismiss={() => hideTrouble(trouble.id)} />
  {/if}
  {#if shell?.update}
    {@const offer = shell.update}
    <UpdateStrip version={offer.version} notes={offer.notes} installing={offer.installing} oninstall={startUpdate} ondismiss={hideUpdate} />
  {/if}
  <!-- Rebuilt on a switch of account, so no filter, search or place in a list carries over. -->
  {#key account.switches}
  {#if screen.tab === 'home'}
    <main class="full">
      <Home onrival={(id) => send({ t: 'rival', id })} onhistory={(to) => send({ t: 'history', ...to })} onready={ready} />
    </main>
  {:else if screen.tab === 'characters'}
    <main class="full">
      <Characters onrival={(id) => send({ t: 'rival', id })} onhistory={(to) => send({ t: 'history', ...to })} onready={ready} />
    </main>
  {:else if screen.tab === 'training'}
    <main class="full">
      <Training onready={ready} />
    </main>
  {:else if screen.tab === 'rivals'}
    <main class="full">
      <Rivals
        rival={screen.rival}
        onrival={(id) => send({ t: 'rival', id })}
        onhistory={(to) => send({ t: 'history', ...to })}
        onready={ready}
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
          {shell}
          compact={wide}
          picked={wide ? (screen.set?.seriesId ?? null) : null}
          preset={screen.preset}
          onopen={(seriesId) => send({ t: 'open', seriesId })}
          onrival={(id) => send({ t: 'rival', id })}
          onnewest={(id) => (newest = id)}
          onready={ready}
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
            onback={() => send({ t: 'back' })}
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
{#if shell?.firstStartNotice}<FirstStartNotice ondismiss={gotIt} />
{:else if feedbackOpen && shell}<FeedbackDialog prefill={shell.trouble ? t().appSaid(shell.trouble.text) : ''} onclose={() => (feedbackOpen = false)} />
{:else if aboutOpen}<AboutDialog onclose={() => (aboutOpen = false)} />{/if}
<Tooltip />

<style>
  .app.wide {
    display: flex;
    flex-direction: column;
    height: 100vh;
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
