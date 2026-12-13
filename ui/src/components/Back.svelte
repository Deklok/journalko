<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  let { onclick }: { onclick: () => void } = $props();
</script>

<button class="back" {onclick}><span>{t().back}</span></button>

<style>
  .back {
    display: inline-block;
    margin-bottom: 10px;
    background: none;
    border: 0;
    padding: 2px 0;
    color: var(--dim);
    font: italic 700 12px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    cursor: pointer;
  }
  .back:hover,
  .back:focus-visible {
    color: var(--txt);
  }
  .back:focus-visible {
    outline: 1px solid var(--dim);
    outline-offset: 2px;
  }
  :global(html.phone) .back {
    justify-self: start;
    margin-bottom: 4px;
    padding: 8px 12px 8px 0;
    color: var(--lime);
    font-size: 16px;
    letter-spacing: 0.04em;
  }
</style>
