<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { tooltip } from '../lib/tooltip.svelte';
  import type { Tab } from '../lib/screen';
  import { TABS } from '../lib/screen';
  import type { ShellView } from '../lib/types';
  import { sinceLabel } from '../lib/when';
  import { showPicker } from '../lib/account';
  import { statusDot } from '../lib/status';
  import AccountPicker from './AccountPicker.svelte';
  import LangSwitch from './LangSwitch.svelte';

  let {
    shell,
    tab,
    ontab,
    onaccount,
    onfeedback,
  }: {
    shell: ShellView | null;
    tab: Tab;
    ontab: (tab: Tab) => void;
    onaccount: (id: string) => void;
    onfeedback: () => void;
  } = $props();

  let status = $derived(shell?.status ?? '');
  let busy = $derived(statusDot(shell) === 'busy');
  let problem = $derived(statusDot(shell) === 'problem');
  // With one account the picker is not shown, so its region tag goes beside the plain name.
  let region = $derived(shell?.accounts.find((a) => a.id === shell.account)?.tag ?? null);
</script>

<header class="bar">
  <div class="brand">JOURNAL<b>KO</b></div>
  {#if TABS.length > 1}
    <nav class="tabs" aria-label={t().tabsLabel}>
      {#each TABS as tab_ (tab_)}
        <button class:on={tab_ === tab} aria-current={tab_ === tab ? 'page' : undefined} onclick={() => ontab(tab_)}
          ><span>{t().tabs[tab_]}</span></button
        >
      {/each}
    </nav>
  {/if}
  <div class="who">
    {#if shell && showPicker(shell.accounts)}
      <!-- Two or more accounts: the name is a button that opens the list. With one, nothing below changes. -->
      <AccountPicker {shell} onpick={onaccount} />
    {:else if shell?.player || shell?.sinceMs}
      <div class="id">
        {#if shell?.player}<b><span class="name">{shell.player}</span>{#if region}<span class="tag">{region}</span>{/if}</b>{/if}
        {#if shell?.sinceMs}<small>{t().trackingSince(sinceLabel(shell.sinceMs))}</small>{/if}
      </div>
    {/if}
    <div class="status" class:busy class:problem use:tooltip={status}><i></i><span>{status}</span></div>
    {#if shell?.canFeedback}<button class="feedback" onclick={onfeedback}><span>{t().reportBug}</span></button>{/if}
    <LangSwitch />
  </div>
</header>

<style>
  /* Too narrow for one row (640 px, either language): the account, status and switch move to a second
     row on the right rather than cut a label. */
  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px 18px;
    padding: 10px 16px;
    min-height: 48px;
    box-sizing: border-box;
  }
  .brand {
    flex: none;
    font: italic 700 24px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.02em;
  }
  .brand b {
    color: var(--lime);
    font-weight: inherit;
  }
  .tabs {
    display: flex;
    transform: skewX(-10deg);
    border: 1px solid var(--line);
    background: var(--panel);
  }
  .tabs button {
    all: unset;
    cursor: pointer;
    padding: 6px 16px;
    font: italic 700 12px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
    white-space: nowrap;
  }
  .tabs button span {
    display: block;
    transform: skewX(10deg);
  }
  .tabs button.on {
    background: var(--lime);
    color: var(--ink);
  }
  .tabs button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -2px;
  }
  .who {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 18px;
    min-width: 0;
  }
  .id {
    text-align: right;
    line-height: 1.2;
    min-width: 0;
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
  .id .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .id .tag {
    flex: none;
    font: 700 11px var(--disp);
    letter-spacing: 0.06em;
    color: var(--dim);
    border: 1px solid var(--line);
    padding: 0 4px;
  }
  .id small {
    color: var(--dim);
    font-size: 11px;
    white-space: nowrap;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 7px;
    max-width: 280px;
    color: var(--dim);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .status span {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .status i {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--dim);
  }
  .status.busy {
    color: var(--gold);
  }
  .status.busy i {
    background: var(--gold);
  }
  .status.problem {
    color: var(--them);
  }
  .status.problem i {
    background: var(--them);
  }
  .feedback {
    all: unset;
    cursor: pointer;
    padding: 5px 12px;
    transform: skewX(-10deg);
    border: 1px solid var(--line);
    background: var(--panel);
    color: var(--txt);
    font: italic 700 11px var(--disp);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .feedback span {
    display: block;
    transform: skewX(10deg);
  }
  .feedback:hover {
    background: var(--lime);
    border-color: var(--lime);
    color: var(--ink);
  }
  .feedback:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 2px;
  }
</style>
