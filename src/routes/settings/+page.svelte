<script lang="ts">
  /** Application settings and Linux-specific setup notes. */
  import { i18n, t, type Language } from "$lib/i18n.svelte";
  import { page } from "$app/state";
  import { batteryLabel, batteryValue, kindIcon } from "$lib/device-ui";
  import { onMount } from "svelte";
  import * as api from "$lib/api";
  import Icon from "$lib/components/Icon.svelte";
  import BatteryHistory from "$lib/components/BatteryHistory.svelte";
  import Slider from "$lib/components/Slider.svelte";
  import Toggle from "$lib/components/Toggle.svelte";
  import { artwork } from "$lib/stores/artwork.svelte";
  import { configStore } from "$lib/stores/config.svelte";
  import { deviceStore } from "$lib/stores/devices.svelte";
  import { ui } from "$lib/stores/ui.svelte";

  const sections = [
    { id: "general", label: "General", icon: "gear" },
    { id: "battery", label: "Battery", icon: "battery" },
    { id: "artwork", label: "Device artwork", icon: "image" },
    { id: "community", label: "Community", icon: "user" },
    { id: "ghub", label: "Logitech G HUB", icon: "chip" },
    { id: "linux", label: "Linux", icon: "usb" },
    { id: "about", label: "About", icon: "info" },
  ] as const;
  const active = $derived(sections.find((item) => item.id === page.url.searchParams.get("section")) ?? sections[0]);

  const hasHidBattery = $derived(deviceStore.devices.some(({ capabilities: c }) => c.battery && !c.aula && !c.jbl));
  const readings = $derived(deviceStore.devices.filter((device) => device.online && device.battery));

  let configPath = $state("");
  /** Presence of the ~/.config/autostart entry, read from the backend. */
  let autostart = $state<boolean | null>(null);

  async function toggleAutostart(on: boolean) {
    try {
      autostart = await api.setAutostart(on);
      ui.toast(on ? "OpenGHub will start with your session, minimised to the tray." : "OpenGHub will no longer start with your session.", "success", 3500);
    } catch (e) {
      ui.toast(api.errorMessage(e), "error", 6000);
    }
  }
  let pollSeconds = $state(60);
  let ghubCache = $state<import("$lib/types").GhubCacheInfo | null>(null);
  let importing = $state(false);
  let fetching = $state(false);
  let lastImport = $state<import("$lib/types").ImportReport | null>(null);

  onMount(async () => {
    configPath = await api.getConfigPath().catch(() => "unavailable");
    autostart = await api.getAutostart().catch(() => null);
    pollSeconds = configStore.settings.batteryPollSeconds;
    ghubCache = await api.getGhubCacheInfo().catch(() => null);
  });

  /** Lets the user point at their own G HUB ProgramData folder. */
  async function importGhub() {
    let path: string | null = null;
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const picked = await open({ directory: true, title: t("Select the LGHUB folder from ProgramData") });
      path = typeof picked === "string" ? picked : null;
    } catch {
      ui.toast("The folder picker needs the desktop app.", "error");
      return;
    }
    if (!path) return;
    importing = true;
    try {
      lastImport = await api.importGhubProgramData(path);
      ghubCache = await api.getGhubCacheInfo().catch(() => null);
      await artwork.load();
      ui.toast(t("Imported {n} device(s) from G HUB build {build}.", { n: lastImport.imported.length, build: lastImport.buildId }), "success", 5000);
    } catch (e) {
      ui.toast(api.errorMessage(e), "error", 8000);
    } finally {
      importing = false;
    }
  }

  /** Imports profiles from a G HUB settings.db (LocalAppData\LGHUB). */
  let importingSettings = $state(false);
  async function importSettingsDb() {
    let path: string | null = null;
    try {
      const { open } = await import("@tauri-apps/plugin-dialog");
      const picked = await open({ title: t("Select G HUB's settings.db"), filters: [{ name: "settings.db", extensions: ["db"] }] });
      path = typeof picked === "string" ? picked : null;
    } catch {
      ui.toast("The file picker needs the desktop app.", "error");
      return;
    }
    if (!path) return;
    importingSettings = true;
    try {
      const r = await api.importGhubSettings(path);
      await configStore.load();
      const skipped = r.skipped.length ? " " + t("{n} item(s) skipped.", { n: r.skipped.length }) : "";
      ui.toast(t("Imported {p} profile(s) for {d} device(s).", { p: r.profiles.length, d: r.devices.length }) + skipped, "success", 6000);
      if (r.skipped.length) console.info("G HUB import skipped:", r.skipped);
    } catch (e) {
      ui.toast(api.errorMessage(e), "error", 8000);
    } finally {
      importingSettings = false;
    }
  }

  /** Fetch photos and depot artwork for connected devices. */
  async function fetchAll() {
    fetching = true;
    let done = 0;
    try {
      for (const d of deviceStore.devices) {
        if (d.demo || !d.online) continue;
        try {
          await api.fetchDeviceArtwork(d.id);
          done++;
        } catch (e) {
          ui.toast(`${d.name}: ${api.errorMessage(e)}`, "error", 6000);
        }
      }
      await artwork.load();
      if (done) ui.toast(t("Artwork available for {n} device(s).", { n: done }), "success", 4000);
    } finally {
      fetching = false;
    }
  }

  async function save(patch: Partial<typeof configStore.settings>) {
    try {
      await configStore.saveSettings({ ...configStore.settings, ...patch });
    } catch (e) {
      ui.toast(api.errorMessage(e), "error");
    }
  }

  // The filename must sort below systemd's 73-seat-late.rules, which is what
  // actually applies the ACL for a uaccess-tagged device.
  const udevRule = `# /etc/udev/rules.d/70-openghub.rules
KERNEL=="hidraw*", ATTRS{idVendor}=="046d", TAG+="uaccess"`;

  async function copyRule() {
    try {
      await navigator.clipboard.writeText(udevRule);
      ui.toast("udev rule copied to the clipboard.", "success");
    } catch {
      ui.toast("Clipboard is unavailable — select the text instead.", "error");
    }
  }
