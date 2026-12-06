<script lang="ts">
  /**
   * The AULA keyboard drawing, each key lit in its colour. With `onpaint` the
   * keys can be clicked or dragged over (per-key painting); without, it is a
   * picture (the effect and sound previews).
   */
  import type { AulaKey, AulaKeyColours } from "$lib/types";

  interface Props {
    layout: AulaKey[][];
    colours: AulaKeyColours;
    /** Called with the LED of a key clicked or dragged over. */
    onpaint?: (led: number | null) => void;
  }
  let { layout, colours, onpaint }: Props = $props();

  let painting = $state(false);

  function hex(c: [number, number, number] | undefined) {
    if (!c) return "transparent";
    return "#" + c.map((v) => v.toString(16).padStart(2, "0")).join("");
  }
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="board"
  class:static={!onpaint}
  aria-hidden={onpaint ? undefined : "true"}
  onpointerup={() => (painting = false)}
  onpointerleave={() => (painting = false)}
>
  {#each layout as row, r (r)}
    <div class="krow">
      {#each row as key, i (i)}
        {#if key.led === null && key.label === ""}
          <span class="gap" style:--w={key.width}></span>
        {:else}
          {@const c = key.led === null ? undefined : colours[key.led]}
          <button
            class="key"
            class:dark={!c || c[0] + c[1] + c[2] === 0}
            style:--w={key.width}
            style:--c={hex(c)}
            disabled={key.led === null || !onpaint}
            tabindex={onpaint ? undefined : -1}
            title={key.label}
            onpointerdown={(e) => {
              if (!onpaint) return;
              e.preventDefault();
              painting = true;
              onpaint(key.led);
            }}
            onpointerenter={() => painting && onpaint?.(key.led)}
          >{key.label}</button>
        {/if}
      {/each}
    </div>
  {/each}
</div>

<style>
  .board {
    --u: clamp(26px, 3.4vw, 46px);
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 14px;
    border: 1px solid var(--line-strong);
    border-radius: 14px;
    user-select: none;
    touch-action: none;
  }

  .krow {
    display: flex;
    gap: 4px;
  }

  .gap {
    width: calc(var(--w) * var(--u) + (var(--w) - 1) * 4px);
    flex: none;
  }

  .key {
    width: calc(var(--w) * var(--u) + (var(--w) - 1) * 4px);
    height: var(--u);
    flex: none;
    padding: 0 2px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    background: color-mix(in srgb, var(--c) 70%, transparent);
    box-shadow: 0 0 10px color-mix(in srgb, var(--c) 45%, transparent);
    font-size: 10px;
    font-weight: 700;
    overflow: hidden;
    white-space: nowrap;
    cursor: crosshair;
  }

  .key.dark {
    background: transparent;
    box-shadow: none;
    color: var(--text-dimmer);
  }

  .key:disabled {
    cursor: default;
  }

  .board:not(.static) .key:disabled {
    opacity: 0.5;
  }

  .static .key {
    color: inherit;
  }
</style>
