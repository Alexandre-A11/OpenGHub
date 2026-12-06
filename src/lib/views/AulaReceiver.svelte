<script lang="ts">
  /**
   * An AULA keyboard on its 2.4 GHz receiver: the battery, and how changes
   * travel over the radio. The battery comes from messages the keyboard sends
   * when it changes (plugged in, woken up); it cannot be asked for.
   */
  import { t } from "$lib/i18n.svelte";
  import DeviceWorkspace from "$lib/components/DeviceWorkspace.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { batteryLabel } from "$lib/device-ui";
  import type { Device } from "$lib/types";

  interface Props {
    device: Device;
  }
  let { device }: Props = $props();
</script>

<DeviceWorkspace title={t("2.4 GHZ")}>
  {#snippet panel()}
    <div class="field">
      <span class="label">{t("Battery")}</span>
      {#if device.battery}
        <p class="value">{device.battery.percentage}%</p>
        <p class="hint">{t(batteryLabel(device.battery))}</p>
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
  {/snippet}

  {#snippet stage()}
    <div class="stage">
      <Icon name="keyboard" size={120} strokeWidth={1} />
      <p class="name">{device.name}</p>
      <p class="hint">{t("Connected through its 2.4 GHz receiver")}</p>
    </div>
  {/snippet}
</DeviceWorkspace>

<style>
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
