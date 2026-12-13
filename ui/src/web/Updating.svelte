<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
</script>

<p>{t().web.updatingTitle}</p>
<p class="dim">{t().web.updatingText}</p>

<style>
  p {
    margin: 26px 10px 4px;
    font-size: 16px;
    text-align: center;
  }
  .dim {
    margin-top: 4px;
    font-size: 14px;
    color: var(--dim);
  }
</style>
