<script lang="ts">
  import { pictureOf } from '../lib/tourneys';

  // A tournament's picture, from start.gg. A trophy stands in where there is none, or it doesn't load.
  let { src, px }: { src: string | null; px: number } = $props();

  let bad = $state<{ src: string | null; times: number }>({ src: null, times: 0 });
  let times = $derived(bad.src === src ? bad.times : 0);
  let picture = $derived(pictureOf(src, times));
</script>

<span class="icon" style:--px="{px}px" aria-hidden="true">
  {#if picture}<img src={picture} alt="" loading="lazy" referrerpolicy="no-referrer" onerror={() => (bad = { src, times: times + 1 })} />
  {:else}<svg viewBox="0 0 16 16"
    ><path
      d="M4 1h8v2h3v2c0 2-1.500 3.600-3.400 3.900A4 4 0 0 1 9 11v2h3v2H4v-2h3v-2a4 4 0 0 1-2.600-2.100C2.500 8.600 1 7 1 5V3h3zm0 4H2.800c.1.900.6 1.600 1.200 1.900zm8 0v1.900c.6-.3 1.100-1 1.200-1.900z"
    /></svg
  >{/if}
</span>

<style>
  .icon {
    display: grid;
    place-items: center;
    flex: none;
    width: var(--px);
    height: var(--px);
    overflow: hidden;
    background: rgba(255, 200, 61, 0.16);
    clip-path: polygon(0 0, 100% 0, 100% 82%, 82% 100%, 0 100%);
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  svg {
    width: 55%;
    height: 55%;
    fill: var(--gold);
  }
</style>
