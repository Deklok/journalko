<script lang="ts">
  import type { Board, Face as FaceT, HeaderPlayer } from '../lib/types';
  import Face from './Face.svelte';
  import Fuse from './Fuse.svelte';
  import Mode from './Mode.svelte';
  import RivalName from './RivalName.svelte';

  let {
    board,
    fallback,
    scope,
    label = true,
    onrival,
  }: {
    board: Board | null;
    fallback: { myFaces: FaceT[]; theirFaces: FaceT[] };
    scope: number;
    // False on Home's live set: there is no board to switch, so no "WHOLE SET".
    label?: boolean;
    // Given: the opposing names with an id are links to that rival's page.
    onrival?: (id: string) => void;
  } = $props();

  // Without a board there are no names: just the faces of that tile.
  let me: HeaderPlayer[] = $derived(
    board ? board.me : [{ name: '', id: null, fuse: null, faces: fallback.myFaces }],
  );
  let them: HeaderPlayer[] = $derived(
    board ? board.them : [{ name: '', id: null, fuse: null, faces: fallback.theirFaces }],
  );
  let shown = $derived(scope === 0 ? 'WHOLE SET' : `GAME ${scope}`);
  // The meta reads "<lobby> · …": the lobby part picks the icon.
  let lobby = $derived(board ? board.meta.split(' · ')[0] : null);
</script>

<div class="vh">
  <div class="tm l">
    {#each me as p}
      <div class="pl">
        <div class="faces">{#each p.faces as face}<Face {face} size="lg" side="me" />{/each}</div>
        {#if p.name}<div class="who">
            <div class="nm">{p.name}</div>
            {#if p.fuse}<Fuse name={p.fuse} />{/if}
          </div>{/if}
      </div>
    {/each}
  </div>
  <div class="mid">
    {#if label}<span class="scope">{shown}</span>{/if}
    <div class="big">
      {#if board}<b class="m">{board.score[0]}</b><b class="c">:</b><b class="t">{board.score[1]}</b
        >{:else}<b class="c">–</b>{/if}
    </div>
    {#if board}<div class="meta"><Mode text={board.meta} kind={lobby} /></div>{/if}
  </div>
  <div class="tm r2">
    {#each them as p}
      <div class="pl">
        <div class="faces">{#each p.faces as face}<Face {face} size="lg" side="them" />{/each}</div>
        {#if p.name}<div class="who">
            <div class="nm"><RivalName name={p.name} id={p.id} {onrival} /></div>
            {#if p.fuse}<Fuse name={p.fuse} />{/if}
          </div>{/if}
      </div>
    {/each}
  </div>
</div>

<style>
  .vh {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto minmax(0, 1fr);
    align-items: center;
    gap: 12px;
    padding: 12px 16px;
    background: linear-gradient(
      100deg,
      rgba(205, 245, 100, 0.2),
      rgba(205, 245, 100, 0.03) 38%,
      rgba(255, 70, 85, 0.03) 62%,
      rgba(255, 70, 85, 0.2)
    );
    border-top: 2px solid;
    border-image: linear-gradient(90deg, var(--me), transparent 40%, transparent 60%, var(--them)) 1;
  }
  .tm {
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .tm.r2 {
    align-items: flex-end;
  }
  .pl {
    min-width: 0;
    max-width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .tm.r2 .pl {
    flex-direction: row-reverse;
    text-align: right;
  }
  .faces {
    flex-shrink: 0;
    display: flex;
    gap: 6px;
  }
  .who {
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
  }
  .tm.r2 .who {
    align-items: flex-end;
  }
  .tm.r2 .who :global(.fuse) {
    flex-direction: row-reverse;
  }
  .nm {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    padding-right: 0.15em;
    font: italic 700 22px/1.3 var(--disp);
    font-stretch: 75%;
    text-transform: uppercase;
  }
  .tm.l .nm {
    color: var(--me);
  }
  .tm.r2 .nm {
    color: var(--them);
  }
  .mid {
    text-align: center;
    padding: 0 26px;
  }
  .scope {
    display: inline-block;
    margin-bottom: 4px;
    padding: 2px 10px;
    transform: skewX(-10deg);
    background: var(--lime);
    color: var(--ink);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.16em;
    white-space: nowrap;
  }
  .big {
    display: flex;
    justify-content: center;
    align-items: baseline;
  }
  .big b {
    font: italic 700 46px/1 var(--disp);
    font-stretch: 75%;
    font-variant-numeric: tabular-nums;
  }
  .big .m {
    color: var(--me);
  }
  .big .t {
    color: var(--them);
  }
  .big .c {
    color: var(--dim);
    margin: 0 8px;
    font-size: 30px;
  }
  .meta {
    margin-top: 4px;
    display: flex;
    justify-content: center;
  }
  @media (max-width: 640px) {
    .vh {
      grid-template-columns: minmax(0, 1fr);
      gap: 10px;
    }
  }
</style>
