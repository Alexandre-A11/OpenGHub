<script lang="ts">
  import { batteryHistory } from "$lib/stores/battery-history.svelte";
  import { batteryLabel, batteryValue } from "$lib/device-ui";
  import { i18n, t } from "$lib/i18n.svelte";

  let selected = $state("");
  let confirming = $state("");
  let expanded = $state(false);
  const current = $derived(batteryHistory.devices.find((item) => item.id === selected) ?? batteryHistory.devices[0]);
  const dates = $derived(new Intl.DateTimeFormat(i18n.active, { day: "2-digit", month: "short", hour: "2-digit", minute: "2-digit" }));
</script>

<section>
  <header>
    <h3>{t("Battery history")}</h3>
    {#if batteryHistory.devices.length > 1}
      <select aria-label={t("Device")} value={current.id} onchange={(e) => {
        selected = e.currentTarget.value;
        confirming = "";
        expanded = false;
      }}>
        {#each batteryHistory.devices as device (device.id)}
          <option value={device.id}>{device.name}</option>
        {/each}
      </select>
    {:else if current}
      <strong>{current.name}</strong>
    {/if}
  </header>
  <p>{t("Charge changes stay on this computer for up to 30 days. The latest 720 readings per device are kept.")}</p>
  {#if batteryHistory.storageError}
    <p role="alert">{t("Could not save battery history on this computer.")}</p>
  {/if}
  {#if current}
    <ol>
      {#each current.readings.slice(expanded ? 0 : -5).reverse() as reading}
        <li>
          <time datetime={new Date(reading.at).toISOString()}>{dates.format(reading.at)}</time>
          <span class="track" aria-hidden="true">
            {#if reading.chargeLevel}
              {#each [1, 2, 3, 4] as n}
                <i class:filled={n <= reading.chargeLevel}></i>
              {/each}
            {:else}
              <i class="filled" style:width={reading.percentage + "%"}></i>
            {/if}
          </span>
          <strong>{batteryValue(reading)}</strong>
          <span>{batteryLabel(reading)}</span>
        </li>
      {/each}
    </ol>
    <footer>
      {#if current.readings.length > 5}
        <button onclick={() => expanded = !expanded}>{expanded ? t("Show less") : t("Show all")}</button>
      {/if}
      {#if confirming === current.id}
        <button onclick={() => confirming = ""}>{t("Cancel")}</button>
        <button class="danger" onclick={() => {
          batteryHistory.clear(current.id);
          confirming = "";
          expanded = false;
        }}>{t("Confirm deletion")}</button>
      {:else}
        <button onclick={() => confirming = current.id}>{t("Clear this device’s history")}</button>
      {/if}
    </footer>
  {:else}
    <p>{t("Waiting for a wireless device to report its battery.")}</p>
  {/if}
</section>

<style>
  section { border-top: 1px solid var(--line); padding-top: 16px; }
  header, footer { display: flex; align-items: center; justify-content: space-between; flex-wrap: wrap; gap: 10px; }
  h3 { font-size: 15px; }
  select { padding: 6px; background: var(--surface-2); color: var(--text); border: 1px solid var(--line); max-width: 55%; }
  p, li, button { font-size: 12px; color: var(--text-dim); }
  p { margin: 10px 0; line-height: 1.5; }
  ol { max-height: 240px; overflow: auto; padding: 0; }
  li { display: grid; grid-template-columns: 120px 1fr 64px 1.4fr; align-items: center; gap: 10px; padding: 9px 0; border-bottom: 1px solid var(--line); }
  strong { font-size: 13px; color: var(--text); }
  .track { display: flex; height: 6px; background: var(--surface-3); }
  i { flex: 1; }
  i + i { border-left: 3px solid var(--surface); }
  i:only-child { flex: none; }
  .filled { background: var(--accent); }
  footer { justify-content: flex-end; margin-top: 12px; }
  button:hover { color: var(--accent); }
  .danger, p[role="alert"] { color: var(--danger); }
</style>
