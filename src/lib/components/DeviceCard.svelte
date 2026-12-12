<script lang="ts">
  /** A dashboard tile: name, status row, artwork and the quick-action buttons. */
  import { t } from "$lib/i18n.svelte";
  import { goto } from "$app/navigation";
  import * as api from "$lib/api";
  import { deviceStore } from "$lib/stores/devices.svelte";
  import { artwork } from "$lib/stores/artwork.svelte";
  import { configStore } from "$lib/stores/config.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import type { Device } from "$lib/types";
  import { artworkIds, batteryIcon, batteryLabel, batteryValue, connectionIcon, connectionLabel, defaultTab, tabsFor } from "$lib/device-ui";
  import DeviceArt, { type ZoneGlow } from "./DeviceArt.svelte";
  import Icon from "./Icon.svelte";

  interface Props {
    device: Device;
    compact: boolean;
    /** Per-device lighting colour from the active profile, for the render's glow. */
    glow?: string | null;
    brightness?: number;
    /** Per-zone lighting; takes precedence over `glow` when present. */
    zones?: ZoneGlow[];
  }

  let { device, compact, glow = null, brightness = 100, zones = [] }: Props = $props();

  const tabs = $derived(tabsFor(device));
  const settings = $derived(tabs.find((tab) => tab.id === "settings"));
  const primary = $derived(defaultTab(device));
  const shortcut = $derived(
    device.capabilities.jbl
      ? tabs.find((tab) => tab.id === "equalizer")
      : tabs.find((tab) => tab.id !== primary && tab.id !== "settings"),
  );
  const connection = $derived(
    device.capabilities.aulaReceiver ? "2.4 GHz" :
    device.capabilities.jbl ? t("Dongle") : t(connectionLabel(device.connection)),
  );
  const actionLabel = $derived(device.capabilities.onboardMemory
    ? t("Toggle on-board memory mode") : t("Device settings"));
  const discharging = $derived(device.connection !== "wired" && device.battery?.status === "discharging");
  const settingsHref = $derived(`/device/${device.id}/settings`);
  let switching = $state(false);

  async function toggleOnboard() {
    if (!device.capabilities.onboardMemory) {
      goto(settingsHref);
      return;
    }
    if (switching) return;
    switching = true;
    const on = !device.onboardMode;
    try {
      const updated = await api.setOnboardMode(device.id, on);
      deviceStore.patch(updated);
      ui.toast(t(on ? "{name}: on-board memory mode on — the profile is stored on the device." : "{name}: on-board memory mode off.", { name: device.name }), "success", 3500);
    } catch (e) {
      ui.toast(api.errorMessage(e), "error", 6000);
    } finally {
      switching = false;
    }
  }

</script>

