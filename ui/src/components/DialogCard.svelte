<script lang="ts">
  import type { Snippet } from 'svelte';
  let { labelledby, onkeydown, children }: { labelledby: string; onkeydown?: (ev: KeyboardEvent) => void; children: Snippet } = $props();

  // The window's own keys (Escape = back in History) must not also act on the screen behind the dialog.
  function keydown(ev: KeyboardEvent) {
    if (ev.key === 'Escape') ev.stopPropagation();
    onkeydown?.(ev);
  }
</script>

<div class="scrim">
  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <div class="card" role="dialog" aria-modal="true" aria-labelledby={labelledby} tabindex="-1" onkeydown={keydown}>
    {@render children()}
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
</style>
