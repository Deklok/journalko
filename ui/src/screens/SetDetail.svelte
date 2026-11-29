<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { onMount } from 'svelte';
  import { setDetail, onJournalChanged } from '../lib/api';
  import type { SetDetail as Detail } from '../lib/types';
  import { latest } from '../lib/latest';
  import VersusHeader from '../components/VersusHeader.svelte';
  import SetLine from '../components/SetLine.svelte';
  import Board from '../components/Board.svelte';

  let {
    seriesId,
    scope,
    onscope,
    onback,
    ongone,
    onrival,
    showBack = true,
  }: {
    seriesId: string;
    scope: number;
    onscope: (scope: number, tiles: number) => void;
    onback: () => void;
    ongone: () => void;
    onrival: (id: string) => void;
    // False beside the list (wide window): there is nothing to go back to.
    showBack?: boolean;
  } = $props();

  let detail = $state<Detail | null>(null);
  let failed = $state(false);

  let tiles = $derived(detail?.tiles ?? []);
  let board = $derived(detail?.boards[scope] ?? null);
  let note = $derived(detail?.notes[scope] ?? null);
  // Scope 0 borrows the faces of the last game; scope n those of game n.
  let tile = $derived(scope === 0 ? tiles[tiles.length - 1] : tiles[scope - 1]);
  let fallback = $derived({ myFaces: tile?.myFaces ?? [], theirFaces: tile?.theirFaces ?? [] });

  const asks = latest();

  async function load() {
    const wanted = asks.start();
    try {
      const d = await setDetail(seriesId);
      if (!wanted()) return;
      if (d === null) {
        ongone();
        return;
      }
      detail = d;
      failed = false;
      // Tells the app how many tiles there are, so Left and Right know where to stop.
      onscope(scope, d.tiles.length);
    } catch {
      if (wanted() && !detail) failed = true;
    }
  }

  onMount(() => {
    window.scrollTo(0, 0);
    load();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const off = onJournalChanged(() => {
      clearTimeout(timer);
      timer = setTimeout(load, 250);
    });
    return () => {
      asks.stop();
      clearTimeout(timer);
      off();
    };
  });
</script>

<section>
  {#if showBack}<button class="back" onclick={onback}><span>{t().back}</span></button>{/if}
  {#if failed}
    <div class="note">
      <p>{t().setUnreadable}</p>
      <button class="retry" onclick={load}><span>{t().tryAgain}</span></button>
    </div>
  {:else if detail}
    <VersusHeader {board} {fallback} {scope} {onrival} />
    <SetLine {tiles} {scope} onscope={(n) => onscope(n, tiles.length)} />
    {#if board}
      <Board {board} />
    {:else if note}
      <p class="note">{note}</p>
    {/if}
  {/if}
</section>

<style>
  section {
    max-width: 1060px;
    margin: 0 auto;
    padding: 18px 16px 30px;
    box-sizing: border-box;
  }
  .back,
  .retry {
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
  .retry:hover,
  .back:focus-visible,
  .retry:focus-visible {
    color: var(--txt);
  }
  .back:focus-visible,
  .retry:focus-visible {
    outline: 1px solid var(--dim);
    outline-offset: 2px;
  }
  .back {
    display: inline-block;
    margin-bottom: 10px;
  }
  .retry {
    background: var(--panel2);
    border: 1px solid var(--line);
    padding: 6px 14px;
    color: var(--txt);
  }
  .note {
    color: var(--dim);
    text-align: center;
    margin: 32px 0;
  }
</style>
