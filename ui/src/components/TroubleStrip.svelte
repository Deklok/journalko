<script lang="ts">
  import { OPEN, STRIP_CLOSE, stripText } from '../lib/feedback';
  let { reason, onreport, ondismiss }: { reason: string; onreport: () => void; ondismiss: () => void } = $props();
</script>

<div class="strip" role="status">
  <span>{stripText(reason)}</span>
  <button class="report" onclick={onreport}>{OPEN}</button>
  <button class="close" onclick={ondismiss} aria-label={STRIP_CLOSE}>×</button>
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
    color: var(--them);
    font: 400 13px/1.4 var(--font);
  }
  span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  button {
    all: unset;
    cursor: pointer;
    white-space: nowrap;
  }
  .report {
    box-sizing: border-box;
    padding: 3px 14px;
    border: 1px solid var(--line);
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }
  .report:hover {
    background: var(--line);
    color: var(--txt);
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
