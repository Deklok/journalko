<script lang="ts">
  let { riotId }: { riotId: string } = $props();
  let parts = $derived(riotId.split('#'));
</script>

{parts[0]}<small>#{parts[1]}</small>

<style>
  small {
    margin-left: 0.1em;
    color: var(--dim);
    font: inherit;
    font-size: 0.63em;
  }
</style>
