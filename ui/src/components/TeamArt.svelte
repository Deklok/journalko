<script lang="ts">
  // One or two characters from the waist up, in slanted panels. It fills its parent, which says how big it is.
  import type { Face } from '../lib/types';

  // `under`: text lies over it, so the side it starts from goes dark (its foot, on a phone).
  let { faces, under = false }: { faces: Face[]; under?: boolean } = $props();

  let missing = $state<string[]>([]);
  $effect(() => {
    faces;
    missing = [];
  });
</script>

<div class="art" class:one={faces.length === 1} class:under>
  {#each faces as face, i (i)}
    <div class="panel">
      {#if missing.includes(face.slug)}
        <span class="letter" role="img" aria-label={face.name}>{face.name.charAt(0)}</span>
      {:else}
        <img src="{import.meta.env.BASE_URL}busts/{face.slug}.webp" alt={face.name} loading={under ? undefined : 'lazy'} onerror={() => missing.push(face.slug)} />
      {/if}
    </div>
  {/each}
</div>

<style>
  .art {
    --cut: 46px;
    position: absolute;
    inset: 0;
    display: flex;
    overflow: hidden;
  }
  .art.under::after {
    content: '';
    position: absolute;
    inset: 0;
    background:
      linear-gradient(90deg, var(--ground), transparent 36%),
      linear-gradient(transparent 52%, rgba(8, 9, 11, 0.84));
  }
  .panel {
    position: relative;
    flex: 1;
    min-width: 0;
    overflow: hidden;
    background: var(--panel-art, linear-gradient(165deg, #4c5c24, #20280f 55%, #0f120b));
    clip-path: polygon(0 0, 100% 0, calc(100% - var(--cut)) 100%, 0 100%);
  }
  .panel + .panel {
    margin-left: calc(5px - var(--cut));
    background: linear-gradient(165deg, #3a4a2a, #1a2212 55%, #0f120b);
    clip-path: polygon(var(--cut) 0, 100% 0, 100% 100%, 0 100%);
  }
  .one .panel {
    clip-path: none;
  }
  /* A square picture: as tall as the panel, or as wide when the panel is wider. The head is in its top half. */
  img {
    position: absolute;
    top: 0;
    left: 50%;
    height: 100%;
    min-width: 100%;
    aspect-ratio: 1;
    transform: translateX(-50%);
    object-fit: cover;
    object-position: 50% 0;
    filter: drop-shadow(0 6px 18px rgba(0, 0, 0, 0.55));
  }
  .letter {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    color: var(--dim);
    font: italic 700 120px/1 var(--disp);
  }
  .under .letter {
    bottom: 35%;
  }
  :global(html.phone) .art {
    --cut: 26px;
  }
  :global(html.phone) .art.under::after {
    background: linear-gradient(transparent 40%, color-mix(in srgb, var(--ground) 82%, transparent) 82%, var(--ground));
  }
  /* One picture is little wider than it is tall, so the face ends above the text; its sides fade out. `--art`: the parent's. */
  :global(html.phone) .art.under.one img {
    width: min(100%, calc(var(--art) * 1.1));
    min-width: 0;
    height: auto;
    mask-image: linear-gradient(90deg, transparent, #000 10% 90%, transparent);
  }
</style>
