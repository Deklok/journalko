<script lang="ts">
  // What someone sees before they have a journal here.
  import { PAGE_ADDRESS } from '../lib/about';
  import { t } from '../lib/i18n/lang.svelte';
  import { DEMO } from '../lib/transport';
  import Box from './Box.svelte';
  import Button from './Button.svelte';
  import type { Me } from './server';

  let {
    me,
    left,
    notConnected,
    busy,
    onconnect,
    onsignin = () => {},
    onfind = () => {},
    onsignout = () => {},
  }: {
    me: Exclude<Me, { state: 'ready' }>;
    left: boolean;
    notConnected: null | 'unknown' | 'taken';
    busy: boolean;
    onconnect: (share: boolean) => void;
    onsignin?: () => void;
    onfind?: () => void;
    onsignout?: () => void;
  } = $props();

  let w = $derived(t().web);
  // Connecting again asks what connecting did.
  let again = $state(false);
</script>

<main>
  {#if me.state === 'signin'}
    <Box title={w.signinTitle}>
      <p>{w.signinWhy}</p>
      <Button onclick={onsignin}>{w.signinRiot}</Button>
      <Button kind="ghost" onclick={onfind}>{w.findTitle}</Button>
    </Box>
  {:else if me.state === 'invite'}
    <Box title={w.inviteTitle}>
      <p><b>{me.email}</b>{w.notOnList}</p>
      <Button href="https://{PAGE_ADDRESS}">{w.getApp}</Button>
      <Button kind="ghost" href="/cdn-cgi/access/logout">{w.otherEmail}</Button>
    </Box>
  {:else if left && !again}
    <Box title={w.disconnected}>
      <p>{w.allDeleted}</p>
      <Button kind="ghost" onclick={() => (again = true)}>{w.connectAgain}</Button>
    </Box>
  {:else}
    <Box title={w.connectTitle}>
      {#if DEMO}
        <p><b>{w.demoWhat[0]}</b>{w.demoWhat[1]}</p>
        <p>{w.demoSignIn}</p>
      {:else}
        {#if me.email === undefined}
          <p>{w.signedInAsRiot[0]}<b>{me.riotId}</b>{w.signedInAsRiot[1]} <button class="out" onclick={onsignout}>{w.signOut}</button></p>
        {:else}
          <p>{w.signedInAs[0]}<b>{me.email}</b>{w.signedInAs[1]}<b>{me.riotId}</b>{w.signedInAs[2]}</p>
        {/if}
        <p>{w.connectWhy}</p>
      {/if}
      <p>{w.connectAsk}</p>
      <p>{w.connectNamed}</p>
      {#if notConnected}<p class="no">{notConnected === 'taken' ? w.takenRiotId(me.riotId) : w.unknownRiotId(me.riotId)}</p>{/if}
      <Button disabled={busy} onclick={() => onconnect(true)}>{w.connectShare}</Button>
      <Button kind="ghost" disabled={busy} onclick={() => onconnect(false)}>{w.connectPrivate}</Button>
      <p class="terms">{w.connectTerms[0]}<a href="/terms">{w.terms}</a>{w.connectTerms[1]}</p>
      <p><a href="/privacy">{w.whatIsKept}</a></p>
    </Box>
    {#each t().aboutNotices as notice}<p class="notice">{notice.text}</p>{/each}
  {/if}
</main>

<style>
  main {
    max-width: 560px;
    margin: 34px auto 0;
    padding: 0 14px;
  }
  b {
    overflow-wrap: anywhere;
  }
  .no {
    color: var(--gold);
  }
  .notice {
    margin: 12px 4px 0;
    color: var(--dim);
    font-size: 12px;
  }
  a {
    display: inline-block;
    margin-top: 14px;
    color: var(--lime);
  }
  .terms {
    margin-top: 14px;
  }
  .out {
    padding: 0;
    border: 0;
    background: none;
    color: var(--lime);
    font: inherit;
    text-decoration: underline;
    cursor: pointer;
  }
  .terms a {
    display: inline;
  }
</style>
