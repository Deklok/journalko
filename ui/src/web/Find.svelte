<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import Face from '../components/Face.svelte';
  import { t } from '../lib/i18n/lang.svelte';
  import { latest } from '../lib/latest';
  import type { Face as FaceT } from '../lib/types';
  import { SUGGESTED } from './place';
  import RiotId from './RiotId.svelte';
  import { ask } from './session.svelte';

  type Hit = { riotId: string; faces: FaceT[] };

  // `hits`: what a search found, for `text` as it was then.
  let {
    text = $bindable(''),
    found: start = null,
    onopen,
  }: { text?: string; found?: { text: string; hits: Hit[] } | null; onopen: (riotId: string) => void } = $props();

  const LEAST = 3;
  const PAUSE_MS = 300;

  let w = $derived(t().web);
  let typed = $derived(text.trim());
  // svelte-ignore state_referenced_locally
  let found = $state(start);
  let input: HTMLInputElement | undefined = $state();
  const searches = latest();

  async function search() {
    const wanted = searches.start();
    const asked = typed;
    try {
      const { players } = await ask<{ players: Hit[] }>('find', { text: asked });
      if (wanted()) found = { text: asked, hits: players };
    } catch {
      // The page's own strip says why; the next letter asks again.
    }
  }

  $effect(() => {
    if (typed.length < LEAST) {
      searches.start();
      found = null;
      return;
    }
    const timer = setTimeout(search, PAUSE_MS);
    return () => clearTimeout(timer);
  });

  onMount(() => input?.focus());
  onDestroy(searches.stop);
</script>

<section>
  <h2>{w.findTitle}</h2>
  <input bind:this={input} bind:value={text} enterkeyhint="search" maxlength="60" autocapitalize="off" autocomplete="off" spellcheck="false" placeholder={w.findHow} aria-label={w.findTitle} />
  {#if SUGGESTED.length}<p class="try">{#each SUGGESTED as name (name)}<button onclick={() => (text = name)}>{name}</button>{/each}</p>{/if}
  {#if found === null}
    <p>{w.findWho}</p>
  {:else}
    {#each found.hits as hit (hit.riotId)}
      <button onclick={() => onopen(hit.riotId)}>
        <span class="faces">{#each hit.faces as face, i (i)}<Face {face} size="md" side="them" />{/each}</span>
        <b><RiotId riotId={hit.riotId} /></b>
      </button>
    {:else}
      <p class="none">{w.findNobody(found.text)}</p>
      <p class="none dim">{w.findNobodyWhy}</p>
    {/each}
  {/if}
</section>

<style>
  section {
    max-width: 640px;
    margin: 0 auto;
    padding: 12px 16px 28px;
    box-sizing: border-box;
  }
  h2 {
    margin: 0;
    padding: 4px 2px 10px;
    font: italic 700 32px/1.1 var(--disp);
    text-transform: uppercase;
  }
  input {
    all: unset;
    box-sizing: border-box;
    width: 100%;
    margin-bottom: 8px;
    padding: 10px 12px;
    border: 1px solid var(--line);
    background: var(--panel);
    font-size: 16px;
  }
  input::placeholder {
    color: var(--dim);
  }
  input:focus {
    border-color: var(--lime);
  }
  p {
    margin: 4px 2px;
    color: var(--dim);
    font-size: 14px;
  }
  p.none {
    margin: 26px 10px 0;
    color: var(--txt);
    font-size: 16px;
    text-align: center;
    overflow-wrap: anywhere;
  }
  p.none.dim {
    margin-top: 4px;
    color: var(--dim);
    font-size: 14px;
  }
  button {
    all: unset;
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    margin: 6px 0;
    padding: 8px 12px;
    border-left: 3px solid var(--lime);
    background: var(--panel);
    box-sizing: border-box;
    cursor: pointer;
  }
  button:hover {
    background: var(--panel2);
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
  }
  .try {
    display: flex;
    gap: 8px;
  }
  .try button {
    width: auto;
    margin: 0;
    padding: 4px 10px;
    border-left-width: 2px;
    font-size: 14px;
  }
  .faces {
    display: flex;
    gap: 4px;
  }
  b {
    min-width: 0;
    font: italic 700 20px/1.1 var(--disp);
    overflow-wrap: anywhere;
  }
</style>
