<script lang="ts">
  import { tooltip } from '../lib/tooltip.svelte';
  import { fuseArt, fuseLabel } from '../lib/fuse';

  let { name }: { name: string } = $props();

  let art = $derived(fuseArt(name));
  let label = $derived(fuseLabel(name));
  let failed = $state(false);
  $effect(() => {
    name;
    failed = false;
  });
</script>

{#if art && !failed}
  <span class="fuse known" style:--fc={art.colour}
    ><img src="{import.meta.env.BASE_URL}fuses/{art.slug}.png" alt="" use:tooltip={label} onerror={() => (failed = true)} />{label}</span
  >
{:else}
  <span class="fuse">{label}</span>
{/if}

<style>
  .fuse {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-top: 5px;
    color: var(--dim);
    font: italic 700 var(--fuse, 10px) var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .fuse.known {
    color: var(--fc);
  }
  img {
    width: 28px;
    height: 28px;
    display: block;
    flex: none;
  }
</style>
