<script lang="ts">
  import { page } from "$app/state";
  import { deviceStore } from "$lib/stores/devices.svelte";
  import Assignments from "$lib/views/Assignments.svelte";
  import DeviceSettings from "$lib/views/DeviceSettings.svelte";
  import Lighting from "$lib/views/Lighting.svelte";
  import AulaLighting from "$lib/views/AulaLighting.svelte";
  import AulaAssignments from "$lib/views/AulaAssignments.svelte";
  import AulaReceiver from "$lib/views/AulaReceiver.svelte";
  import GameMode from "$lib/views/GameMode.svelte";
  import Sensitivity from "$lib/views/Sensitivity.svelte";
  import SteeringWheel from "$lib/views/SteeringWheel.svelte";
  import Pedals from "$lib/views/Pedals.svelte";
  import JblHeadset from "$lib/views/JblHeadset.svelte";

  const device = $derived(deviceStore.get(page.params.id!));
  const tab = $derived(page.params.tab);
</script>

{#if device}
  {#key `${device.id}:${tab}`}
    {#if device.capabilities.aulaReceiver && tab === "settings"}
      <AulaReceiver {device} />
    {:else if device.capabilities.jbl}
      <JblHeadset {device} section={tab === "lighting" || tab === "equalizer" || tab === "settings" ? tab : "headset"} />
    {:else if tab === "assignments" && device.capabilities.aula}
      <AulaAssignments {device} />
    {:else if tab === "sensitivity"}
      <Sensitivity {device} />
    {:else if tab === "assignments"}
      <Assignments {device} />
    {:else if tab === "lighting" && device.capabilities.aula}
      <AulaLighting {device} mode="effects" />
    {:else if tab === "perkey" && device.capabilities.aula}
      <AulaLighting {device} mode="perkey" />
    {:else if tab === "lighting"}
      <Lighting {device} />
    {:else if tab === "gamemode"}
      <GameMode {device} />
    {:else if tab === "wheel"}
      <SteeringWheel {device} />
    {:else if tab === "pedals"}
      <Pedals {device} />
    {:else}
      <DeviceSettings {device} />
    {/if}
  {/key}
{/if}
