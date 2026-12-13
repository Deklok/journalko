<script lang="ts">
  import type { Snippet } from 'svelte';

  // The browser's own menu, so a phone opens its own. `fit`: as wide as what is picked, not as its longest option. It shows
  // `value` again after each pick, until that is another.
  let {
    label,
    value,
    fit = false,
    onpick,
    children,
  }: { label: string; value: string; fit?: boolean; onpick: (value: string) => void; children: Snippet } = $props();

  function pick(menu: HTMLSelectElement) {
    const picked = menu.value;
    menu.value = value;
    onpick(picked);
  }
</script>

<label class="menu" class:on={value} class:fit>
  <select aria-label={label} {value} onchange={(e) => pick(e.currentTarget)}>{@render children()}</select>
</label>

<style>
  .menu {
    display: block;
    flex: none;
    transform: skewX(-10deg);
    border: 1px solid var(--line);
    background: var(--panel);
  }
  .menu.on {
    border-color: var(--lime);
  }
  .menu select {
    all: unset;
    display: block;
    transform: skewX(10deg);
    max-width: 130px;
    padding: 5px 22px 5px 11px;
    cursor: pointer;
    font: italic 700 11px var(--disp);
    font-stretch: 75%;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    background: linear-gradient(45deg, transparent 50%, var(--dim) 50%) right 11px center / 5px 5px no-repeat,
      linear-gradient(135deg, var(--dim) 50%, transparent 50%) right 7px center / 5px 5px no-repeat;
  }
  .menu.on select {
    color: var(--lime);
  }
  .menu select:focus-visible {
    outline: 1px solid var(--txt);
  }
  .fit select {
    field-sizing: content;
  }
  .menu :global(option),
  .menu :global(optgroup) {
    background: var(--panel2);
    color: var(--txt);
    font-style: normal;
    text-transform: none;
  }
  :global(html.phone) .menu select {
    padding-block: 9px;
    font-size: 12px;
  }
</style>
