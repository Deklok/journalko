<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { onDestroy, onMount } from 'svelte';
  import { sendFeedback } from '../lib/api';
  import { MESSAGE_MAX, canSend, escapeCloses, submit } from '../lib/feedback';
  // `prefill`: the trouble the app ran into, written in for the player; it can be sent as it is.
  let { onclose, prefill = '' }: { onclose: () => void; prefill?: string } = $props();
  // How long "Sent. Thanks!" stays before the dialog closes.
  const SENT_SHOWN_MS = 1200;
  // The text the dialog opened with; Escape compares against it even if the trouble changes since.
  // svelte-ignore state_referenced_locally
  const openedWith = prefill;
  let message = $state(openedWith);
  let sending = $state(false);
  let sent = $state(false);
  let error = $state('');
  let box: HTMLTextAreaElement | undefined = $state();
  let closing: ReturnType<typeof setTimeout> | undefined;
  onMount(() => box?.focus());
  onDestroy(() => clearTimeout(closing));

  async function send() {
    if (!canSend(message, sending)) return;
    sending = true;
    error = '';
    const result = await submit(sendFeedback, message);
    sending = false;
    if (result.ok) {
      sent = true;
      closing = setTimeout(onclose, SENT_SHOWN_MS);
    } else {
      // The text stays in the box for another try.
      error = result.text;
    }
  }

  function onkeydown(ev: KeyboardEvent) {
    if (ev.key === 'Escape' && !sending && escapeCloses(message, openedWith)) onclose();
  }
</script>

<div class="scrim">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="card" role="dialog" aria-modal="true" aria-labelledby="feedback-title" tabindex="-1" {onkeydown}>
    <h2 id="feedback-title">{t().feedbackTitle}</h2>
    {#if sent}
      <p class="sent" role="status">{t().sent}</p>
    {:else}
      <textarea bind:this={box} bind:value={message} maxlength={MESSAGE_MAX} rows="6" disabled={sending} aria-label={t().yourMessage}></textarea>
      <p>{t().feedbackLead}</p>
      <ul>
        {#each t().feedbackAttached as item}<li>{item}</li>{/each}
      </ul>
      <p class="never">{t().feedbackNever}</p>
      {#if error}<p class="error" role="alert">{error}</p>{/if}
      <div class="buttons">
        <button class="quiet" onclick={onclose} disabled={sending}>{t().cancel}</button>
        <button onclick={send} disabled={!canSend(message, sending)}>{sending ? t().sending : t().send}</button>
      </div>
    {/if}
  </div>
</div>

<style>
  .scrim {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
    background: rgba(8, 9, 11, 0.88);
    overflow-y: auto;
  }
  .card {
    box-sizing: border-box;
    width: 100%;
    max-width: 480px;
    margin: auto;
    background: var(--panel);
    border: 1px solid var(--line);
    border-left: 4px solid var(--me);
    padding: 16px 20px 18px;
    outline: none;
  }
  h2 {
    margin: 0 0 10px;
    font: italic 700 18px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--me);
  }
  textarea {
    box-sizing: border-box;
    width: 100%;
    margin: 0 0 10px;
    padding: 8px 10px;
    resize: vertical;
    background: var(--ink);
    color: var(--txt);
    border: 1px solid var(--line);
    font: 400 13px/1.5 var(--font);
  }
  textarea:focus {
    outline: none;
    border-color: var(--me);
  }
  p,
  li {
    margin: 0 0 6px;
    font: 400 13px/1.5 var(--font);
    color: var(--txt);
  }
  ul {
    margin: 0 0 8px;
    padding-left: 18px;
  }
  li {
    margin: 0;
    color: var(--dim);
  }
  .never {
    color: var(--dim);
  }
  .error {
    color: var(--them);
  }
  .sent {
    margin: 6px 0 2px;
    font: italic 700 14px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--me);
  }
  .buttons {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 14px;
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
  button.quiet {
    border-color: var(--line);
    color: var(--dim);
  }
  button:hover:not(:disabled) {
    background: var(--me);
    color: var(--ink);
  }
  button.quiet:hover:not(:disabled) {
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