<article class="card" class:compact class:offline={!device.online}>
  <header>
    <h3>
      <a href="/device/{device.id}/{primary}">{device.name}</a>
    </h3>
    <div class="status">
      {#if !device.online}
        <span>{t("Offline")}</span>
      {:else}
        <Icon name={connectionIcon(device.connection)} size={16} strokeWidth={1.5} />
        <span>{connection}</span>
        {#if device.battery}
          <span
            class="battery"
            title={batteryLabel(device.battery)}
            class:low={discharging && (device.battery.chargeLevel ? device.battery.chargeLevel === 2 : device.battery.percentage <= configStore.settings.batteryWarning)}
            class:critical={discharging && (device.battery.chargeLevel ? device.battery.chargeLevel === 1 : device.battery.percentage <= configStore.settings.batteryCritical)}
          >
            <Icon name={batteryIcon(device.battery)} size={16} strokeWidth={1.5} />
            {batteryValue(device.battery)}
          </span>
        {/if}
      {/if}
    </div>
    {#if device.online}
      <p class="profile">
        {#if device.onboardMode}
          {t("On-board memory mode")}
        {:else if configStore.active}
          {t("Active profile: {name}", { name: configStore.active.name })}
        {/if}
      </p>
    {/if}
  </header>

  <div class="art" class:keyboard={device.kind === "keyboard"}>
    <DeviceArt
      class={device.capabilities.aula ? "aula-photo" : ""}
      thumbnail={device.capabilities.aula ? artwork.aulaPhoto : undefined}
      kind={device.kind}
      productIds={artworkIds(device)}
      zoneProductIds={artworkIds(device)}
      variant="thumb"
      {zones}
      {glow}
      {brightness}
    />
  </div>

  {#if device.lastError}
    <p class="err" title={device.lastError}>
      <Icon name="alert" size={12} />
      {device.lastError}
    </p>
  {/if}

  <footer>
    {#if device.online && device.dpi}
      <a class="dpi" href="/device/{device.id}/sensitivity">{device.dpi.current} DPI</a>
    {/if}
    {#if shortcut && device.online}
      <a class="shortcut" href="/device/{device.id}/{shortcut.id}">
        <Icon name={shortcut.icon} size={17} />
        {t(shortcut.label)}
      </a>
    {/if}
    {#if settings || device.capabilities.onboardMemory}
      <button
        class="action"
        class:on={device.onboardMode === true}
        title={actionLabel}
        aria-label={actionLabel}
        aria-pressed={device.capabilities.onboardMemory ? !!device.onboardMode : undefined}
        disabled={switching}
        onclick={toggleOnboard}
      >
        <Icon name={device.capabilities.onboardMemory ? (device.onboardMode ? "chip" : "onboardOff") : "gear"} size={20} strokeWidth={1.6} />
      </button>
    {/if}
  </footer>
</article>

<style>
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    height: clamp(360px, 48vh, 430px);
    padding: 20px;
    border: 1px solid transparent;
    border-radius: var(--radius-lg);
    background: var(--surface);
    cursor: pointer;
    transition:
      background 140ms var(--ease),
      border-color 140ms var(--ease),
      transform 140ms var(--ease);
  }

  .card:hover {
    background: var(--surface-hover);
    border-color: var(--line-strong);
  }

  .card:has(h3 a:active) {
    transform: scale(0.995);
  }

  .card.offline {
    opacity: 0.62;
  }

  header {
    flex: none;
  }

  h3 {
    overflow-wrap: anywhere;
    font-size: 19px;
    font-weight: 700;
    letter-spacing: -0.02em;
    margin-bottom: 8px;
  }

  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    min-height: 18px;
    font-size: 13px;
    color: var(--text-dim);
  }

  .profile {
    margin-top: 6px;
    font-size: 12px;
    color: var(--text-dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .battery {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: auto;
    font-variant-numeric: tabular-nums;
    font-size: 14px;
    letter-spacing: 0.02em;
    color: var(--text-dim);
    font-weight: bold;
  }

  .battery.low {
    color: var(--warning);
  }

  .battery.critical {
    color: var(--danger);
  }

  .art {
    pointer-events: none;
    flex: 1;
    min-height: 0;
    padding: 12px 6px;
    overflow: hidden;
  }

  .card:not(.compact) .keyboard {
    margin-inline: -16px;
    padding: 0;
  }

  .keyboard :global(.photo) {
    padding: 0;
  }

  .art :global(.photo-wrap) {
    background: radial-gradient(ellipse closest-side, #ffffff0d, transparent);
  }

  .err {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 6px;
    font-size: 11px;
    color: var(--warning);
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  footer {
    flex: none;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
    border-top: 1px solid var(--line);
    padding-top: 12px;
    min-height: 28px;
  }

  .action {
    margin-left: auto;
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border-radius: var(--radius);
    background: var(--surface-2);
    color: var(--text-dim);
    transition:
      background 120ms var(--ease),
      color 120ms var(--ease);
  }

  .action:hover {
    background: var(--surface-3);
    color: var(--text);
  }

  .action.on {
    background: var(--accent);
    color: #fff;
  }

  h3 a {
    color: var(--text);
  }

  h3 a::after {
    content: "";
    position: absolute;
    inset: 0;
    border-radius: var(--radius-lg);
  }

  h3 a:focus-visible::after {
    outline: 2px solid var(--accent);
  }

  footer a, .action {
    position: relative;
  }

  footer a {
    display: inline-flex;
    gap: 6px;
    align-items: center;
    min-height: 36px;
    font-size: 13px;
    color: var(--text-dim);
  }

  .dpi {
    color: var(--accent);
    font-weight: 700;
    margin-right: auto;
  }

  footer a:hover {
    color: var(--text);
  }

  .compact {
    flex-direction: row;
    align-items: center;
    gap: 24px;
    height: auto;
    min-height: 120px;
    padding: 12px 24px;
  }

  .compact header {
    flex: 1;
    min-width: 0;
  }

  .compact .art {
    order: -1;
    flex: 0 0 112px;
    min-height: 0;
    height: 96px;
    padding: 0;
  }

  .compact .keyboard {
    flex-basis: 158px;
  }

  .compact .battery {
    margin-left: 12px;
  }

  .compact footer {
    margin-left: auto;
    padding: 0;
    border: 0;
    gap: 20px;
  }
</style>
