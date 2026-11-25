<script lang="ts">
  import { modeKind } from '../lib/mode';

  // `text` is what shows; `kind` is the lobby name that picks the icon (defaults to the text).
  let { text, kind = text }: { text: string; kind?: string | null } = $props();

  let k = $derived(modeKind(kind));
</script>

<span class="mode" class:pv={k === 'private'} class:cs={k === 'casual'}>
  {#if k === 'private'}
    <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"
      ><path d="M4 7V5a4 4 0 018 0v2h1v8H3V7zm2 0h4V5a2 2 0 00-4 0z" /></svg
    >
  {:else if k === 'casual'}
    <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"
      ><path
        d="M2 2h3l5 5-2 2-6-5zM14 2h-3l-1.500 1.500 2 2L14 4zM3 11l2-2 2 2-2 2 1 1-1 1-4-4 1-1zM13 11l-2-2-2 2 2 2-1 1 1 1 4-4-1-1z"
      /></svg
    >
  {/if}<span class="txt">{text}</span>
</span>

<style>
  .mode {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    color: var(--dim);
    font: italic 700 11px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.1em;
    text-transform: uppercase;
  }
  .mode.pv {
    color: var(--private);
  }
  .mode.cs {
    color: var(--casual);
  }
  svg {
    width: 16px;
    height: 16px;
    flex: none;
  }
  .txt {
    min-width: 0;
    padding-right: 0.15em;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
