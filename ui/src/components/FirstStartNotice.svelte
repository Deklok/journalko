<script lang="ts">
  import { onMount } from 'svelte';
  import { BUTTON, PARAGRAPHS, TITLE } from '../lib/firstStart';
  let { ondismiss }: { ondismiss: () => void } = $props();
  let button: HTMLButtonElement | undefined = $state();
  onMount(() => button?.focus());
</script>

<div class="scrim">
  <div class="card" role="dialog" aria-modal="true" aria-labelledby="first-start-title">
    <h2 id="first-start-title">{TITLE}</h2>
    {#each PARAGRAPHS as text}
      <p>{text}</p>
    {/each}
    <button bind:this={button} onclick={ondismiss}>{BUTTON}</button>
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
  }
  h2 {
    margin: 0 0 10px;
    font: italic 700 18px var(--disp);
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--me);
  }
  p {
    margin: 0 0 10px;
    font: 400 13px/1.5 var(--font);
    color: var(--txt);
  }
  button {
    all: unset;
    box-sizing: border-box;
    display: block;
    margin: 14px 0 0 auto;
    padding: 5px 18px;
    border: 1px solid var(--me);
    color: var(--me);
    cursor: pointer;
    white-space: nowrap;
    font: italic 700 12px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  button:hover {
    background: var(--me);
    color: var(--ink);
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 2px;
  }
</style>
