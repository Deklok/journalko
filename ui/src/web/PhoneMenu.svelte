<script lang="ts">
  import { t } from '../lib/i18n/lang.svelte';
  import { tabs, type Tab } from '../lib/screen';

  let { tab, ontab }: { tab: Tab | null; ontab: (tab: Tab) => void } = $props();

  const ICONS: Record<Tab, string> = {
    home: 'M3 11 12 3l9 8v10h-6v-6H9v6H3z',
    history: 'M4 5h16v3H4zm0 6h16v3H4zm0 6h16v3H4z',
    tournaments: 'M6 2h12v3h4v3c0 3-2 5-5 5.500A6 6 0 0 1 13.500 16v3H18v3H6v-3h4.500v-3A6 6 0 0 1 7 13.500C4 13 2 11 2 8V5h4zm0 6H4.500c.1 1 .7 1.900 1.500 2.300zm12 0v2.300c.8-.4 1.400-1.300 1.500-2.300z',
    characters: 'M12 3a4.5 4.5 0 1 1 0 9 4.5 4.5 0 0 1 0-9zM4 21c0-5 4-7 8-7s8 2 8 7z',
    training: 'M2 9h3V6h3v5h8V6h3v3h3v6h-3v3h-3v-5H8v5H5v-3H2z',
    rivals: 'M4 3l8 8 8-8v4l-6 6 6 6v2h-3l-5-5-5 5H4v-2l6-6-6-6z',
    profile: 'M4 3h16v18H4zm4 4v4h8V7zm0 7v2h8v-2z',
  };
</script>

<nav aria-label={t().tabsLabel}>
  {#each tabs() as item (item)}
    <button class:on={item === tab} aria-current={item === tab ? 'page' : undefined} onclick={() => ontab(item)}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><path d={ICONS[item]} /></svg>{t().tabs[item]}
    </button>
  {/each}
</nav>

<style>
  nav {
    position: fixed;
    inset: auto 0 0;
    z-index: 50;
    display: flex;
    border-top: 1px solid var(--line);
    background: #0d0f13;
  }
  button {
    all: unset;
    flex: 1 1 auto;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    padding: 9px 0 12px;
    cursor: pointer;
    color: var(--dim);
    /* Seven labels in 360 px: Windows' own display font is too wide for that. */
    font: 700 12px 'Barlow Condensed', var(--disp);
    letter-spacing: 0;
    text-transform: uppercase;
    white-space: nowrap;
  }
  button.on {
    color: var(--lime);
    box-shadow: inset 0 2px var(--lime);
  }
  button:focus-visible {
    outline: 1px solid var(--txt);
    outline-offset: -2px;
  }
  svg {
    width: 21px;
    height: 21px;
    fill: currentColor;
  }
</style>
