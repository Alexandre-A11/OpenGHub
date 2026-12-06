<script lang="ts">
  /**
   * Lighting for an AULA keyboard: the firmware effects it renders itself,
   * with brightness, speed and a colour or colour cycle. Every change is a
   * read-check-write of the board's config, so it is stored on the keyboard
   * and survives without the app. Colour picks are debounced: each write
   * lands in the board's non-volatile memory, so a drag must not become
   * dozens of writes.
   *
   * The Per key tab (effect 21) shows a keyboard to paint: click or drag over keys
   * with the brush colour. The colours go to the board as one frame after the
   * painting pauses; frames sent back to back blank the board.
   *
   * React to sound (Lighting tab, cable only): the app streams live frames
   * that follow the system audio. They are not stored on the keyboard; turning
   * it off writes the profile's lighting back.
   */
  import * as api from "$lib/api";
  import { hexToRgb } from "$lib/components/ColorPicker.svelte";
  import ColorPicker from "$lib/components/ColorPicker.svelte";
  import DeviceWorkspace from "$lib/components/DeviceWorkspace.svelte";
  import Slider from "$lib/components/Slider.svelte";
  import Toggle from "$lib/components/Toggle.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import type {
    AulaKeyColours,
    AulaLightingPayload,
    AulaLightingRequest,
    AulaSoundPayload,
    AulaSoundSettings,
    Device,
  } from "$lib/types";

  interface Props {
    device: Device;
    /** The Lighting tab (firmware effects) or the Per key tab (painting). */
    mode: "effects" | "perkey";
  }
  let { device, mode }: Props = $props();

  let data = $state<AulaLightingPayload | null>(null);
  let error = $state<string | null>(null);
  let busy = $state(false);
  let brightness = $state(0);
  let speed = $state(0);
  let color = $state("#ff0000");
  let colorTimer: ReturnType<typeof setTimeout> | undefined;
  /** Per-key painting: the colours on screen, and whether a drag is going on. */
  let keys = $state<AulaKeyColours>({});
  let painting = $state(false);
  let keysTimer: ReturnType<typeof setTimeout> | undefined;

  /** React to sound. */
  let sound = $state<AulaSoundPayload | null>(null);
  let soundBusy = $state(false);
  let soundTimer: ReturnType<typeof setTimeout> | undefined;
  const soundOn = $derived(!!sound?.settings.enabled && !!sound?.wired);

  const STYLES: [AulaSoundSettings["style"], string][] = [
    ["pulse", "Pulse"],
    ["bars", "Spectrum"],
    ["wave", "Wave"],
    ["beat", "Beat"],
    ["meter", "Meter"],
  ];
  const STYLE_HINTS: Record<AulaSoundSettings["style"], string> = {
    pulse: "The whole keyboard takes the music's colour and loudness.",
    bars: "Each column is a frequency band, bass on the left, lit from the bottom row up.",
    wave: "The loudness travels from the middle out to both edges.",
    beat: "Each bass hit sends a ring out from the middle.",
    meter: "A volume bar from left to right.",
  };
  const COLOUR_MODES: [AulaSoundSettings["colourMode"], string][] = [
    ["bands", "Bass / mids / treble"],
    ["rainbow", "Rainbow"],
    ["level", "Level (green → red)"],
    ["fire", "Fire"],
    ["single", "One colour"],
  ];

  const PER_KEY = 21;
  const activeEffect = $derived(data?.effects.find((e) => e.id === data?.lighting.effect) ?? null);
  const custom = $derived(data?.lighting.effect === PER_KEY);
  const effects = $derived((data?.effects ?? []).filter((e) => e.id !== PER_KEY));
  const allLeds = $derived((data?.layout ?? []).flat().flatMap((k) => (k.led === null ? [] : [k.led])));

  function rgbToHex([r, g, b]: [number, number, number]) {
    return "#" + [r, g, b].map((v) => v.toString(16).padStart(2, "0")).join("");
  }
  const off = $derived(data?.lighting.effect === 0);

  function take(payload: AulaLightingPayload) {
    data = payload;
    brightness = payload.lighting.brightness;
    speed = payload.lighting.speed;
    if (payload.color) color = payload.color;
    if (!keysTimer) keys = { ...payload.keys };
    error = null;
  }

  async function load() {
    try {
      take(await api.aulaGetLighting(device.id));
      sound = await api.aulaGetSound(device.id);
    } catch (e) {
      error = api.errorMessage(e);
    }
  }

  async function saveSound(change: Partial<AulaSoundSettings>, wait = 0) {
    if (!sound) return;
    const next = { ...$state.snapshot(sound.settings), ...change };
    sound.settings = next;
    clearTimeout(soundTimer);
    soundTimer = setTimeout(async () => {
      soundTimer = undefined;
      const stopping = change.enabled === false;
      soundBusy = true;
      try {
        sound = await api.aulaSetSound(device.id, next);
        // Turning it off writes the profile's lighting back in the background.
        if (stopping) setTimeout(() => void load(), 1500);
      } catch (e) {
        ui.toast(api.errorMessage(e), "error");
        sound = await api.aulaGetSound(device.id).catch(() => sound);
      } finally {
        soundBusy = false;
      }
    }, wait);
  }

  async function send(change: Partial<AulaLightingRequest>) {
    if (!data) return;
    busy = true;
    try {
      const effect = change.effect ?? data.lighting.effect;
      // The per-key effect always travels with its colours.
      const extra = effect === PER_KEY && !change.keys ? { keys: $state.snapshot(keys) } : {};
      take(await api.aulaSetLighting(device.id, { effect: data.lighting.effect, ...extra, ...change }));
    } catch (e) {
      ui.toast(api.errorMessage(e), "error");
      await load();
    } finally {
      busy = false;
    }
  }

  function pickEffect(id: number) {
    // Nothing painted yet: start from the brush colour on every key, not a dark board.
    if (id === PER_KEY && Object.keys(keys).length === 0) fill(color, false);
    void send({ effect: id });
  }

  /** Sends the painted keys once painting pauses. */
  function queueKeys() {
    clearTimeout(keysTimer);
    keysTimer = setTimeout(() => {
      keysTimer = undefined;
      void send({ effect: PER_KEY, keys: $state.snapshot(keys) });
    }, 500);
  }

  function paint(led: number | null) {
    if (led === null || busy) return;
    const rgb = hexToRgb(color);
    const cur = keys[led];
    if (cur && cur[0] === rgb[0] && cur[1] === rgb[1] && cur[2] === rgb[2]) return;
    keys[led] = rgb;
    queueKeys();
  }

  function fill(hex: string | null, send = true) {
    const next: AulaKeyColours = {};
    if (hex) for (const led of allLeds) next[led] = hexToRgb(hex);
    keys = next;
    if (send) queueKeys();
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
    if (!busy && !keysTimer) void load();
    return () => {
      clearTimeout(colorTimer);
      clearTimeout(keysTimer);
      clearTimeout(soundTimer);
    };
  });
