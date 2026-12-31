<script lang="ts">
  import type { Snippet } from 'svelte';
  import { matchUpAt, scopeIn } from '../lib/matchUps';
  import { phone } from '../lib/phone.svelte';
  import type { SetDetail } from '../lib/types';
  import Board from './Board.svelte';
  import LongSet from './LongSet.svelte';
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
    set: Pick<SetDetail, 'tiles' | 'boards' | 'notes' | 'matchUps'>;
    scope: number;
    onscope: (scope: number) => void;
    onrival?: (id: string) => void;
    // Said in place of the numbers a board leaves out.
    hidden?: string;
    // Right under the score.
    under?: Snippet;
  } = $props();

  let tiles = $derived(set.tiles);
  let shown = $derived(scopeIn(set, scope));
  let matchUp = $derived(matchUpAt(set, shown));
  let board = $derived(matchUp?.board ?? set.boards[shown] ?? null);
  let note = $derived(set.notes[shown] ?? null);
  // Scope n borrows the faces of game n; the whole set and a match-up those of the last game.
  let tile = $derived(shown > 0 ? tiles[shown - 1] : tiles[tiles.length - 1]);
  let fallback = $derived({ myFaces: tile?.myFaces ?? [], theirFaces: tile?.theirFaces ?? [] });
</script>

<VersusHeader {board} {fallback} games={matchUp ?? (shown > 0 ? { from: shown, to: shown } : undefined)} {onrival} />
{@render under?.()}
{#if set.matchUps?.length}
  <LongSet {tiles} notes={set.notes} matchUps={set.matchUps} scope={shown} {onscope} />
{:else}
  <SetLine {tiles} scope={shown} {onscope} />
{/if}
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
