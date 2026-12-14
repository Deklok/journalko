<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { tooltip } from '../lib/tooltip.svelte';
  // One line over a screen. `onclose`: it can also be put away without its button.
  let { text, button, onbutton, onclose }: { text: string; button: string; onbutton: () => void; onclose?: () => void } = $props();
</script>

<div class="notice" role="status">
  <span class="text">{text}</span>
  <span class="buttons">
    <button class="main" onclick={onbutton}>{button}</button>
    {#if onclose}<button class="close" aria-label={t().close} use:tooltip={t().close} onclick={onclose}>×</button>{/if}
  </span>
</div>

<style>
  .notice {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 12px;
    background: linear-gradient(90deg, rgba(205, 245, 100, 0.12), var(--panel) 40%);
    border-left: 4px solid var(--me);
    clip-path: polygon(0 0, 100% 0, calc(100% - 10px) 100%, 0 100%);
    padding: 6px 22px 6px 12px;
    margin-bottom: 10px;
    font: 600 13px var(--disp);
    letter-spacing: 0.02em;
    color: var(--me);
    line-height: 1.35;
  }
  .text {
    flex: 1 1 260px;
  }
  .buttons {
    display: flex;
    align-items: center;
    gap: 12px;
    white-space: nowrap;
  }
  button {
    all: unset;
    cursor: pointer;
    font: italic 700 12px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 2px;
  }
  .main {
    padding: 3px 10px;
    border: 1px solid var(--me);
    color: var(--me);
  }
  .main:hover {
    background: var(--me);
    color: var(--ink);
  }
  .close {
    padding: 0 4px;
    font: 400 18px var(--font);
    line-height: 1;
    color: var(--dim);
  }
  .close:hover {
    color: var(--txt);
  }
</style>
