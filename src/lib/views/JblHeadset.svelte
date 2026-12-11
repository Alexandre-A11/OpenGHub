<script lang="ts">
  /**
   * A JBL Quantum headset, split over the rail like the other devices: the
   * controls (noise, spatial sound, sidetone), the lighting, the equalizer,
   * and what the headset reports (battery, microphone, game/chat dial). The
   * settings live on the headset; every change is read back, so the page
   * shows what the headset took, not what was asked. The device list is
   * re-read every few seconds, which keeps this page in step with the
   * buttons on the headset.
   */
  import { t } from "$lib/i18n.svelte";
  import * as api from "$lib/api";
  import ColorPicker, { hexToRgb, rgbToHex } from "$lib/components/ColorPicker.svelte";
  import DeviceArt from "$lib/components/DeviceArt.svelte";
  import DeviceWorkspace from "$lib/components/DeviceWorkspace.svelte";
  import EqCurve from "$lib/components/EqCurve.svelte";
  import Segmented from "$lib/components/Segmented.svelte";
  import Slider from "$lib/components/Slider.svelte";
  import Toggle from "$lib/components/Toggle.svelte";
  import { configStore } from "$lib/stores/config.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import type {
    Device,
    EqSettings,
    EqualizerPayload,
    JblAnc,
    JblChange,
    JblLighting,
    JblLightingPayload,
    JblSpatial,
    JblStatus,
    JblZone,
  } from "$lib/types";

  type Section = "headset" | "lighting" | "equalizer" | "settings";
  interface Props {
    device: Device;
    /** Which rail section to show; the headset's pages share their state. */
    section?: Section;
  }
  let { device, section = "headset" }: Props = $props();

  const titles: Record<Section, string> = {
    headset: "HEADSET",
    lighting: "LIGHTING",
    equalizer: "EQUALIZER",
    settings: "SETTINGS",
  };

  let status = $state<JblStatus | null>(null);
  let busy = $state(false);
  let sidetone = $state(0);

  const ancOptions: { value: JblAnc; label: string }[] = [
    { value: "off", label: "Off" },
    { value: "on", label: "Noise cancelling" },
    { value: "talkthru", label: "TalkThru" },
  ];
  const spatialOptions: { value: JblSpatial; label: string }[] = [
    { value: "off", label: "Off" },
    { value: "fixed", label: "Fixed" },
    { value: "headtracking", label: "Head tracking" },
  ];
  const sidetoneNames = ["Off", "Low", "Medium", "High"];

  const online = $derived(status?.connected ?? false);
  /** Dial position as the share of game audio, 0-100. */
  const gameShare = $derived(status?.dial == null ? null : Math.round((status.dial / 16) * 100));

  // Lighting: the headset cannot report it, so this edits the app's copy and
  // sends it whole. Each send switches the lights off and on, so edits are
  // gathered for a moment and sent once.
  let lightingInfo = $state<JblLightingPayload | null>(null);
  let lighting = $state<JblLighting | null>(null);
  let zone = $state<JblZone>("ring");
  let selected = $state(0);
  let lightingTimer: ReturnType<typeof setTimeout> | undefined;

  const zoneOptions: { value: JblZone; label: string }[] = [
    { value: "logo", label: "Logo" },
    { value: "ring", label: "Ring" },
  ];
  const current = $derived(lighting ? lighting[zone] : null);
  const effects = $derived(lightingInfo?.effects.filter((e) => zone === "ring" || !e.ringOnly) ?? []);
  const solid = $derived(current?.effect === 1);

  async function loadLighting() {
    try {
      // Clone the reply before it becomes reactive state: a state proxy
      // cannot be cloned.
      const info = await api.jblGetLighting(device.id);
      lighting = structuredClone(info.lighting);
      lightingInfo = info;
    } catch (e) {
      ui.toast(api.errorMessage(e), "error");
    }
  }

  function sendLighting(delay = 500) {
    clearTimeout(lightingTimer);
    lightingTimer = setTimeout(async () => {
      if (!lighting) return;
      try {
        lightingInfo = await api.jblSetLighting(device.id, $state.snapshot(lighting));
      } catch (e) {
        ui.toast(api.errorMessage(e), "error");
      }
    }, delay);
  }

  function pickZone(next: JblZone) {
    zone = next;
    selected = 0;
  }

  function pickEffect(id: number) {
    if (!current) return;
    current.effect = id;
    sendLighting(0);
  }

  function pickColour(hex: string) {
    if (!current) return;
    current.colours[selected] = hexToRgb(hex);
    sendLighting();
  }

  function addColour() {
    if (!current || !lightingInfo || current.colours.length >= lightingInfo.maxColours) return;
    current.colours.push([...current.colours[selected]]);
    selected = current.colours.length - 1;
    sendLighting();
  }

  function removeColour() {
    if (!current || current.colours.length <= 1) return;
    current.colours.splice(selected, 1);
    selected = Math.max(0, selected - 1);
    sendLighting();
  }

  // Lighting and equalizer belong to the active profile: reload them when
  // it changes (a game starting, or a pick in the profile list).
  $effect(() => {
    void device.id;
    void configStore.activeProfileId;
    void loadLighting();
    return () => clearTimeout(lightingTimer);
  });

  // Equalizer: done by PipeWire on this PC, not by the headset. Band moves
  // retune it live, so they are only gathered briefly.
  let eqInfo = $state<EqualizerPayload | null>(null);
  let eq = $state<EqSettings | null>(null);
  let eqBusy = $state(false);
  let eqTimer: ReturnType<typeof setTimeout> | undefined;

  const bandLabel = (hz: number) => (hz >= 1000 ? `${hz / 1000} kHz` : `${hz} Hz`);

  async function loadEqualizer() {
    try {
      const info = await api.jblGetEqualizer(device.id);
      eq = structuredClone(info.settings);
      eqInfo = info;
    } catch (e) {
      ui.toast(api.errorMessage(e), "error");
    }
  }

  function sendEqualizer(delay = 120) {
    clearTimeout(eqTimer);
    eqTimer = setTimeout(async () => {
      if (!eq) return;
      eqBusy = true;
      try {
        const info = await api.jblSetEqualizer(device.id, $state.snapshot(eq));
        eqInfo = info;
      } catch (e) {
        ui.toast(api.errorMessage(e), "error");
        await loadEqualizer();
      } finally {
        eqBusy = false;
      }
    }, delay);
  }

  function pickPreset(id: string) {
    const preset = eqInfo?.presets.find((p) => p.id === id);
    if (!eq || !preset) return;
    eq.preset = id;
    eq.gains = [...preset.gains];
    sendEqualizer(0);
  }

  function moveBand() {
    if (!eq) return;
    eq.preset = "custom";
    sendEqualizer();
  }

  $effect(() => {
    void device.id;
    void configStore.activeProfileId;
    void loadEqualizer();
    return () => clearTimeout(eqTimer);
  });

  // The stage's picture of the lights. The headset renders its effects itself,
  // so on the lighting page this only gives their character: steady, breathing,
  // or stepping through the chosen colours at the chosen speed.
  let clock = $state(0);
  $effect(() => {
    if (section !== "lighting" || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
    let frame = requestAnimationFrame(function tick(ms) {
      clock = ms / 1000;
      frame = requestAnimationFrame(tick);
    });
    return () => cancelAnimationFrame(frame);
  });

  const shown = $derived(lighting ? (section === "lighting" ? lighting[zone] : lighting.ring) : null);
  const lit = $derived(online && !!status?.lights && !!shown);
  const glowColour = $derived.by(() => {
    if (!lit || !shown) return null;
    const cols = shown.colours;
    if (section !== "lighting" || shown.effect === 1 || cols.length === 1) return rgbToHex(...cols[0]);
    const rate = 0.2 + (shown.speed / 100) * 1.2;
    return rgbToHex(...cols[Math.floor(clock * rate) % cols.length]);
  });
  const glowLevel = $derived.by(() => {
    if (!shown) return 100;
    if (shown.effect === 1) return shown.brightness;
    if (section === "lighting" && shown.effect === 0) {
      const rate = 0.2 + (shown.speed / 100) * 1.2;
      return Math.round(50 - 50 * Math.cos(clock * rate * 2 * Math.PI));
    }
    return 100;
  });

  function take(next: JblStatus) {
    status = next;
    if (next.sidetone != null) sidetone = next.sidetone;
  }

  // Follow the device list, which is re-read every few seconds, unless a
  // change of ours is still on its way.
  $effect(() => {
    const next = device.jblStatus;
    if (next && !busy) take(next);
  });

  async function send(change: JblChange) {
    busy = true;
    try {
      take(await api.jblApply(device.id, change));
    } catch (e) {
      ui.toast(api.errorMessage(e), "error");
    } finally {
      busy = false;
    }
  }
</script>

<DeviceWorkspace title={t(titles[section])} fullStage>
  {#snippet panel()}
    {#if !status}
      <p class="hint">{t("Reading the headset…")}</p>
    {:else if !online && section !== "equalizer"}
      <p class="hint">{t("The headset is off or out of range. Switch it on; this page fills in by itself.")}</p>
    {:else if section === "headset"}
      <div class="group">
        <span class="label">{t("Noise control")}</span>
        {#if status.anc}
          <Segmented value={status.anc} options={ancOptions} disabled={busy} onselect={(v) => send({ anc: v })} />
        {/if}
        <p class="hint">{t("TalkThru lets in the sound around you through the microphones.")}</p>
      </div>

      <div class="group">
        <span class="label">{t("Spatial sound")}</span>
        {#if status.spatial}
          <Segmented
            value={status.spatial}
            options={spatialOptions}
            disabled={busy}
            onselect={(v) => send({ spatial: v })}
          />
        {/if}
        <p class="hint">{t("Done on the headset. Head tracking keeps the sound in place as you turn your head.")}</p>
      </div>

      {#if status.sidetone != null}
        <div class="group">
          <Slider
            label={t("Sidetone: {level}", { level: t(sidetoneNames[sidetone]) })}
            min={0}
            max={3}
            bind:value={sidetone}
            disabled={busy}
            onchange={(v) => send({ sidetone: v })}
          />
          <p class="hint">{t("How much of your own voice you hear while talking.")}</p>
        </div>
      {/if}
    {:else if section === "lighting"}
      {#if status.lights != null}
        <div class="row">
          <span class="label">{t("Lights")}</span>
          <Toggle checked={status.lights} disabled={busy} onchange={(on: boolean) => send({ lights: on })} />
        </div>
      {/if}

      {#if current && lightingInfo}
        <div class="group">
          <span class="label">{t("Zone")}</span>
          <Segmented value={zone} options={zoneOptions} onselect={pickZone} />
        </div>
        <label class="field">
          <span class="label">{t("Effect")}</span>
          <select value={current.effect} onchange={(e) => pickEffect(Number(e.currentTarget.value))}>
            {#each effects as fx (fx.id)}
              <option value={fx.id}>{t(fx.name)}</option>
            {/each}
          </select>
        </label>

        <div class="group">
          <span class="label">{t("Colours")}</span>
          <div class="swatches">
            {#each current.colours as [r, g, b], i (i)}
              <button
                class="swatch"
                class:active={i === selected}
                style:background={rgbToHex(r, g, b)}
                aria-label={t("Colour {n}", { n: i + 1 })}
                onclick={() => (selected = i)}
              ></button>
            {/each}
            {#if current.colours.length < lightingInfo.maxColours}
              <button class="swatch add" aria-label={t("Add a colour")} onclick={addColour}>+</button>
            {/if}
            {#if current.colours.length > 1}
              <button class="swatch add" aria-label={t("Remove this colour")} onclick={removeColour}>−</button>
            {/if}
          </div>
          <ColorPicker
            value={rgbToHex(...(current.colours[selected] ?? current.colours[0]))}
            onchange={pickColour}
          />
        </div>

        {#if solid}
          <Slider
            label={t("Brightness")}
            min={0}
            max={100}
            bind:value={current.brightness}
            onchange={() => sendLighting(0)}
          />
        {:else}
          <Slider label={t("Speed")} min={25} max={100} bind:value={current.speed} onchange={() => sendLighting(0)} />
        {/if}
        <p class="hint">
          {t("The headset forgets its lighting when switched off; OpenGHub sends it again when it comes back.")}
        </p>
      {/if}
    {:else if section === "equalizer"}
      {#if eq && eqInfo}
        <div class="row">
          <span class="label">{t("Equalizer")}</span>
          <Toggle
            checked={eq.enabled}
            disabled={eqBusy}
            onchange={(on: boolean) => {
              if (eq) eq.enabled = on;
              sendEqualizer(0);
            }}
          />
        </div>
        <label class="field">
          <span class="label">{t("Preset")}</span>
          <select value={eq.preset} disabled={!eq.enabled} onchange={(e) => pickPreset(e.currentTarget.value)}>
            {#if eq.preset === "custom"}
              <option value="custom">{t("Custom")}</option>
            {/if}
            <optgroup label={t("Games and films")}>
              {#each eqInfo.presets.filter((p) => p.group !== "music") as p (p.id)}
                <option value={p.id}>{p.name}</option>
              {/each}
            </optgroup>
            <optgroup label={t("Music")}>
              {#each eqInfo.presets.filter((p) => p.group === "music") as p (p.id)}
                <option value={p.id}>{p.name}</option>
              {/each}
            </optgroup>
          </select>
        </label>
        <p class="hint">{t("Drag the points on the curve, or focus one and use the arrow keys.")}</p>
        {#if eq.enabled}
          <p class="hint">
            {t("Done on this PC: sound sent to the “")}{device.name} {t("(EQ)” output is equalized on its way to the headset. If the headset was your default output, the EQ output takes its place while the equalizer is on.")}
          </p>
        {:else}
          <p class="hint">{t("Adds a “")}{device.name} {t("(EQ)” output that equalizes the sound on its way to the headset.")}</p>
        {/if}
      {:else}
        <p class="hint">{t("Reading the equalizer…")}</p>
      {/if}
    {:else}
      <dl class="facts">
        <div><dt>{t("Connection")}</dt><dd>{t(online ? "Dongle" : "Headset off")}</dd></div>
        {#if status.battery != null}
          <div><dt>{t("Battery")}</dt><dd>{status.battery}%</dd></div>
        {/if}
        {#if status.micActive != null}
          <div><dt>{t("Microphone")}</dt><dd>{t(status.micActive ? "On" : "Muted or raised")}</dd></div>
        {/if}
        {#if gameShare != null}
          <div class="dial">
            <dt>{t("Game / chat")}</dt>
            <dd>
              <span class="end">{t("Chat")}</span>
              <span class="bar"><span class="fill" style:width="{gameShare}%"></span></span>
              <span class="end">{t("Game")}</span>
            </dd>
          </div>
        {/if}
        {#if status.firmware.length}
          <div><dt>{t("Firmware")}</dt><dd>{status.firmware.join(" · ")}</dd></div>
        {/if}
      </dl>
      <p class="hint">{t("The dial and the microphone follow the headset's own controls.")}</p>
    {/if}
  {/snippet}

  {#snippet stage()}
    {#if section === "equalizer" && eq && eqInfo}
      <div class="eq-stage">
        <EqCurve
          bands={eqInfo.bands}
          bind:gains={eq.gains}
          max={eqInfo.maxGain}
          disabled={!eq.enabled || eqBusy}
          oninput={moveBand}
        />
        {#if !eq.enabled}
          <p class="hint">{t("Switch the equalizer on to shape the sound.")}</p>
        {/if}
      </div>
    {:else}
      <div class="stage">
        <div class="art">
          <DeviceArt kind="headset" glow={glowColour} brightness={glowLevel} />
        </div>
        <p class="name">{device.name}</p>
        {#if status && online}
          {#if status.battery != null}
            <p class="battery">{t("Battery")} · {status.battery}%</p>
          {/if}
        {:else if status}
          <p class="hint">{t("Headset off")}</p>
        {/if}
      </div>
    {/if}
  {/snippet}
</DeviceWorkspace>

<style>
  .group {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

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

  .swatches {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .swatch {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 2px solid var(--line-strong);
  }

  .swatch.active {
    border-color: var(--text, #fff);
  }

  .swatch.add {
    display: grid;
    place-items: center;
    font-size: 16px;
    line-height: 1;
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

  /* A segmented control keeps its own width rather than the panel's. */
  .group :global(.segmented) {
    max-width: 100%;
    flex-wrap: wrap;
    align-self: flex-start;
  }

  .group :global(.segment) {
    white-space: normal;
    flex: 1 1 auto;
  }

  .eq-stage {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 12px;
    width: 100%;
  }

  .battery {
    font-size: 13px;
    color: var(--text-dim);
    font-variant-numeric: tabular-nums;
  }

  .stage {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 14px;
    height: 100%;
  }

  .art {
    width: min(50%, 320px);
  }

  .name {
    font-size: 15px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  .facts {
    display: grid;
    gap: 8px;
    width: 100%;
    margin: 0;
  }

  .facts > div {
    display: flex;
    justify-content: space-between;
    gap: 16px;
    font-size: 13px;
  }

  dt {
    color: var(--text-dimmer);
  }

  dd {
    margin: 0;
    font-variant-numeric: tabular-nums;
  }

  .dial dd {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .end {
    font-size: 11px;
    color: var(--text-dimmer);
  }

  .bar {
    position: relative;
    width: 80px;
    height: 6px;
    border-radius: 3px;
    background: var(--line-strong);
    overflow: hidden;
  }

  .fill {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--accent, #00b4ff);
  }
</style>
