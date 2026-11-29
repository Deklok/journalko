<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { lastPlayed } from '../lib/account';
  import type { ShellView } from '../lib/types';
  import { sinceLabel } from '../lib/when';

  // Shown in the top bar in place of the plain name when the journal holds two or more accounts.
  let { shell, onpick }: { shell: ShellView; onpick: (id: string) => void } = $props();

  let open = $state(false);
  // The row the arrow keys are on while the list is open.
  let active = $state(0);
  let now = $state(Date.now());
  let root: HTMLElement | undefined = $state();

  let current = $derived(shell.accounts.find((a) => a.id === shell.account) ?? shell.accounts[0]);

  function show() {
    now = Date.now();
    active = Math.max(0, shell.accounts.findIndex((a) => a.id === shell.account));
    open = true;
  }

  function pick(id: string) {
    open = false;
    // Picking the account already on screen just closes the list.
    if (id !== shell.account) onpick(id);
  }

  function onkeydown(ev: KeyboardEvent) {
    if (!open) {
      if (ev.key === 'ArrowDown') {
        ev.preventDefault();
        show();
      }
      return;
    }
    if (ev.key === 'Escape') {
      ev.stopPropagation();
      open = false;
    } else if (ev.key === 'ArrowDown') {
      ev.preventDefault();
      active = Math.min(active + 1, shell.accounts.length - 1);
    } else if (ev.key === 'ArrowUp') {
      ev.preventDefault();
      active = Math.max(active - 1, 0);
    } else if (ev.key === 'Enter' || ev.key === ' ') {
      ev.preventDefault();
      pick(shell.accounts[active].id);
    }
  }

  // A click anywhere else closes the list.
  function outside(ev: MouseEvent) {
    if (open && root && ev.target instanceof Node && !root.contains(ev.target)) open = false;
  }
</script>

<svelte:window onclick={outside} />

<div class="picker" bind:this={root}>
  <button class="id" class:open aria-haspopup="listbox" aria-expanded={open} onclick={() => (open ? (open = false) : show())} {onkeydown}>
    <b
      ><span class="name">{current.label}</span>{#if current.name && current.tag}<span class="tag">{current.tag}</span
        >{/if}<span class="arrow" aria-hidden="true">{open ? '▲' : '▼'}</span></b
    >
    {#if shell.sinceMs}<small>{t().trackingSince(sinceLabel(shell.sinceMs))}</small>{/if}
  </button>
  {#if open}
    <div class="list" role="listbox" aria-label={t().accounts}>
      {#each shell.accounts as a, i (a.id)}
        <button
          class="row"
          class:on={a.id === shell.account}
          class:active={i === active}
          role="option"
          aria-selected={a.id === shell.account}
          tabindex="-1"
          onclick={() => pick(a.id)}
        >
          <span class="name">{a.label}</span>{#if a.name && a.tag}<span class="tag">{a.tag}</span>{/if}<small
            >{lastPlayed(a.lastPlayedMs, now)}</small
          >
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .picker {
    position: relative;
    min-width: 0;
  }
  .id {
    all: unset;
    box-sizing: border-box;
    display: block;
    cursor: pointer;
    text-align: right;
    line-height: 1.2;
    min-width: 0;
    max-width: 100%;
    padding: 3px 8px;
    border: 1px solid var(--line);
    background: var(--panel);
  }
  .id.open {
    border-color: var(--lime);
  }
  .id:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 1px;
  }
  .id b {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 6px;
    font: italic 700 14px var(--disp);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    /* The italic's last letter leans past its box and would be cut by the clipping above. The box is
       3px wider on that side, and the margin gives the 3px back so nothing moves. */
    padding-right: 3px;
    margin-right: -3px;
  }
  .tag {
    flex: none;
    font: 700 11px var(--disp);
    letter-spacing: 0.06em;
    color: var(--dim);
    border: 1px solid var(--line);
    padding: 0 4px;
  }
  .arrow {
    flex: none;
    color: var(--dim);
    font-size: 10px;
    font-style: normal;
  }
  small {
    color: var(--dim);
    font-size: 11px;
    white-space: nowrap;
  }
  .list {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 30;
    width: 300px;
    max-width: 80vw;
    border: 1px solid var(--line);
    background: var(--panel);
  }
  .row {
    all: unset;
    box-sizing: border-box;
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 6px 8px;
    border-left: 3px solid transparent;
    cursor: pointer;
  }
  .row + .row {
    border-top: 1px solid var(--line);
  }
  .row.on {
    border-left-color: var(--lime);
    background: var(--panel2);
  }
  .row.active,
  .row:hover {
    background: var(--panel2);
  }
  .row .name {
    font: italic 700 13px var(--disp);
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .row small {
    margin-left: auto;
    flex: none;
  }
</style>
