<script lang="ts">
  /**
   * Device page chrome, laid out like G HUB: the top bar with its tabs is gone,
   * replaced by "← DEVICE NAME" with the profile picker on the right; a narrow
   * rail runs down the left, each section an icon with its name under it and
   * the gear parked at the bottom, and the active section fills the rest.
   */
  import { t } from "$lib/i18n.svelte";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import Icon from "$lib/components/Icon.svelte";
  import ProfilePicker from "$lib/components/ProfilePicker.svelte";
  import { defaultTab, tabsFor } from "$lib/device-ui";
  import { deviceStore } from "$lib/stores/devices.svelte";

  let { children } = $props();

  const fromSettings = $derived(page.url.searchParams.get("from"));
  const deviceId = $derived(page.params.id!);
  const device = $derived(deviceStore.get(deviceId));
  const currentTab = $derived(page.params.tab ?? (device ? defaultTab(device) : "settings"));
  const tabs = $derived(device ? tabsFor(device) : []);
  const railTabs = $derived(tabs.filter((t) => t.id !== "settings"));
</script>

{#if !device}
  <div class="missing">
    <Icon name="alert" size={32} strokeWidth={1.3} />
    <h2>{t("Device not available")}</h2>
    <p>{t("It may have been unplugged or gone to sleep.")}</p>
    <a href="/">{t("Back to dashboard")}</a>
  </div>
{:else}
  <div class="device-page">
    <header class="head">
      <button class="back" onclick={() => goto(fromSettings ? "/settings?section=" + encodeURIComponent(fromSettings) : "/")}
        aria-label={fromSettings ? t("Back to settings") : t("Back to devices")}>
        <Icon name="arrowLeft" size={22} strokeWidth={1.8} />
      </button>
      <h1>{device.name}</h1>

      {#if device.onboardMode}
        <span class="onboard-badge" title={t("Settings are written into the device's memory")}>
          <Icon name="chip" size={14} strokeWidth={1.8} />
          {t("On-board memory mode")}
        </span>
      {/if}

      <div class="right">
        <ProfilePicker />
        <button class="icon-btn" aria-label={t("Account")}>
          <Icon name="user" size={20} strokeWidth={1.7} />
        </button>
      </div>
    </header>

    <div class="body">
      <nav class="rail" aria-label={t("Device sections")}>
        {#each railTabs as tab (tab.id)}
          <a
            class="tab"
            class:active={tab.id === currentTab}
            href="/device/{device.id}/{tab.id}"
            aria-current={tab.id === currentTab ? "page" : undefined}
          >
            <span class="tab-icon"><Icon name={tab.icon} size={22} strokeWidth={1.7} /></span>
            <span class="caption">{t(tab.label)}</span>
          </a>
        {/each}
        <a
          class="tab gear"
          class:active={currentTab === "settings"}
          href="/device/{device.id}/settings"
          aria-current={currentTab === "settings" ? "page" : undefined}
        >
          <span class="tab-icon"><Icon name="gear" size={22} strokeWidth={1.7} /></span>
          <span class="caption">{t(tabs.find((x) => x.id === "settings")?.label ?? "Settings")}</span>
        </a>
      </nav>

      <div class="content">
        {@render children?.()}
      </div>
    </div>
  </div>
{/if}

<style>
  .device-page {
    display: flex;
    flex-direction: column;
    height: 100%;
    padding: 0 0 20px;
  }

  /* Same height as the top bar it replaces, so the page doesn't jump. */
  .head {
    flex: none;
    display: flex;
    align-items: center;
    gap: 18px;
    height: var(--topbar-h);
    padding: 0 24px 0 24px;
  }

  .back {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: var(--radius-sm);
    color: var(--text);
  }

  .back:hover {
    background: var(--surface);
  }

  h1 {
    font-size: 30px;
    font-weight: 700;
    letter-spacing: -0.6px;
    line-height: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .onboard-badge {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    margin-left: 8px;
    padding: 5px 10px;
    border-radius: 4px;
    background: rgba(17, 150, 255, 0.16);
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--accent);
  }

  .right {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 22px;
  }

  .icon-btn {
    display: grid;
    place-items: center;
    width: 36px;
    height: 36px;
    border-radius: 50%;
    color: var(--text);
  }

  .icon-btn:hover {
    background: var(--surface);
  }

  .body {
    flex: 1;
    display: grid;
    grid-template-columns: 98px minmax(0, 1fr);
    min-height: 0;
    padding-top: 12px;
  }

  .rail {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding-top: 18px;
  }

  /* Icon on top, name under it: the rail reads without hovering. */
  .tab {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    width: 96px;
    border-inline-start: 3px solid transparent;
    padding: 4px 3px 4px 0;
    color: var(--text-dim);
    transition: color 130ms var(--ease);
  }

  .tab-icon {
    display: grid;
    place-items: center;
    width: 46px;
    height: 34px;

    transition: background 130ms var(--ease), color 130ms var(--ease);
  }

  .caption {
    max-width: 100%;
    font-size: 11px;
    font-weight: 600;
    line-height: 1.2;
    text-align: center;
    overflow-wrap: anywhere;
  }

  .tab:hover {
    color: var(--text);
  }

  .tab:hover {
    background: var(--surface);
  }

  .tab.active {
    color: var(--accent);
    border-inline-start-color: currentColor;
  }

  .tab:focus-visible {
    outline: 2px solid var(--accent);
    outline-offset: -2px;
  }

  .tab.gear {
    margin-top: auto;
  }

  .content {
    display: flex;
    min-width: 0;
    min-height: 0;
    padding-right: 24px;
    overflow: hidden;
  }

  .missing {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 100px 0;
    color: var(--text-dimmer);
  }

  .missing h2 {
    font-size: 18px;
    color: var(--text);
  }
</style>
