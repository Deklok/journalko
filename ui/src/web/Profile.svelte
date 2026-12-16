<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { dayLabel } from '../lib/when';
  import Box from './Box.svelte';
  import Button from './Button.svelte';
  import ImportBox from './ImportBox.svelte';
  import LinkBox from './LinkBox.svelte';
  import { LOGIN } from './login';
  import RiotId from './RiotId.svelte';
  import type { Choices, Me } from './server';
  import Sharing from './Sharing.svelte';
  import StartggBox from '../components/StartggBox.svelte';

  let {
    me,
    nowMs,
    busy,
    onpress,
    onchoose,
    onshare,
    onopen,
    onabout,
    linkFailed,
    onunlink,
    startggFailed,
    onstartgg,
    onsignout = () => {},
    asking = false,
  }: {
    me: Extract<Me, { state: 'ready' }>;
    nowMs: number;
    busy: boolean;
    onpress: (button: 'import' | 'pause' | 'continue' | 'disconnect') => void;
    onchoose: (choices: Choices) => void;
    onshare: (on: boolean) => void;
    onopen: () => void;
    onabout: () => void;
    // The app sent them back without a link.
    linkFailed: boolean;
    onunlink: (id: string) => void;
    startggFailed: boolean;
    onstartgg: (ask: { link: string } | { leave: true }) => void;
    // Riot sign-in only: ends the session, the journal stays.
    onsignout?: () => void;
    // Opens on the question Disconnect asks.
    asking?: boolean;
  } = $props();

  let w = $derived(t().web);
  // svelte-ignore state_referenced_locally
  let sure = $state(asking);
</script>

<div class="profile">
  <section class="me">
    <h2><RiotId riotId={me.riotId} /></h2>
    <p>{w.connectedSince(dayLabel(me.connectedAtMs, nowMs))}</p>
  </section>
  <div class="boxes">
    <Sharing riotId={me.riotId} profile={me.profile} {busy} {onchoose} {onshare} {onopen} />
    <div class="side">
    <LinkBox pcs={me.pcs} failed={linkFailed} {nowMs} {busy} {onunlink} />
    {#if me.startgg !== undefined}
      <Box title="start.gg">
        <StartggBox startgg={me.startgg} shared={me.pcs.length > 0 && me.startgg?.shared === true} failed={startggFailed} onconnect={(link) => onstartgg({ link })} onleave={() => onstartgg({ leave: true })}>
          {#snippet button(label, onclick)}<Button kind={onclick ? 'ghost' : 'main'} disabled={busy} {onclick}>{label}</Button>{/snippet}
        </StartggBox>
      </Box>
    {/if}
    <ImportBox progress={me.import} {nowMs} {busy} {onpress} />
    {#if sure}
      <Box title={w.deleteTitle} tone="danger">
        <p>{w.noUndo}</p>
        <Button kind="red" disabled={busy} onclick={() => onpress('disconnect')}>{w.deleteAll}</Button>
        <Button kind="ghost" disabled={busy} onclick={() => (sure = false)}>{t().cancel}</Button>
      </Box>
    {:else}
      <Box title={w.disconnect} tone="quiet">
        <p>{w.disconnectWhat}</p>
        <Button kind="ghost" onclick={() => (sure = true)}>{w.disconnect}</Button>
      </Box>
    {/if}
    {#if LOGIN === 'riot'}<p class="out"><button onclick={onsignout}>{w.signOut}</button></p>{/if}
    </div>
  </div>
  <p class="foot"><a href="/privacy">{w.privacy}</a> · <a href="/terms">{w.terms}</a> · <button onclick={onabout}>{t().about}</button></p>
</div>

<style>
  .profile {
    max-width: 980px;
    margin: 0 auto;
    padding: 12px 16px 28px;
    box-sizing: border-box;
  }
  .me {
    padding: 4px 2px 10px;
  }
  h2 {
    margin: 0;
    font: italic 700 32px/1.1 var(--disp);
    text-transform: uppercase;
    overflow-wrap: anywhere;
  }
  .me p {
    margin: 2px 0 0;
    color: var(--dim);
  }
  .boxes,
  .side {
    display: grid;
    gap: 14px;
  }
  .boxes {
    grid-template-columns: 1.3fr 1fr;
    align-items: start;
  }
  .out {
    margin: -4px 2px 0;
    text-align: right;
  }
  .out button {
    padding: 0;
    border: 0;
    background: none;
    color: var(--dim);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .foot {
    margin-top: 20px;
    color: var(--dim);
    text-align: center;
  }
  .foot a,
  .foot button {
    all: unset;
    cursor: pointer;
    padding: 8px 4px;
  }
  .foot a:hover,
  .foot button:hover {
    color: var(--txt);
  }
  .foot a:focus-visible,
  .foot button:focus-visible {
    outline: 1px solid var(--txt);
  }
  @media (max-width: 639px) {
    .boxes {
      grid-template-columns: minmax(0, 1fr);
    }
    .boxes,
    .side {
      gap: 10px;
    }
  }
</style>
