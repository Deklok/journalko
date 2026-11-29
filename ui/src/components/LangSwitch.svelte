<script lang="ts">
  import { setLanguage as tellApp } from '../lib/api';
  import { language, switchLanguage, t, type Lang } from '../lib/i18n/lang.svelte';
  import { tooltip } from '../lib/tooltip.svelte';

  // `ES · EN`: the current one lit, the other dim. The same two letters in both languages.
  const LANGS: Lang[] = ['es', 'en'];
</script>

<div class="lang" role="group" aria-label={t().language} use:tooltip={t().language}>
  {#each LANGS as lang, i (lang)}
    {#if i > 0}<i aria-hidden="true">·</i>{/if}
    <button class:on={language.current === lang} aria-pressed={language.current === lang} onclick={() => switchLanguage(lang, tellApp)}
      >{lang.toUpperCase()}</button
    >
  {/each}
</div>

<style>
  .lang {
    display: flex;
    align-items: center;
    gap: 4px;
    flex: none;
    font: italic 700 11px var(--disp);
    letter-spacing: 0.1em;
  }
  i {
    font-style: normal;
    color: var(--faint);
  }
  button {
    all: unset;
    cursor: pointer;
    padding: 2px 1px;
    color: var(--faint);
  }
  button:hover {
    color: var(--txt);
  }
  button.on {
    color: var(--lime);
    cursor: default;
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: 2px;
  }
</style>
