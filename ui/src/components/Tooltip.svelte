<script lang="ts">
  import { placeTip } from '../lib/tip';
  import { hideTip, tip } from '../lib/tooltip.svelte';

  // The one tooltip box of the app. It is measured first (drawn off screen for one frame), then placed.
  let w = $state(0);
  let h = $state(0);
  let vw = $state(window.innerWidth);
  let vh = $state(window.innerHeight);
  let pos = $derived(tip.anchor && w > 0 ? placeTip(tip.anchor, { w, h }, { w: vw, h: vh }) : null);
</script>

<!-- Anything that moves the page under the pointer puts the box away. -->
<svelte:window bind:innerWidth={vw} bind:innerHeight={vh} onscrollcapture={() => hideTip()} onblur={() => hideTip()} />

{#if tip.text}
  <div
    class="tip"
    class:below={pos?.below}
    aria-hidden="true"
    bind:offsetWidth={w}
    bind:offsetHeight={h}
    style:left="{pos ? pos.x : -9999}px"
    style:top="{pos ? pos.y : -9999}px"
  >
    {tip.text}
  </div>
{/if}

<style>
  .tip {
    position: fixed;
    z-index: 1000;
    pointer-events: none;
    max-width: 320px;
    padding: 4px 11px 5px 9px;
    background: #1d2129;
    border: 1px solid #3a404c;
    border-left: 3px solid var(--lime);
    color: var(--txt);
    font: 600 12px var(--font);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    clip-path: polygon(0 0, 100% 0, 100% calc(100% - 6px), calc(100% - 6px) 100%, 0 100%);
    animation: tip-in 90ms ease-out;
  }
  @keyframes tip-in {
    from {
      opacity: 0;
      transform: translateY(3px);
    }
  }
  .tip.below {
    animation-name: tip-in-below;
  }
  @keyframes tip-in-below {
    from {
      opacity: 0;
      transform: translateY(-3px);
    }
  }
</style>
