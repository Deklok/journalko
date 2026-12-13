<script lang="ts">
  import type { Snippet } from 'svelte';
  let { title, tone = 'lime', children }: { title: string; tone?: 'lime' | 'quiet' | 'danger'; children: Snippet } = $props();
</script>

<section class="box {tone}">
  <h3>{title}</h3>
  {@render children()}
</section>

<style>
  .box {
    padding: 14px 16px;
    border-left: 3px solid var(--lime);
    background: var(--panel);
  }
  .quiet {
    border-color: var(--line);
  }
  .danger {
    border-color: var(--them);
  }
  h3 {
    margin: 2px 0;
    font: italic 700 24px/1.1 var(--disp);
    text-transform: uppercase;
  }
  .box :global(p) {
    margin: 5px 0 12px;
    font-size: 14px;
    line-height: 1.5;
    color: #d5d9e1;
  }
  .box :global(p:last-child) {
    margin-bottom: 0;
  }
</style>
