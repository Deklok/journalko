<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { installButton } from '../lib/update';
  let {
    version,
    notes,
    installing,
    oninstall,
    ondismiss,
  }: { version: string; notes: string | null; installing: boolean; oninstall: () => void; ondismiss: () => void } = $props();

  const button = $derived(installButton(installing, t()));
</script>

<div class="strip" role="status">
  <span class="ready">{t().updateReady(version)}</span>
  {#if notes}<span class="notes">{notes}</span>{/if}
  <button class="install" onclick={oninstall} disabled={button.disabled}>{button.label}</button>
  <button class="close" onclick={ondismiss} aria-label={t().later} title={t().later}>×</button>
</div>

<style>
  .strip {
    flex: none;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 4px 16px;
    min-height: 32px;
    box-sizing: border-box;
    border-top: 1px solid var(--line);
    border-bottom: 1px solid var(--line);
    font: 400 13px/1.4 var(--font);
  }
  span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ready {
    flex: none;
    color: var(--me);
  }
  .notes {
    color: var(--dim);
  }
  button {
    all: unset;
    cursor: pointer;
    white-space: nowrap;
  }
  .install {
    box-sizing: border-box;
    padding: 3px 14px;
    border: 1px solid var(--line);
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .install:hover:not(:disabled) {
    background: var(--line);
    color: var(--txt);
  }
  .install:disabled {
    cursor: default;
    color: var(--faint);
  }
  .close {
    margin-left: auto;
    padding: 0 4px;
    color: var(--dim);
    font-size: 16px;
    line-height: 1;
  }
  .close:hover {
    color: var(--txt);
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 2px;
  }
</style>
