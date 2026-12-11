<script lang="ts">
  /** Dashboard — the device grid that G HUB opens on. */
  import { t } from "$lib/i18n.svelte";
  import * as api from "$lib/api";
  import DeviceCard from "$lib/components/DeviceCard.svelte";
  import DeviceNotice from "$lib/components/DeviceNotice.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { zoneGlowsFor } from "$lib/device-ui";
  import { configStore } from "$lib/stores/config.svelte";
  import { deviceStore } from "$lib/stores/devices.svelte";
  import { ui } from "$lib/stores/ui.svelte";

  let refreshing = $state(false);

  // The cards need each zone's HID++ location name to place its glow. That
  // comes from the device, so learn it once per device and cache it in the
  // profile — after that the dashboard never touches the hardware for it.
  const learned = new Set<string>();
  $effect(() => {
    for (const d of deviceStore.devices) {
      if (!d.capabilities.lighting || !d.online || learned.has(d.id)) continue;
      const profile = configStore.deviceProfile(d.id);
      if ((profile.zoneNames ?? []).length > 0) {
        learned.add(d.id);
        continue;
      }
      learned.add(d.id);
      api
        .getLightingZones(d.id)
        .then((zones) =>
          configStore.saveDeviceProfile(d.id, {
            ...configStore.deviceProfile(d.id),
            zoneNames: zones.map((z) => z.locationName),
          }),
        )
        .catch(() => learned.delete(d.id));
    }
  });

  /** Devices with a `receiver` kind are dongles, not something to configure. */
  const visible = $derived(deviceStore.devices.filter((d) => d.kind !== "receiver"));

  function glowFor(deviceId: string) {
    const lighting = configStore.deviceProfile(deviceId).lighting;
    if (!lighting || lighting.effect === "off") return null;
    return lighting.color;
  }

  function brightnessFor(deviceId: string) {
    return configStore.deviceProfile(deviceId).lighting?.brightness ?? 100;
  }

  async function refresh() {
    if (refreshing) return;
    refreshing = true;
    try {
      await deviceStore.load(true);
      if (deviceStore.error) {
        ui.toast(deviceStore.error, "error", 6000);
      } else {
        ui.toast(t("Found {n} device(s).", { n: visible.length }), "success");
      }
    } catch (e) {
      ui.toast(api.errorMessage(e), "error");
    } finally {
      refreshing = false;
    }
  }
</script>

<div class="page">
  <DeviceNotice reason={deviceStore.emptyReason} demo={deviceStore.demo} onrescan={refresh} />

  <div class="toolbar">
    <h1>{t("Devices")} <span>{visible.length}</span></h1>
    <button class="tool" disabled={refreshing} title={t("Rescan devices")} class:spinning={refreshing} onclick={refresh} aria-label={t("Rescan devices")}>
      <Icon name="refresh" size={17} />
    </button>
    <!-- G HUB's view switch: a pill with grid on the left, list on the right. -->
    <div class="views" role="group" aria-label={t("Layout")}>
      <button
        class="view"
        aria-pressed={ui.view === "grid"}
        class:active={ui.view === "grid"}
        onclick={() => ui.setView("grid")}
        aria-label={t("Grid view")}
      >
        <Icon name="grid" size={17} />
      </button>
      <span class="divider"></span>
      <button
        class="view"
        aria-pressed={ui.view === "list"}
        class:active={ui.view === "list"}
        onclick={() => ui.setView("list")}
        aria-label={t("List view")}
      >
        <Icon name="list" size={17} />
      </button>
    </div>
  </div>

  {#if deviceStore.loading && visible.length === 0}
    <div class="grid">
      {#each Array(4) as _}
        <div class="skeleton"></div>
      {/each}
    </div>
  {:else if visible.length === 0}
    <div class="empty">
      <Icon name="device" size={38} strokeWidth={1.2} />
      <h2>{t("No devices detected")}</h2>
      <p>{t("Connect a supported device, then rescan.")}</p>
      <button class="primary" onclick={refresh}>{t("Rescan")}</button>
    </div>
  {:else}
    <div class:grid={ui.view === "grid"} class:rows={ui.view === "list"}>
      {#each visible as device (device.id)}
        <DeviceCard
          {device}
          compact={ui.view === "list"}
          glow={glowFor(device.id)}
          brightness={brightnessFor(device.id)}
          zones={zoneGlowsFor(configStore.deviceProfile(device.id))}
        />
      {/each}
    </div>
  {/if}
</div>

<style>
  .page {
    max-width: var(--content-max);
    margin: 0 auto;
    padding: 0 var(--content-pad) 40px;
    padding-top: 20px;
    width: 100%;
  }

  .toolbar {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 4px;
    height: 40px;
    margin-bottom: 18px;
  }

  h1 {
    margin-right: auto;
    font-size: 24px;
    letter-spacing: -0.6px;
  }

  h1 span {
    margin-left: 6px;
    color: var(--text-dimmer);
    font-size: 16px;
    font-variant-numeric: tabular-nums;
  }

  .views {
    display: flex;
    align-items: center;
    margin-left: 8px;
    padding: 3px;
    border-radius: var(--radius-lg);
    background: var(--surface);
  }

  .view {
    display: grid;
    place-items: center;
    width: 34px;
    height: 32px;
    border-radius: var(--radius);
    color: var(--text-dim);
    transition: color 120ms var(--ease), background 120ms var(--ease);
  }

  .view:hover {
    color: var(--text);
  }

  .view.active {
    color: var(--accent);
    background: var(--surface-2);
  }

  .divider {
    width: 1px;
    height: 18px;
    margin: 0 2px;
    background: var(--line-strong);
  }

  .tool {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    border-radius: var(--radius-sm);
    color: var(--text-dimmer);
    transition: color 120ms var(--ease), background 120ms var(--ease);
  }

  .tool:hover {
    color: var(--text);
    background: var(--surface-2);
  }

  .tool.spinning :global(svg) {
    animation: spin 900ms linear infinite;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 290px), 1fr));
    margin-inline: auto;
    gap: 16px;
  }

  .grid:has(> :only-child) {
    max-width: 480px;
  }

  .grid:has(> :nth-child(2):last-child) {
    max-width: 880px;
  }

  .skeleton {
    height: 395px;
    border-radius: var(--radius);
    background: linear-gradient(100deg, var(--surface) 30%, #232323 50%, var(--surface) 70%);
    background-size: 300% 100%;
    animation: shimmer 1.4s linear infinite;
  }

  .rows {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 90px 0;
    color: var(--text-dimmer);
    text-align: center;
  }

  .empty h2 {
    font-size: 18px;
    color: var(--text);
  }

  .empty p {
    font-size: 13px;
  }

  .primary {
    margin-top: 8px;
    padding: 9px 20px;
    border-radius: var(--radius-sm);
    background: var(--accent);
    color: #fff;
    font-size: 13px;
  }

  .primary:hover {
    background: var(--accent-hover);
  }

  @keyframes shimmer {
    to {
      background-position: -300% 0;
    }
  }

  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
