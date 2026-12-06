<script lang="ts">
  /**
   * An AULA keyboard on its 2.4 GHz receiver. The app only reads it there:
   * writing settings over the radio is what bricked these keyboards, so
   * lighting, keys and macros are changed over the cable. The battery comes
   * from messages the keyboard sends when it changes (plugged in, woken up);
   * it cannot be asked for.
   */
  import DeviceWorkspace from "$lib/components/DeviceWorkspace.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { batteryLabel } from "$lib/device-ui";
  import type { Device } from "$lib/types";

  interface Props {
    device: Device;
  }
  let { device }: Props = $props();
</script>

<DeviceWorkspace title="2.4 GHZ">
  {#snippet panel()}
    <div class="field">
      <span class="label">Battery</span>
      {#if device.battery}
        <p class="value">{device.battery.percentage}%</p>
        <p class="hint">{batteryLabel(device.battery)}</p>
      {:else}
        <p class="hint">Shows up the next time the keyboard reports it: when it wakes up or is plugged in to charge.</p>
      {/if}
    </div>
    <div class="note">
      <Icon name="info" size={16} />
      <p>
        Over the 2.4 GHz receiver OpenGHub only reads the keyboard. To change its lighting, keys or macros, connect the
        USB cable; what you set there stays on the keyboard in 2.4 GHz too.
      </p>
    </div>
  {/snippet}

  {#snippet stage()}
    <div class="stage">
      <Icon name="keyboard" size={120} strokeWidth={1} />
      <p class="name">{device.name}</p>
      <p class="hint">Connected through its 2.4 GHz receiver</p>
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
