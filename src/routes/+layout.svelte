<script lang="ts">
  import "../app.css";
  import { onMount } from "svelte";
  import * as api from "$lib/api";
  import { activity, type BackendActivity } from "$lib/stores/activity.svelte";
  import { artwork } from "$lib/stores/artwork.svelte";
  import { configStore } from "$lib/stores/config.svelte";
  import { deviceStore } from "$lib/stores/devices.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import { i18n, t } from "$lib/i18n.svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import PermissionsSetup from "$lib/components/PermissionsSetup.svelte";
  import Toasts from "$lib/components/Toasts.svelte";
  import type { Config } from "$lib/types";
  import TopBar from "$lib/components/TopBar.svelte";
  import { page } from "$app/state";
  import { goto } from "$app/navigation";

  let { children } = $props();

  /**
   * Device screens and community profile pages carry their own back arrow
   * instead of the tab bar, as in G HUB.
   */
  const showTopBar = $derived(
    !page.url.pathname.startsWith("/device/") && !/^\/community\/.+/.test(page.url.pathname),
  );

  /**
   * Fades out the splash from `app.html` — the markup that paints before
   * SvelteKit has booted — once the stores hold real data.
   */
  function dismissSplash() {
    const splash = document.getElementById("splash");
    if (!splash) return;
    splash.classList.add("done");
    setTimeout(() => splash.remove(), 400);
  }

  api.installErrorForwarding();

  // The tray menu is drawn by the backend; tell it the interface language.
  $effect(() => {
    void api.setLanguage(i18n.active).catch(() => {});
  });

  onMount(() => {
    ui.restore();

    let unsubscribe: (() => void) | undefined;
    (async () => {
      unsubscribe = await deviceStore.subscribe();
      // The backend switches profiles itself when a bound game starts or
      // stops; mirror that here so the picker and every editor follow along.
      const unConfig = await api.on<Config>(api.events.configChanged, (cfg) =>
        configStore.apply(cfg),
      );
      const unApp = await api.on<string>(api.events.automaticProfileSwitch, (name) => {
        ui.toast(t("Active profile: {name}", { name }), "info", 3000);
      });
      const unBattery = await api.on<string>(api.events.batteryAlert, (message) => {
        ui.toast(message, "error", 10000);
      });
      const unActivity = await api.on<BackendActivity>(api.events.activity, (a) => activity.backend(a));
      const unNotice = await api.on<{ message: string; tone: "success" | "error" }>(api.events.notice, (n) => {
        ui.toast(n.message, n.tone, n.tone === "error" ? 10000 : 5000);
      });
      const unArt = await api.on(api.events.artworkChanged, () => {
        artwork.load();
        ui.toast("Device artwork downloaded.", "success", 3000);
      });
      // The tray menu's Devices / Games / Community / Profiles entries.
      const unNav = await api.on<string>(api.events.navigate, (route) => goto(route));
      const prev = unsubscribe;
      unsubscribe = () => {
        prev?.();
        unConfig();
        unApp();
        unBattery();
        unActivity();
        unNotice();
        unArt();
        unNav();
      };
      await Promise.all([configStore.load(), deviceStore.load(), artwork.load()]);
      dismissSplash();
      if (!api.isTauri) {
        ui.toast("Running outside Tauri — showing mock devices.", "info", 6000);
      }
    })().catch((e) => {
      dismissSplash();
      ui.toast(api.errorMessage(e), "error");
    });

    return () => unsubscribe?.();
  });
</script>

<div class="shell">
  <TitleBar />
  {#if showTopBar}
    <TopBar />
  {/if}
  <main>
    {@render children?.()}
  </main>
</div>

<PermissionsSetup />
<Toasts />

<style>
  .shell {
    display: flex;
    flex-direction: column;
    height: 100vh;
    background: var(--bg);
  }

  main {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: hidden;
    display: flex;
    flex-direction: column;
  }

  main > :global(*) {
    flex: 1;
    min-height: 0;
  }
</style>
