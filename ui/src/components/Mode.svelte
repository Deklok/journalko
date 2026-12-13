<script lang="ts">
  import type { LobbyKind } from '../lib/types';

  // `text` is what shows; `kind` is the lobby that picks the icon, never read from the words. `kept` follows the text and
  // is whole when the text is cut.
  let { text, kind, kept = '' }: { text: string; kind: LobbyKind | null; kept?: string } = $props();
</script>

<span class="mode" class:pv={kind === 'private'} class:cs={kind === 'casual'} class:tn={kind === 'tournament'}>
  {#if kind === 'private'}
    <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"
      ><path d="M4 7V5a4 4 0 018 0v2h1v8H3V7zm2 0h4V5a2 2 0 00-4 0z" /></svg
    >
  {:else if kind === 'casual'}
    <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"
      ><path
        d="M2 2h3l5 5-2 2-6-5zM14 2h-3l-1.500 1.500 2 2L14 4zM3 11l2-2 2 2-2 2 1 1-1 1-4-4 1-1zM13 11l-2-2-2 2 2 2-1 1 1 1 4-4-1-1z"
      /></svg
    >
  {:else if kind === 'tournament'}
    <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"
      ><path
        d="M4 1h8v2h3v2c0 2-1.500 3.600-3.400 3.900A4 4 0 0 1 9 11v2h3v2H4v-2h3v-2a4 4 0 0 1-2.600-2.100C2.500 8.600 1 7 1 5V3h3zm0 4H2.800c.1.900.6 1.600 1.200 1.900zm8 0v1.900c.6-.3 1.100-1 1.200-1.900z"
      /></svg
    >
  {/if}{#if text}<span class="txt">{text}</span>{/if}{#if kept}<span class="kept">{kept}</span>{/if}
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
  .mode.tn {
    color: var(--gold);
  }
  .kept {
    flex: none;
    white-space: nowrap;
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
