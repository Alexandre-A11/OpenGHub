<script lang="ts">
  /**
   * Lighting for an AULA keyboard: the firmware effects it renders itself,
   * with brightness, speed and a colour or colour cycle. Every change is a
   * read-check-write of the board's config, so it is stored on the keyboard
   * and survives without the app. Colour picks are debounced: each write
   * lands in the board's non-volatile memory, so a drag must not become
   * dozens of writes.
   */
  import * as api from "$lib/api";
  import { hexToRgb } from "$lib/components/ColorPicker.svelte";
  import ColorPicker from "$lib/components/ColorPicker.svelte";
  import DeviceWorkspace from "$lib/components/DeviceWorkspace.svelte";
  import Slider from "$lib/components/Slider.svelte";
  import Toggle from "$lib/components/Toggle.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import type { AulaLightingPayload, AulaLightingRequest, Device } from "$lib/types";

  interface Props {
    device: Device;
  }
  let { device }: Props = $props();

  let data = $state<AulaLightingPayload | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let brightness = $state(0);
  let speed = $state(0);
  let color = $state("#ff0000");
  let colorTimer: ReturnType<typeof setTimeout> | undefined;

  const activeEffect = $derived(data?.effects.find((e) => e.id === data?.lighting.effect) ?? null);
  /** Effect 21 is the per-key mode, which this page shows but cannot set yet. */
  const custom = $derived(data?.lighting.effect === 21);
  const off = $derived(data?.lighting.effect === 0);

  function take(payload: AulaLightingPayload) {
    data = payload;
    brightness = payload.lighting.brightness;
    speed = payload.lighting.speed;
    if (payload.color) color = payload.color;
    error = null;
  }

  async function load() {
    try {
      take(await api.aulaGetLighting(device.id));
    } catch (e) {
      error = api.errorMessage(e);
    }
  }

  async function send(change: Partial<AulaLightingRequest>) {
    if (!data) return;
    busy = true;
    try {
      take(await api.aulaSetLighting(device.id, { effect: data.lighting.effect, ...change }));
    } catch (e) {
      ui.toast(api.errorMessage(e), "error");
      await load();
    } finally {
      busy = false;
    }
  }

  function pickEffect(id: number) {
    void send({ effect: id });
  }

  function pickColor(hex: string) {
    color = hex;
    clearTimeout(colorTimer);
    colorTimer = setTimeout(() => void send({ color: hexToRgb(hex), rainbow: false }), 400);
  }

  // Re-read the board when its lighting changes from elsewhere: a profile
  // switch or the tray.
  $effect(() => {
    void device.id;
    void device.aulaLighting;
    if (!busy) void load();
    return () => clearTimeout(colorTimer);
  });
</script>

<DeviceWorkspace title="LIGHTING">
  {#snippet panel()}
    {#if error}
      <p class="error">{error}</p>
      <button class="wide" onclick={load}>Try again</button>
    {:else if !data}
      <p class="hint">Reading the keyboard…</p>
    {:else}
      <label class="field">
        <span class="label">Effect</span>
        <select value={data.lighting.effect} disabled={busy} onchange={(e) => pickEffect(Number(e.currentTarget.value))}>
          {#if custom}
            <option value={21} disabled>Custom (per key)</option>
          {/if}
          {#each data.effects as fx (fx.id)}
            <option value={fx.id}>{fx.name}</option>
          {/each}
        </select>
      </label>
      {#if custom}
        <p class="hint">
          The keyboard is in its per-key mode, set by the vendor app. Pick another effect to change it; per-key colours
          are not supported here yet.
        </p>
      {/if}

      {#if !off && !custom}
        <Slider
          label="Brightness"
          min={0}
          max={data.maxBrightness}
          bind:value={brightness}
          disabled={busy}
          onchange={(v) => send({ brightness: v })}
        />
        <Slider
          label="Speed"
          min={0}
          max={data.maxSpeed}
          bind:value={speed}
          disabled={busy}
          onchange={(v) => send({ speed: v })}
        />

        {#if activeEffect?.color}
          <div class="row">
            <span class="label">Colour cycle</span>
            <Toggle
              checked={data.lighting.rainbow}
              onchange={(on: boolean) => send(on ? { rainbow: true } : { color: hexToRgb(color), rainbow: false })}
            />
          </div>
          {#if !data.lighting.rainbow}
            <ColorPicker value={color} onchange={pickColor} />
          {/if}
        {/if}
      {/if}

      <p class="hint">Settings are saved on the keyboard and stay when OpenGHub is closed.</p>
    {/if}
  {/snippet}

  {#snippet stage()}
    <div class="stage">
      <div class="glow" style:--glow={off ? "transparent" : data?.lighting.rainbow ? "conic-gradient(red, yellow, lime, cyan, blue, magenta, red)" : color}></div>
      <p class="name">{device.name}</p>
      {#if data}
        <p class="hint">{activeEffect?.name ?? (custom ? "Custom (per key)" : "Unknown effect")}</p>
      {/if}
    </div>
  {/snippet}
</DeviceWorkspace>

<style>
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  select {
    height: 34px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--bg-raised, transparent);
    color: inherit;
    font-size: 13px;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
  }

  .label {
    font-size: 13px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .hint {
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-dimmer);
  }

  .error {
    font-size: 12px;
    line-height: 1.5;
    color: var(--danger, #e5484d);
  }

  .wide {
    height: 34px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  .stage {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    height: 100%;
  }

  .glow {
    width: min(70%, 640px);
    height: 140px;
    border-radius: 18px;
    border: 1px solid var(--line-strong);
    background: var(--glow);
    opacity: 0.85;
    filter: saturate(1.1);
  }

  .name {
    font-size: 15px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
</style>
