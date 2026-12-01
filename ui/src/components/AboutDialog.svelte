<script lang="ts">
  import DialogCard from './DialogCard.svelte';
  import { t } from '../lib/i18n/lang.svelte';
  import { onDestroy, onMount } from 'svelte';
  import { aboutInfo, checkForUpdates, onUpdateChanged } from '../lib/api';
  import { latest } from '../lib/latest';
  import { PAGE_ADDRESS, SOURCE_ADDRESS, checkButton, checkResult } from '../lib/about';
  import type { AboutInfo } from '../lib/types';
  let { onclose }: { onclose: () => void } = $props();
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

  let off = () => {};
  onMount(() => {
    off = onUpdateChanged(load);
    if (!('__TAURI_INTERNALS__' in window)) load();
    closeButton?.focus();
  });
  onDestroy(() => {
    off();
    reads.stop();
  });

  function onkeydown(ev: KeyboardEvent) {
    if (ev.key === 'Escape') onclose();
  }
</script>

<DialogCard labelledby="about-title" {onkeydown}>
  <h2 id="about-title">{t().aboutTitle}</h2>
  {#if info}<p class="version">{t().aboutVersion(info.version)}</p>{/if}
  {#if button}
    <div class="check">
      <button onclick={check} disabled={button.disabled}>{button.label}</button>
      {#if result}<span role="status">{result}</span>{/if}
    </div>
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
  <button class="close" bind:this={closeButton} onclick={onclose}>{t().close}</button>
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
    color: var(--dim);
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
  button {
    all: unset;
    box-sizing: border-box;
    padding: 5px 18px;
    border: 1px solid var(--me);
    color: var(--me);
    cursor: pointer;
    white-space: nowrap;
    font: italic 700 12px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  button.close {
    display: block;
    margin: 14px 0 0 auto;
    border-color: var(--line);
    color: var(--dim);
  }
  button:hover:not(:disabled) {
    background: var(--me);
    color: var(--ink);
  }
  button.close:hover {
    background: var(--line);
    color: var(--txt);
  }
  button:disabled {
    opacity: 0.4;
    cursor: default;
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 2px;
  }
</style>
