<script lang="ts">
  import { tooltip } from '../lib/tooltip.svelte';
  import type { Face } from '../lib/types';

  let {
    face,
    size,
    side,
  }: { face: Face; size: 'xs' | 'sm' | 'md' | 'ml' | 'lg' | 'xl' | 'xxl'; side?: 'me' | 'them' } = $props();

  const PX = { xs: 26, sm: 34, md: 42, ml: 52, lg: 64, xl: 92, xxl: 132 };
  const CUT = { xs: 4, sm: 6, md: 7, ml: 8, lg: 10, xl: 13, xxl: 16 };
  let failed = $state(false);
  $effect(() => {
    face.slug;
    failed = false;
  });
</script>

<span
  class="face"
  class:me={side === 'me'}
  class:them={side === 'them'}
  style:--px="{PX[size]}px"
  style:--cut="{CUT[size]}px"
>
  {#if failed}
    <span
      class="fallback"
      use:tooltip={face.name}
      role="img"
      aria-label={face.name}>{face.name.charAt(0)}</span
    >
  {:else}
    <img src="{import.meta.env.BASE_URL}faces/{face.slug}.png" alt={face.name} use:tooltip={face.name} onerror={() => (failed = true)} />
  {/if}
</span>

<style>
  .face {
    display: block;
    flex: none;
    width: var(--px);
    height: var(--px);
    box-sizing: border-box;
    overflow: hidden;
    background: linear-gradient(160deg, #2a2f3a, #171a21);
    border-bottom: 2px solid var(--line);
    clip-path: polygon(0 0, 100% 0, 100% 100%, var(--cut) 100%, 0 calc(100% - var(--cut)));
  }
  .face.me {
    border-bottom-color: var(--me);
    background: linear-gradient(160deg, #3d4a1c, #1b2110);
  }
  .face.them {
    border-bottom-color: var(--them);
    background: linear-gradient(160deg, #4a1c24, #211013);
  }
  img {
    display: block;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .fallback {
    display: flex;
    width: 100%;
    height: 100%;
    align-items: center;
    justify-content: center;
    color: var(--dim);
    font-family: var(--disp);
    font-size: calc(var(--px) / 2);
    font-weight: 700;
  }
</style>
