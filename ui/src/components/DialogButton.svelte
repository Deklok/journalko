<script lang="ts">
  import type { Snippet } from 'svelte';
  let {
    quiet = false,
    disabled = false,
    onclick,
    el = $bindable(),
    children,
  }: { quiet?: boolean; disabled?: boolean; onclick?: () => void; el?: HTMLButtonElement; children: Snippet } = $props();
</script>

<button class:quiet bind:this={el} {disabled} {onclick}>{@render children()}</button>

<style>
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
  button:hover:not(:disabled) {
    background: var(--me);
    color: var(--ink);
  }
  button.quiet {
    border-color: var(--line);
    color: var(--dim);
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
