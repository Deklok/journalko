<script lang="ts">
  // An opponent's name. With an id and `onrival` it is a link to that rival's page; only the text is the
  // link, and its click, Enter or Space stops here so the row around it does not also open its set.
  let { name, id = null, onrival }: { name: string; id?: string | null; onrival?: (id: string) => void } = $props();

  function open(ev: Event) {
    ev.stopPropagation();
    ev.preventDefault();
    if (id && onrival) onrival(id);
  }
</script>

{#if id && onrival}
  <span
    class="rv"
    role="link"
    tabindex="0"
    onclick={open}
    onkeydown={(ev) => {
      if (ev.key === 'Enter' || ev.key === ' ') open(ev);
    }}
    onkeyup={(ev) => {
      if (ev.key === ' ') ev.stopPropagation();
    }}>{name}</span
  >
{:else}{name}{/if}

<style>
  .rv {
    cursor: pointer;
  }
  .rv:hover,
  .rv:focus-visible {
    text-decoration: underline;
  }
  .rv:focus-visible {
    outline: none;
  }
</style>
