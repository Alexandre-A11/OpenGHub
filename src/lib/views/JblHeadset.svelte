<script lang="ts">
  /**
   * A JBL Quantum headset: noise control, spatial sound, sidetone and lights,
   * plus what the headset reports (battery, microphone, game/chat dial). The
   * settings live on the headset; every change is read back, so the page
   * shows what the headset took, not what was asked. The device list is
   * re-read every few seconds, which keeps this page in step with the
   * buttons on the headset.
   */
  import * as api from "$lib/api";
  import DeviceArt from "$lib/components/DeviceArt.svelte";
  import DeviceWorkspace from "$lib/components/DeviceWorkspace.svelte";
  import Segmented from "$lib/components/Segmented.svelte";
  import Slider from "$lib/components/Slider.svelte";
  import Toggle from "$lib/components/Toggle.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import type { Device, JblAnc, JblChange, JblSpatial, JblStatus } from "$lib/types";

  interface Props {
    device: Device;
  }
  let { device }: Props = $props();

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

<DeviceWorkspace title="HEADSET">
  {#snippet panel()}
    {#if !status}
      <p class="hint">Reading the headset…</p>
    {:else if !online}
      <p class="hint">The headset is off or out of range. Switch it on; this page fills in by itself.</p>
    {:else}
      <div class="group">
        <span class="label">Noise control</span>
        {#if status.anc}
          <Segmented value={status.anc} options={ancOptions} disabled={busy} onselect={(v) => send({ anc: v })} />
        {/if}
        <p class="hint">TalkThru lets in the sound around you through the microphones.</p>
      </div>

      <div class="group">
        <span class="label">Spatial sound</span>
        {#if status.spatial}
          <Segmented
            value={status.spatial}
            options={spatialOptions}
            disabled={busy}
            onselect={(v) => send({ spatial: v })}
          />
        {/if}
        <p class="hint">Done on the headset. Head tracking keeps the sound in place as you turn your head.</p>
      </div>

      {#if status.sidetone != null}
        <Slider
          label="Sidetone: {sidetoneNames[sidetone]}"
          min={0}
          max={3}
          bind:value={sidetone}
          disabled={busy}
          onchange={(v) => send({ sidetone: v })}
        />
        <p class="hint">How much of your own voice you hear while talking.</p>
      {/if}

      {#if status.lights != null}
        <div class="row">
          <span class="label">Lights</span>
          <Toggle checked={status.lights} disabled={busy} onchange={(on: boolean) => send({ lights: on })} />
        </div>
      {/if}
    {/if}
  {/snippet}

  {#snippet stage()}
    <div class="stage">
      <div class="art"><DeviceArt kind="headset" glow={online && status?.lights ? "#ff6a00" : null} /></div>
      <p class="name">{device.name}</p>
      {#if status && online}
        <dl class="facts">
          {#if status.battery != null}
            <div><dt>Battery</dt><dd>{status.battery}%</dd></div>
          {/if}
          {#if status.micActive != null}
            <div><dt>Microphone</dt><dd>{status.micActive ? "On" : "Muted or raised"}</dd></div>
          {/if}
          {#if gameShare != null}
            <div class="dial">
              <dt>Game / chat</dt>
              <dd>
                <span class="end">Chat</span>
                <span class="bar"><span class="fill" style:width="{gameShare}%"></span></span>
                <span class="end">Game</span>
              </dd>
            </div>
          {/if}
          {#if status.firmware.length}
            <div><dt>Firmware</dt><dd>{status.firmware.join(" · ")}</dd></div>
          {/if}
        </dl>
      {:else if status}
        <p class="hint">Headset off</p>
      {/if}
    </div>
  {/snippet}
</DeviceWorkspace>

<style>
  .group {
    display: flex;
    flex-direction: column;
    gap: 8px;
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
    min-width: min(80%, 420px);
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
    width: 140px;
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
