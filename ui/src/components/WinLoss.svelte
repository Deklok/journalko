<script lang="ts">
  import type { WonLost } from '../lib/types';

  // A record with wins and losses in their own colours: `11-9` as lime 11, red 9. A zero stays dim.
  // Takes the halves apart, or a `W-L` text (the counts never hold a dash).
  let { value }: { value: WonLost | string } = $props();
  let parts = $derived.by(() => {
    if (typeof value !== 'string') return value;
    const [won, lost] = value.split('-');
    return { won, lost };
  });
</script>

<span class="wl"><span class="w" class:zero={parts.won === '0'}>{parts.won}</span>-<span class="l" class:zero={parts.lost === '0'}>{parts.lost}</span></span>

<style>
  .w {
    color: var(--me);
  }
  .l {
    color: var(--them);
  }
  .zero {
    color: var(--dim);
  }
</style>
