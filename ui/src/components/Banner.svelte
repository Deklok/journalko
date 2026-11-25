<script lang="ts">
  let { text }: { text: string } = $props();
</script>

<div class="banner" role="status">{text}</div>

<style>
  .banner {
    background: linear-gradient(90deg, rgba(255, 200, 61, 0.13), var(--panel) 40%);
    border-left: 4px solid var(--gold);
    clip-path: polygon(0 0, 100% 0, calc(100% - 10px) 100%, 0 100%);
    padding: 8px 22px 8px 12px;
    margin-bottom: 10px;
    font: 600 13px var(--disp);
    letter-spacing: 0.02em;
    color: var(--gold);
    line-height: 1.35;
  }
</style>