</script>

<div class="page">
  <header>
    <h1>{t("Settings")}</h1>
  </header>

  <div class="settings-layout">
    <nav aria-label={t("Settings")}>
      <h2>{t("Application")}</h2>
      {#each sections as item}
        <a href={item.id === "general" ? "/settings" : `/settings?section=${item.id}`}
          aria-current={active === item ? "page" : undefined}>
          <Icon name={item.icon} size={16} />
          <span>{t(item.label)}</span>
        </a>
      {/each}
      {#if deviceStore.devices.length}
        <h2>{t("Devices")}</h2>
        {#each deviceStore.devices as device (device.id)}
          <a href="/device/{device.id}/settings?from={active.id}" title={device.name}>
            <Icon name={kindIcon(device.kind)} size={16} />
            <span>{device.name}</span>
            <Icon name="chevronRight" size={13} />
          </a>
        {/each}
      {/if}
    </nav>

    <div class="content">
      {#if active.id === "general"}
        <section class="card panel">
          <h2 class="section-title">{t("General")}</h2>

          <div class="lang-row">
            <div>
              <div class="lang-label">{t("Language")}</div>
              <div class="lang-desc">{t("Interface language. Automatic follows the system's.")}</div>
            </div>
            <select
              aria-label={t("Language")}
              value={i18n.choice}
              onchange={(e) => (i18n.choice = e.currentTarget.value as Language)}
            >
              <option value="auto">{t("Automatic (system)")}</option>
              <option value="en">English</option>
              <option value="pt-BR">Português (Brasil)</option>
            </select>
          </div>

          <Toggle
            checked={autostart ?? false}
            label={t("Launch at startup")}
            description={t("Start OpenGHub with your desktop session (an entry in ~/.config/autostart), minimised to the tray so profiles and lighting are applied right away.")}
            onchange={toggleAutostart}
          />

          <Toggle
            checked={configStore.settings.startMinimised}
            label={t("Start minimised to tray")}
            description={t("Launch into the system tray instead of opening the window.")}
            onchange={(v) => save({ startMinimised: v })}
          />

          <Toggle
            checked={configStore.settings.showActivityNotifications}
            label={t("Device notifications")}
            description={t("With the window hidden, notify when device settings are restored after the computer was suspended, or could not be applied.")}
            onchange={(v) => save({ showActivityNotifications: v })}
          />

          <Toggle
            checked={configStore.settings.autoSwitchProfiles}
            label={t("Switch profiles with games")}
            description={t("Activate a profile bound to a game when it starts, and return to Desktop when it stops.")}
            onchange={(v) => save({ autoSwitchProfiles: v })}
          />

          <Toggle
            checked={configStore.settings.illuminationFollowsProfile}
            label={t("Apply lighting on profile switch")}
            description={t("Push each device's saved lighting when the active profile changes.")}
            onchange={(v) => save({ illuminationFollowsProfile: v })}
          />
        </section>

      {:else if active.id === "battery"}
        <section class="card panel">
          <h2 class="section-title">{t("Battery")}</h2>
          <Toggle
            checked={configStore.settings.showBatteryNotifications}
            label={t("Battery notifications")}
            description={t("One alert per level for each wireless device. Alerts reset when the battery rises 5 points above the warning level.")}
            onchange={(v) => save({ showBatteryNotifications: v })}
          />
          {#if configStore.settings.showBatteryNotifications}
            <label class="lang-row">
              <span>{t("Low battery")}</span>
              <select
                value={configStore.settings.batteryWarning}
                onchange={(event) => {
                  const batteryWarning = Number(event.currentTarget.value);
                  save({ batteryWarning, batteryCritical: Math.min(configStore.settings.batteryCritical, batteryWarning - 5) });
                }}
              >
                {#each [10, 15, 20, 25, 30, 35, 40, 45, 50] as percent}
                  <option value={percent}>{percent}%</option>
                {/each}
              </select>
            </label>
            <label class="lang-row">
              <span>{t("Critical battery")}</span>
              <select
                value={configStore.settings.batteryCritical}
                onchange={(event) => save({ batteryCritical: Number(event.currentTarget.value) })}
              >
                {#each [5, 10, 15, 20, 25, 30, 35, 40, 45].filter((v) => v < configStore.settings.batteryWarning) as percent}
                  <option value={percent}>{percent}%</option>
                {/each}
              </select>
            </label>
          {/if}
          {#if readings.length}
            <dl class="facts">
              {#each readings as device (device.id)}
                {#if device.battery}
                  <div>
                    <dt>{device.name}</dt>
                    <dd>
                      {batteryValue(device.battery)} · {batteryLabel(device.battery)}
                      {#if device.battery.levelCount && !device.battery.chargeLevel}
                        · {t("{count} levels", { count: device.battery.levelCount })}
                      {/if}
                    </dd>
                  </div>
                {/if}
              {/each}
            </dl>
          {/if}
          {#if readings.some((device) => device.battery?.chargeLevel)}
            <p class="lede">{t("Four-level devices show charge bands. Alert thresholds use the numerical codes reported by the device.")}</p>
          {/if}
          {#if readings.some((device) => device.battery?.approximate && !device.battery.chargeLevel)}
            <p class="lede">{t("≈ marks an estimate. Alerts use the reported values, so a device may skip a threshold between readings.")}</p>
          {/if}
          <BatteryHistory />
          {#if hasHidBattery}
            <h3>{t("Battery polling")} · Logitech HID++</h3>
            <p class="lede">
              {t("HID++ round trips wake sleeping wireless devices, so OpenGHub polls slowly. The backend clamps this to a minimum of 15 seconds.")}
            </p>
            <Slider
              bind:value={pollSeconds}
              min={15}
              max={600}
              step={15}
              label={t("Interval")}
              suffix=" s"
              onchange={(v) => save({ batteryPollSeconds: v })}
            />
            <button class="ghost" onclick={() => api.readBatteries().catch(() => {})}>
              <Icon name="battery" size={14} />
              {t("Read batteries now")}
            </button>
          {/if}
        </section>

      {:else if active.id === "linux"}
        <section class="card panel">
          <h2 class="section-title">{t("Linux device access")}</h2>
          <p class="lede">
            {t("HID++ needs read/write access to the device's")} <code>hidraw</code> {t("node. Distributions do not grant that to desktop users by default, which is why devices can show as missing even when they are plugged in.")}
          </p>
          <pre>{udevRule}</pre>
          <div class="actions">
            <button class="ghost" onclick={copyRule}><Icon name="pencil" size={14} /> {t("Copy rule")}</button>
            <button class="ghost" onclick={() => deviceStore.load(true)}>
              <Icon name="refresh" size={14} /> {t("Rescan devices")}
            </button>
          </div>
          <p class="lede small">
            {t("Save it, then run")} <code>sudo udevadm control --reload-rules</code> {t("followed by")}
            <code>sudo udevadm trigger --action=add --subsystem-match=hidraw</code>{t(", and reconnect the device. The")} <code>70-</code> {t("prefix matters: systemd's")} <code>73-seat-late.rules</code> {t("is what turns the")} <code>uaccess</code> {t("tag into an ACL, so a higher-numbered file is tagged too late to have any effect.")}
          </p>
        </section>

      {:else if active.id === "community"}
        <section class="card panel">
          <h2 class="section-title">{t("Community")}</h2>
          <p class="lede">
            {t("Shared profiles are read from a public Git repository — one JSON file per profile plus an")}
            <code>index.json</code>{t(". Point this at a fork or mirror if you run your own.")}
          </p>
          <label class="text-field">
            <span>{t("Repository (raw file base URL)")}</span>
            <input
              type="url"
              value={configStore.settings.communityRepo}
              placeholder="https://raw.githubusercontent.com/Slyvan25/openghub-community/main"
              onchange={(e) => save({ communityRepo: e.currentTarget.value.trim() })}
              spellcheck="false"
            />
          </label>
          <label class="text-field">
            <span>{t("Your name on shared profiles")}</span>
            <input
              type="text"
              value={configStore.settings.authorName}
              placeholder={t("anonymous")}
              maxlength="40"
              onchange={(e) => save({ authorName: e.currentTarget.value.trim() })}
              spellcheck="false"
            />
          </label>
        </section>

      {:else if active.id === "ghub"}
        <section class="card panel">
          <h2 class="section-title">{t("G HUB data")}</h2>
          <p class="lede">
            {t("G HUB stores each device's render, thumbnail and the exact positions of its lighting zones and buttons in a per-device")} <em>{t("depot")}</em>{t(". Point OpenGHub at a G HUB installation's")}
            <code>C:\ProgramData\LGHUB</code> {t("folder and it imports what is there — and caches the depot index, so any device you connect later is fetched straight from Logitech's CDN the same way G HUB does it.")}
          </p>
          {#if ghubCache}
            <dl class="facts">
              <div><dt>{t("Build")}</dt><dd>{ghubCache.buildId} · {ghubCache.version}</dd></div>
              <div><dt>{t("Depots indexed")}</dt><dd>{ghubCache.depots}</dd></div>
              <div><dt>{t("Devices known")}</dt><dd>{ghubCache.deviceDefinitions}</dd></div>
            </dl>
          {:else}
            <p class="lede small">{t("Photos for the G305, AULA F75 and JBL Quantum 910 are available without importing G HUB data.")}</p>
          {/if}
          <div class="actions">
            <button class="ghost" onclick={importGhub} disabled={importing}>
              <Icon name="chip" size={14} />
              {t(importing ? "Importing…" : "Import from G HUB folder")}
            </button>
            <button class="ghost" onclick={importSettingsDb} disabled={importingSettings}>
              <Icon name="profile" size={14} />
              {t(importingSettings ? "Importing…" : "Import profiles from settings.db")}
            </button>
          </div>
          <p class="lede small">
            <code>settings.db</code> {t("lives in")} <code>%LOCALAPPDATA%\LGHUB</code> {t("on Windows. Its DPI ladder and shift, report rate, per-zone lighting and button assignments are imported for the connected devices; game profiles are bound to the same application ids.")}
          </p>
          {#if lastImport}
            <p class="lede small">
              {t("Imported:")} {lastImport.imported.map((d) => d.displayName).join(", ") || "nothing new"}.
            </p>
          {/if}
        </section>

      {:else if active.id === "artwork"}
        <section class="card panel">
          <h2 class="section-title">{t("Device artwork")}</h2>
          <Toggle
            checked={configStore.settings.autoFetchArtwork}
            label={t("Fetch artwork automatically")}
            description={t("Download missing artwork from the device manufacturer when connected.")}
            onchange={(v) => save({ autoFetchArtwork: v })}
          />
          <button class="ghost" onclick={fetchAll} disabled={fetching}>
            <Icon name="refresh" size={14} />
            {t(fetching ? "Fetching…" : "Fetch artwork for connected devices")}
          </button>
          <p class="lede">
            {t("OpenGHub ships drawings rather than photos — Logitech's product renders are their copyright, so none are bundled. Drop an image named after the product id into the folder below and it replaces the drawing on that device's card.")}
          </p>
          <pre>{artwork.dir || "…"}/&lt;{t("product-id")}&gt;.png     {t("e.g.")} c08d.png</pre>
          <p class="lede">
            <code>scripts/fetch-artwork.sh</code> {t("fills it in for the devices attached to this machine. Currently")} {Object.keys(artwork.images).length} {t("image(s) loaded.")}
          </p>
          <button class="ghost" onclick={() => artwork.load()}>
            <Icon name="refresh" size={14} />
            {t("Rescan artwork")}
          </button>
        </section>

      {:else if active.id === "about"}
        <section class="card panel">
          <h2 class="section-title">{t("About")}</h2>
          <dl class="facts">
            <div><dt>{t("Config file")}</dt><dd><code>{configPath}</code></dd></div>
            <div><dt>{t("Devices detected")}</dt><dd>{deviceStore.devices.length}</dd></div>
            <div><dt>{t("Mode")}</dt><dd>{t(deviceStore.demo ? "Demo devices" : "Live hardware")}</dd></div>
            <div><dt>{t("Runtime")}</dt><dd>{t(api.isTauri ? "Tauri" : "Browser (mock backend)")}</dd></div>
          </dl>
        </section>
      {/if}
    </div>
  </div>
</div>

<style>
  .lang-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 20px;
  }

  .lang-label {
    font-size: 13.5px;
  }

  .lang-desc {
    margin-top: 2px;
    font-size: 12px;
    color: var(--text-dim);
    max-width: 52ch;
  }

  .lang-row select {
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-2, transparent);
    color: inherit;
    font-size: 13px;
  }

  .page {
    max-width: 1100px;
    margin: 0 auto;
    padding: 16px var(--content-pad) 50px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  header {
    margin-bottom: 8px;
  }

  h1 {
    font-size: 24px;
    font-weight: 600;
  }

  .settings-layout {
    display: grid;
    grid-template-columns: 226px minmax(0, 1fr);
    gap: 26px;
    align-items: start;
  }

  nav h2 {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.09em;
    color: var(--text-dimmer);
    margin: 4px 12px 8px;
  }

  nav a + h2 {
    border-top: 1px solid var(--line);
    margin-top: 14px;
    padding-top: 16px;
  }

  nav a {
    display: flex;
    gap: 10px;
    align-items: center;
    min-height: 36px;
    padding: 6px 10px;
    border-inline-start: 2px solid transparent;
    font-size: 13px;
    color: var(--text-dim);
  }

  nav span {
    flex: 1;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  nav a:hover {
    background: var(--surface);
    color: var(--text);
  }

  nav a[aria-current] {
    background: var(--surface-2);
    border-color: currentColor;
    color: var(--accent);
    font-weight: 600;
  }

  .content {
    min-width: 0;
    overflow-wrap: anywhere;
  }

  .panel {
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding: 20px 22px 22px;
  }

  .lede {
    font-size: 12.5px;
    color: var(--text-dim);
    line-height: 1.6;
    max-width: 70ch;
  }

  .lede.small {
    font-size: 11.5px;
    color: var(--text-dimmer);
  }

  pre {
    padding: 12px 14px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: #101010;
    font-family: ui-monospace, "DejaVu Sans Mono", monospace;
    font-size: 11.5px;
    line-height: 1.6;
    color: var(--text-dim);
    overflow-x: auto;
    user-select: text;
  }

  code {
    font-family: ui-monospace, "DejaVu Sans Mono", monospace;
    font-size: 11.5px;
    color: var(--text);
  }

  .actions {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }

  .ghost {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    padding: 8px 14px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    font-size: 12.5px;
    color: var(--text-dim);
    align-self: flex-start;
  }

  .ghost:hover {
    border-color: var(--line-strong);
    color: var(--text);
  }

  .text-field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12.5px;
    color: var(--text-dim);
  }

  .text-field input {
    height: 38px;
    padding: 0 12px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--bg);
    font-size: 13px;
    color: var(--text);
    user-select: text;
  }

  .text-field input:focus {
    outline: none;
    border-color: var(--accent);
  }

  .facts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(190px, 1fr));
    gap: 14px;
  }

  .facts div {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }

  dt {
    font-size: 11px;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text-dimmer);
  }

  dd {
    font-size: 13px;
    overflow-wrap: anywhere;
  }
</style>
