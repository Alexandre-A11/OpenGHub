<script lang="ts">
  import * as api from "$lib/api";
  import { artwork } from "$lib/stores/artwork.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import DeviceArt from "$lib/components/DeviceArt.svelte";
  import { t } from "$lib/i18n.svelte";
  import DeviceWorkspace from "$lib/components/DeviceWorkspace.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { artworkIds, batteryLabel, batteryValue } from "$lib/device-ui";
  import type { Device } from "$lib/types";

  interface Props {
    device: Device;
  }
  let { device }: Props = $props();

  let choosingPhoto = $state(false);

  async function choosePhoto(select: HTMLSelectElement) {
    choosingPhoto = true;
    try {
      await artwork.chooseAulaPhoto(select.value);
    } catch (e) {
      select.value = artwork.aulaVariant;
      ui.toast(api.errorMessage(e), "error", 6000);
    } finally {
      choosingPhoto = false;
    }
  }
</script>

<DeviceWorkspace title={t("Settings")}>
  {#snippet panel()}
    <div class="field">
      <span class="label">{t("Connection")}</span>
      <span>{device.capabilities.aulaReceiver ? "2.4 GHz" : "USB"}</span>
      <span class="hint">{t(device.online ? "Connected" : "Offline")}</span>
    </div>
    {#if api.isTauri}
      <label class="field">
        <span>{t("AULA F75 photo")}</span>
        <select value={artwork.aulaVariant} disabled={choosingPhoto} onchange={(e) => choosePhoto(e.currentTarget)}>
          <option value="">{t("Default photo")}</option>
          <option value="black">{t("Black")}</option>
          <option value="black-grey">{t("Black and grey (07)")}</option>
          <option value="black-yellow">{t("Black and yellow")}</option>
          <option value="light-blue">{t("White and light blue")}</option>
          <option value="blue">{t("Gradient blue")}</option>
          <option value="pink">{t("Pink")}</option>
          <option value="black-pink">{t("Black and pink")}</option>
          <option value="purple">{t("White and purple")}</option>
        </select>
      </label>
    {/if}
    {#if device.capabilities.aulaReceiver}
      <div class="field">
        <span class="label">{t("Battery")}</span>
        {#if device.battery}
          <p class="value">{batteryValue(device.battery)}</p>
          <p class="hint">{batteryLabel(device.battery)}</p>
        {:else}
          <p class="hint">{t("Shows up the next time the keyboard reports it: when it wakes up or is plugged in to charge.")}</p>
        {/if}
      </div>
      <div class="note">
        <Icon name="info" size={16} />
        <p>
          {t("Changes go over the radio in small parts the keyboard confirms one by one, and its settings are read twice and checked again after each change. If a change fails, press a key to wake the keyboard and try again, or connect the USB cable. The Fn2 layer and repairs need the cable.")}
        </p>
      </div>
    {/if}
  {/snippet}

  {#snippet stage()}
    <div class="stage">
      <div class="preview">
        <DeviceArt class="aula-photo" thumbnail={artwork.aulaPhoto} kind={device.kind} productIds={artworkIds(device)} variant="thumb" />
      </div>
      <p class="name">{device.name}</p>

    </div>
  {/snippet}
</DeviceWorkspace>

<style>
  .preview {
    width: 96%;
    height: 70%;
  }

  select {
    height: 34px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
    color: inherit;
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .label {
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  .value {
    font-size: 28px;
    font-weight: 700;
  }

  .note {
    display: flex;
    gap: 10px;
    padding: 12px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-dim);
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
    gap: 10px;
    height: 100%;
    color: var(--text-dim);
  }

  .name {
    font-size: 15px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--text);
  }
</style>