</script>

<DeviceWorkspace title={mode === "perkey" ? "PER KEY" : "LIGHTING"}>
  {#snippet panel()}
    {#if error}
      <p class="error">{error}</p>
      <button class="wide" onclick={load}>Try again</button>
    {:else if !data}
      <p class="hint">Reading the keyboard…</p>
    {:else}
      {#if mode === "effects"}
        <label class="field">
          <span class="label">Effect</span>
          <select value={data.lighting.effect} disabled={busy} onchange={(e) => pickEffect(Number(e.currentTarget.value))}>
            {#if custom}
              <option value={PER_KEY} disabled>Per key</option>
            {/if}
            {#each effects as fx (fx.id)}
              <option value={fx.id}>{fx.name}</option>
            {/each}
          </select>
        </label>
        {#if soundOn}
          <p class="hint">The keyboard is following the sound. Pick an effect to stop it.</p>
        {:else if custom}
          <p class="hint">The keyboard shows the colours from the Per key tab. Pick an effect to switch to it.</p>
        {/if}
      {:else if !custom}
        <p class="hint">The keyboard is running an effect from the Lighting tab. Paint a key, or turn per-key colours on.</p>
        <button class="wide accent" disabled={busy} onclick={() => pickEffect(PER_KEY)}>Use per-key colours</button>
      {/if}
      {#if mode === "perkey"}
        {#if custom}
        <Slider
          label="Brightness"
          min={0}
          max={data.maxBrightness}
          bind:value={brightness}
          disabled={busy}
          onchange={(v) => send({ brightness: v })}
        />
        {/if}
        <span class="label">Brush</span>
        <ColorPicker value={color} onchange={(hex: string) => (color = hex)} />
        <div class="buttons">
          <button class="wide" disabled={busy} onclick={() => fill(color)}>Fill all</button>
          <button class="wide" disabled={busy} onclick={() => fill(null)}>Clear</button>
        </div>
        <p class="hint">Click or drag over the keys to paint them. Each profile keeps its own colours.</p>
      {/if}

      {#if mode === "effects" && sound}
        <div class="row">
          <span class="label">React to sound</span>
          <Toggle
            checked={soundOn}
            disabled={soundBusy || !sound.wired}
            onchange={(on: boolean) => saveSound({ enabled: on })}
          />
        </div>
        {#if !sound.wired}
          <p class="hint">Needs the USB cable: over the 2.4 GHz receiver the keys can't keep up with the music.</p>
        {:else if soundOn}
          {@const st = sound.settings}
          <span class="label">Style</span>
          <div class="styles">
            {#each STYLES as [id, name] (id)}
              <button class="wide" class:accent={st.style === id} onclick={() => saveSound({ style: id })}>{name}</button>
            {/each}
          </div>
          <p class="hint">{STYLE_HINTS[st.style]}</p>

          <label class="field">
            <span class="label">Colours</span>
            <select value={st.colourMode} onchange={(e) => saveSound({ colourMode: e.currentTarget.value as AulaSoundSettings["colourMode"] })}>
              {#each COLOUR_MODES as [id, name] (id)}
                <option value={id}>{name}</option>
              {/each}
            </select>
          </label>
          {#if st.colourMode === "bands" || st.colourMode === "single"}
            <div class="swatches">
              {#each st.colourMode === "single" ? [["low", "Colour"]] : [["low", "Bass"], ["mid", "Mids"], ["high", "Treble"]] as [key, name] (key)}
                <label class="swatch">
                  <input
                    type="color"
                    value={st[key as "low" | "mid" | "high"]}
                    oninput={(e) => saveSound({ [key]: e.currentTarget.value }, 200)}
                  />
                  <span>{name}</span>
                </label>
              {/each}
            </div>
          {/if}

          <Slider label="Sensitivity" min={0} max={100} value={st.sensitivity} suffix="%" oninput={(v) => saveSound({ sensitivity: v }, 150)} />
          <Slider label="Brightness" min={5} max={100} value={st.brightness} suffix="%" oninput={(v) => saveSound({ brightness: v }, 150)} />
          <Slider label="Fall speed" min={0} max={100} value={st.decay} suffix="%" oninput={(v) => saveSound({ decay: v }, 150)} />

          {#if st.style === "bars" || st.style === "meter"}
            <div class="row">
              <span class="label">Peak markers</span>
              <Toggle checked={st.peaks} onchange={(on: boolean) => saveSound({ peaks: on })} />
            </div>
          {/if}
          {#if st.style === "bars"}
            <div class="row">
              <span class="label">Mirrored</span>
              <Toggle checked={st.mirror} onchange={(on: boolean) => saveSound({ mirror: on })} />
            </div>
          {/if}
          <div class="row">
            <span class="label">Background</span>
            <div class="bg">
              {#if st.background}
                <input type="color" value={st.background} oninput={(e) => saveSound({ background: e.currentTarget.value }, 200)} />
              {/if}
              <Toggle checked={!!st.background} onchange={(on: boolean) => saveSound({ background: on ? "#101018" : null })} />
            </div>
          </div>
          <p class="hint">Follows whatever is playing. Turning it off puts the profile's lighting back.</p>
        {/if}
      {/if}

      {#if mode === "effects" && !off && !custom && !soundOn}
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
    {#if mode === "perkey" && data}
      <!-- svelte-ignore a11y_no_static_element_interactions -->
      <div class="stage" onpointerup={() => (painting = false)} onpointerleave={() => (painting = false)}>
        <div class="board">
          {#each data.layout as row, r (r)}
            <div class="krow">
              {#each row as key, i (i)}
                {#if key.led === null && key.label === ""}
                  <span class="gap" style:--w={key.width}></span>
                {:else}
                  <button
                    class="key"
                    class:dark={key.led === null || !keys[key.led]}
                    style:--w={key.width}
                    style:--c={key.led !== null && keys[key.led] ? rgbToHex(keys[key.led]) : "transparent"}
                    disabled={key.led === null}
                    title={key.label}
                    onpointerdown={(e) => {
                      e.preventDefault();
                      painting = true;
                      paint(key.led);
                    }}
                    onpointerenter={() => painting && paint(key.led)}
                  >{key.label}</button>
                {/if}
              {/each}
            </div>
          {/each}
        </div>
        <p class="hint">{custom ? "Per-key colours on" : "Paint a key to switch the keyboard to these colours"}</p>
      </div>
    {:else}
    <div class="stage">
      <div class="glow" style:--glow={off ? "transparent" : data?.lighting.rainbow ? "conic-gradient(red, yellow, lime, cyan, blue, magenta, red)" : color}></div>
      <p class="name">{device.name}</p>
      {#if data}
        <p class="hint">{soundOn ? "Reacting to sound" : activeEffect?.name ?? (custom ? "Custom (per key)" : "Unknown effect")}</p>
      {/if}
    </div>
    {/if}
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

  .wide.accent {
    border-color: var(--accent);
    background: var(--accent);
    color: #fff;
  }

  .buttons {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .styles {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 6px;
  }

  .styles .wide {
    padding: 0 4px;
    font-size: 11px;
  }

  .bg {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .bg input {
    width: 34px;
    height: 24px;
    padding: 0;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: none;
    cursor: pointer;
  }

  .swatches {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
  }

  .swatch {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-dimmer);
  }

  .swatch input {
    width: 100%;
    height: 30px;
    padding: 0;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: none;
    cursor: pointer;
  }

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
    opacity: 0.5;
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
