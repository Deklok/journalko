<script lang="ts">
  import type { Snippet } from 'svelte';
  import { phone } from '../lib/phone.svelte';
  import type { SetDetail } from '../lib/types';
  import Board from './Board.svelte';
  import PhoneBoard from './PhoneBoard.svelte';
  import SetLine from './SetLine.svelte';
  import VersusHeader from './VersusHeader.svelte';

  let {
    set,
    scope,
    onscope,
    onrival,
    hidden = '',
    under,
  }: {
    set: Pick<SetDetail, 'tiles' | 'boards' | 'notes'>;
    scope: number;
    onscope: (scope: number) => void;
    onrival?: (id: string) => void;
    // Said in place of the numbers a board leaves out.
    hidden?: string;
    // Right under the score.
    under?: Snippet;
  } = $props();

  let tiles = $derived(set.tiles);
  let board = $derived(set.boards[scope] ?? null);
  let note = $derived(set.notes[scope] ?? null);
  // Scope 0 borrows the faces of the last game; scope n those of game n.
  let tile = $derived(scope === 0 ? tiles[tiles.length - 1] : tiles[scope - 1]);
  let fallback = $derived({ myFaces: tile?.myFaces ?? [], theirFaces: tile?.theirFaces ?? [] });
</script>

<VersusHeader {board} {fallback} {scope} {onrival} />
{@render under?.()}
<SetLine {tiles} {scope} {onscope} />
{#if board && phone.current}
  <PhoneBoard {board} {hidden} />
{:else if board}
  <Board {board} {hidden} />
{:else if note}
  <p>{note}</p>
{/if}

<style>
  p {
    color: var(--dim);
    text-align: center;
    margin: 32px 0;
  }
</style>
