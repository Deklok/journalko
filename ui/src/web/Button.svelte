<script lang="ts">
  import type { Snippet } from 'svelte';
  let {
    kind = 'main',
    href,
    onclick,
    disabled = false,
    children,
  }: { kind?: 'main' | 'ghost' | 'red' | 'gold'; href?: string; onclick?: () => void; disabled?: boolean; children: Snippet } = $props();
</script>

{#if href}
  <a class="btn {kind}" {href}><span>{@render children()}</span></a>
{:else}
  <button class="btn {kind}" {onclick} {disabled}><span>{@render children()}</span></button>
{/if}

<style>
  .btn {
    all: unset;
    display: inline-block;
    cursor: pointer;
    margin: 2px 6px 2px 4px;
    padding: 10px 18px;
    border: 1px solid var(--lime);
    background: var(--lime);
    color: var(--ink);
    font: italic 700 17px var(--disp);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    transform: skewX(-8deg);
  }
  span {
    display: block;
    transform: skewX(8deg);
  }
  .ghost {
    border-color: #444b58;
    background: none;
    color: var(--txt);
  }
  .red {
    border-color: var(--them);
    background: var(--them);
    color: #17040a;
  }
  .gold {
    flex: none;
    padding: 6px 12px;
    border-color: var(--gold);
    background: var(--gold);
    font-size: 14px;
  }
  .btn:disabled {
    opacity: 0.5;
    cursor: default;
  }
  .btn:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 3px;
  }
</style>
