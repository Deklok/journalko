<script lang="ts">
  // What other players may see, changed as it is picked.
  import { t } from '../lib/i18n/lang.svelte';
  import Box from './Box.svelte';
  import Button from './Button.svelte';
  import { addressOf, PLACES } from './place';
  import { SHOWN, showNothing, type Choices, type Me } from './server';

  let {
    riotId,
    profile,
    busy,
    onchoose,
    onshare,
    onopen,
  }: {
    riotId: string;
    profile: Extract<Me, { state: 'ready' }>['profile'];
    busy: boolean;
    onchoose: (choices: Choices) => void;
    onshare: (on: boolean) => void;
    onopen: () => void;
  } = $props();

  let w = $derived(t().web);
  let now = $derived(profile.choices);
  let parts = $derived([
    ['mainTeam', w.showTeam],
    ['teamStats', w.showTeamStats],
    ['overall', w.showOverall],
    ['characters', t().tabs.characters],
  ] as const);

  const sets = (key: Choices['sets']) => ({ off: w.setsOff, five: '5', twenty: '20', all: w.setsAll })[key];

  // One thing at least stays on, and a team's stats are nothing without the team.
  function may(change: Partial<Choices>): boolean {
    return !busy && !showNothing({ ...now, ...change }) && (!('teamStats' in change) || now.mainTeam);
  }
</script>

<Box title={w.publicTitle}>
  <p class:on={profile.shared}>{profile.shared ? w.publicOn : w.publicOff}</p>
  {#if profile.shared}<div class="url">journalko.com{decodeURIComponent(addressOf(PLACES, { riotId, set: null })).replaceAll(' ', '%20')}</div>{/if}
  {#each parts as [key, label] (key)}
    {@const change = { [key]: !now[key] }}
    <button class="opt" role="checkbox" aria-checked={now[key]} disabled={!may(change)} onclick={() => onchoose({ ...now, ...change })}>
      <i aria-hidden="true"></i>{label}
    </button>
  {/each}
  <div class="sets" id="shared-sets">{w.recentSets}</div>
  <div class="seg" role="radiogroup" aria-labelledby="shared-sets">
    {#each SHOWN as key (key)}
      <button role="radio" aria-checked={now.sets === key} disabled={!may({ sets: key })} onclick={() => onchoose({ ...now, sets: key })}>{sets(key)}</button>
    {/each}
  </div>
  <p class="hint">{w.publicHint}</p>
  {#if profile.shared}
    <Button onclick={onopen}>{w.openProfile}</Button>
    <Button kind="ghost" disabled={busy} onclick={() => onshare(false)}>{w.stopSharing}</Button>
  {:else}
    <Button disabled={busy} onclick={() => onshare(true)}>{w.shareIt}</Button>
  {/if}
</Box>

<style>
  p.on {
    color: var(--lime);
  }
  .url {
    margin-top: -6px;
    padding: 0 2px 5px;
    color: var(--dim);
    font: 13px ui-monospace, monospace;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    user-select: text;
  }
  button {
    all: unset;
    box-sizing: border-box;
    cursor: pointer;
  }
  button:disabled {
    cursor: default;
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
  }
  .opt {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 9px 0;
    border-bottom: 1px solid #1b1f27;
    font-size: 14px;
  }
  .opt i {
    display: grid;
    place-items: center;
    flex: none;
    box-sizing: border-box;
    width: 20px;
    height: 20px;
    border: 2px solid #444b58;
  }
  .opt[aria-checked='true'] i {
    border-color: var(--lime);
    background: var(--lime);
  }
  .opt[aria-checked='true'] i::after {
    content: '';
    width: 5px;
    height: 10px;
    border: solid var(--ink);
    border-width: 0 2.5px 2.5px 0;
    transform: rotate(45deg) translate(-1px, -1px);
  }
  .sets {
    padding-top: 9px;
    font-size: 14px;
  }
  .seg {
    display: flex;
    margin: 6px 0 8px;
    border: 1px solid var(--line);
  }
  .seg button {
    flex: 1;
    padding: 8px 4px;
    color: var(--dim);
    font: italic 700 14px var(--disp);
    text-align: center;
    text-transform: uppercase;
  }
  .seg button[aria-checked='true'] {
    background: var(--lime);
    color: var(--ink);
  }
  p.hint {
    color: var(--dim);
    font-size: 13px;
  }
</style>
