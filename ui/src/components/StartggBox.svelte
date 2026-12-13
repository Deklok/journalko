<script lang="ts">
  import type { Snippet } from 'svelte';
  import { t } from '../lib/i18n/lang.svelte';
  import type { Startgg } from '../lib/types';

  // `failed`: the last link that was sent leads to no profile. `button`: the page's own, which submits the form when nothing
  // is given to do. `app`: in the app's About, which is smaller and says what goes online. `typing`: opens on the field.
  // `shared`: the app and the web account have this connection together.
  let {
    startgg: it,
    failed,
    onconnect,
    onleave,
    button,
    app = false,
    typing = false,
    shared = false,
  }: {
    startgg: Startgg | null;
    failed: boolean;
    onconnect: (link: string) => void;
    onleave: () => void;
    button: Snippet<[label: string, onclick?: () => void]>;
    app?: boolean;
    typing?: boolean;
    shared?: boolean;
  } = $props();

  let w = $derived(t().web);
  let link = $state('');

  function toType(field: HTMLElement) {
    if (typing) field.focus();
  }

  function connect(ev: SubmitEvent) {
    ev.preventDefault();
    if (link.trim()) onconnect(link);
  }
</script>

<div class:app>
  {#if it && !it.unknown}
    <div class="row">
      <span>
        <a href="https://www.{it.profile}" target="_blank" rel="noopener">{it.profile}</a>
        {#if it.sets > 0}<small>{w.startggFound(it.sets, it.tourneys)}</small>{/if}
        {#if it.looking}<small role="status">{w.startggLooking}</small>
        {:else if it.trouble}<small class="no">{w.startggDown}</small>
        {:else if it.sets === 0}<small>{w.startggNone}</small>{/if}
      </span>
      {@render button(w.disconnect, onleave)}
    </div>
    {#if shared}<p><small>{app ? t().startggSharedWeb : w.startggSharedApp}</small></p>{/if}
  {:else}
    <p>{w.startggWhat}</p>
    <form onsubmit={connect}>
      <input bind:value={link} {@attach toType} enterkeyhint="go" maxlength="200" autocapitalize="off" autocomplete="off" spellcheck="false" placeholder={w.startggLink} aria-label={w.startggLink} />
      {@render button(w.startggConnect)}
    </form>
    {#if failed || it?.unknown}<p role="alert"><span class="no">{w.startggNotOne}</span></p>{/if}
    {#if app}<p class="dim">{t().startggSends}</p>{/if}
  {/if}
  <p><small>{w.startggCredit}</small></p>
</div>

<style>
  .row,
  form {
    display: flex;
    align-items: center;
    gap: 10px;
    margin: 8px 0;
  }
  .row {
    justify-content: space-between;
  }
  .row span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  a {
    color: inherit;
  }
  input {
    /* Without a width of its own it would widen the whole page on a phone. */
    flex: 1;
    width: 0;
    min-width: 0;
    box-sizing: border-box;
    padding: 10px 12px;
    border: 1px solid var(--line);
    background: var(--bg);
    color: var(--txt);
    font: 16px var(--font);
  }
  input::placeholder {
    color: var(--dim);
  }
  input:focus {
    outline: none;
    border-color: var(--lime);
  }
  small {
    display: block;
    font-size: 14px;
    color: var(--dim);
  }
  .no {
    color: var(--gold);
  }
  .app,
  .app small {
    font: 400 12px/1.5 var(--font);
  }
  .app p {
    margin: 8px 0 0;
  }
  .app p:first-child {
    margin: 0;
  }
  .app input {
    padding: 5px 10px;
    font-size: 13px;
  }
  .app .dim {
    color: var(--dim);
  }
</style>
