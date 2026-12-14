<script lang="ts">
  import DialogButton from './DialogButton.svelte';
  import DialogCard from './DialogCard.svelte';
  import LinkPc from './LinkPc.svelte';
  import StartggBox from './StartggBox.svelte';
  import { t } from '../lib/i18n/lang.svelte';
  import { onDestroy, onMount } from 'svelte';
  import { aboutInfo, cancelLink, checkForUpdates, connectStartgg, leaveStartgg, linkInfo, linkPc, onLinkChanged, onPastGames, onStartggChanged, onUpdateChanged, startggInfo, unlinkPc } from '../lib/api';
  import { latest } from '../lib/latest';
  import { caps } from '../lib/transport';
  import { PAGE_ADDRESS, SOURCE_ADDRESS, checkButton, checkResult, showsLink } from '../lib/about';
  import type { AboutInfo, LinkInfo, StartggInfo } from '../lib/types';
  // `connecting`: opens on the start.gg field.
  let { onclose, connecting = false }: { onclose: () => void; connecting?: boolean } = $props();
  let info = $state<AboutInfo | null>(null);
  let asking = $state(false);
  let askFailed = $state(false);
  let closeButton: HTMLButtonElement | undefined = $state();
  let button = $derived(info && checkButton(info, asking, t()));
  let result = $derived(info && checkResult(info, askFailed, t()));

  // Reads from the mount, each update-changed and the end of a check can answer out of order.
  const reads = latest();
  async function load() {
    const wanted = reads.start();
    try {
      const next = await aboutInfo();
      if (wanted()) info = next;
    } catch {
      // Keeps the last info; the next update-changed reads again.
    }
  }

  async function check() {
    asking = true;
    askFailed = false;
    // The disabled button drops focus to <body>, where Escape would not reach the dialog.
    closeButton?.focus();
    try {
      await checkForUpdates();
    } catch {
      askFailed = true;
    }
    asking = false;
    await load();
  }

  let link = $state<LinkInfo | null>(null);
  let versionClicks = $state(0);
  // Plain text to everyone: nothing says that it can be clicked.
  function countClicks(version: HTMLElement) {
    const count = () => void (versionClicks += 1);
    version.addEventListener('click', count);
    return () => version.removeEventListener('click', count);
  }
  let linking = $state(false);
  const linkReads = latest();
  // Reads the link, or what pressing one of its buttons made of it.
  async function readLink(ask: () => Promise<LinkInfo> = linkInfo) {
    const wanted = linkReads.start();
    try {
      const next = await ask();
      if (wanted()) link = next;
    } catch {
      // What is shown stays, and the button can be pressed again.
    }
  }

  async function pressLink(ask: () => Promise<LinkInfo>) {
    linking = true;
    closeButton?.focus();
    await readLink(ask);
    linking = false;
  }

  let startgg = $state<StartggInfo | null>(null);
  let asked = $state(false);
  let notOne = $state(false);
  const startggReads = latest();
  async function readStartgg(ask: () => Promise<StartggInfo> = startggInfo): Promise<unknown> {
    const wanted = startggReads.start();
    try {
      const next = await ask();
      if (wanted()) startgg = next;
    } catch (e) {
      // The app's log says why, and the button can be pressed again.
      return e;
    }
  }

  async function pressStartgg(ask: () => Promise<StartggInfo>) {
    asked = true;
    notOne = false;
    closeButton?.focus();
    notOne = (await readStartgg(ask)) === 'not a profile';
    asked = false;
  }

  let off = [() => {}];
  onMount(() => {
    const outside = !('__TAURI_INTERNALS__' in window);
    off = [onUpdateChanged(load)];
    if (caps().updater && outside) load();
    if (caps().desktop) {
      off.push(onLinkChanged(() => readLink()), onStartggChanged(() => readStartgg()));
      off.push(onPastGames((past) => link && past && (link = { ...link, past })));
      if (outside) {
        readLink();
        readStartgg();
      }
    }
    closeButton?.focus();
  });
  onDestroy(() => {
    off.forEach((stop) => stop());
    reads.stop();
    linkReads.stop();
    startggReads.stop();
  });

  function onkeydown(ev: KeyboardEvent) {
    if (ev.key === 'Escape') onclose();
  }
</script>

<DialogCard labelledby="about-title" {onkeydown}>
  <h2 id="about-title">{t().aboutTitle}</h2>
  {#if info}
    <div class="check">
      <p class="version" {@attach countClicks}>{t().aboutVersion(info.version)}</p>
      {#if button}
        <DialogButton quiet onclick={check} disabled={button.disabled}>{button.label}</DialogButton>
        {#if result}<span role="status">{result}</span>{/if}
      {/if}
    </div>
  {/if}
  {#if startgg?.canConnect}
    <section>
      <h3>start.gg</h3>
      <StartggBox app typing={connecting} startgg={startgg.startgg} shared={startgg.shared} failed={notOne} onconnect={(link) => pressStartgg(() => connectStartgg(link))} onleave={() => pressStartgg(leaveStartgg)}>
        {#snippet button(label, onclick)}<DialogButton quiet={!!onclick} disabled={asked} {onclick}>{label}</DialogButton>{/snippet}
      </StartggBox>
    </section>
  {/if}
  {#if link && showsLink(link, versionClicks)}
    <LinkPc info={link} busy={linking} onlink={() => pressLink(linkPc)} oncancel={() => pressLink(cancelLink)} onunlink={() => pressLink(unlinkPc)} />
  {/if}
  {#each t().aboutNotices as notice}
    <p>{notice.text}</p>
    {#if notice.original}<p class="legal" lang="en">{notice.original}</p>{/if}
  {/each}
  <dl>
    <dd>{t().license}</dd>
    <dd>{t().sourceCode} <span class="sel">{SOURCE_ADDRESS}</span></dd>
    <dd>{t().downloadPage} <span class="sel">{PAGE_ADDRESS}</span></dd>
  </dl>
  <div class="close"><DialogButton quiet bind:el={closeButton} onclick={onclose}>{t().close}</DialogButton></div>
</DialogCard>

<style>
  h2 {
    margin: 0 0 4px;
    font: italic 700 18px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--me);
  }
  p,
  dd {
    margin: 0 0 8px;
    font: 400 12px/1.5 var(--font);
    color: var(--txt);
  }
  .version {
    margin: 0;
    color: var(--dim);
  }
  section {
    margin: 12px 0;
    padding: 10px 0 0;
    border-top: 1px solid var(--line);
  }
  h3 {
    margin: 0 0 4px;
    font: italic 700 15px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--me);
  }
  p.legal {
    margin-top: -4px;
    font-size: 11px;
    line-height: 1.45;
    color: var(--dim);
  }
  .check {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px 12px;
    margin: 6px 0 14px;
  }
  .check span {
    font: 400 12px var(--font);
    color: var(--txt);
  }
  dl {
    margin: 12px 0 0;
    padding-top: 10px;
    border-top: 1px solid var(--line);
  }
  dd {
    margin: 0 0 2px;
    color: var(--dim);
  }
  .sel {
    color: var(--txt);
    user-select: text;
    cursor: text;
  }
  .close {
    display: flex;
    justify-content: flex-end;
    margin-top: 14px;
  }
</style>
