<script lang="ts">
  /**
   * Key remapping and macros for an AULA keyboard, on the base and Fn layers.
   *
   * The board cannot report its key map, and every write lands in the
   * non-volatile memory of the chip that scans the keys, so changes are
   * collected here first and written together with "Save to keyboard". The
   * backend rebuilds the full map from the factory one with these changes on
   * top, and refuses to move the Fn key.
   */
  import { t } from "$lib/i18n.svelte";
  import * as api from "$lib/api";
  import { KEY_USAGES, MEDIA_USAGES, MODS, actionLabel } from "$lib/aula-keys";
  import DeviceWorkspace from "$lib/components/DeviceWorkspace.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import type { AulaKey, AulaKeyAction, AulaKeymap, AulaKeymapPayload, Device } from "$lib/types";

  interface Props {
    device: Device;
  }
  let { device }: Props = $props();

  type Layer = "base" | "fn";
  type Kind = "default" | AulaKeyAction["type"];

  let data = $state<AulaKeymapPayload | null>(null);
  let draft = $state<AulaKeymap>({ base: {}, fn: {}, macros: [] });
  let saved = $state("");
  let layer = $state<Layer>("base");
  let selected = $state<AulaKey | null>(null);
  let busy = $state(false);
  let confirmReset = $state(false);
  let error = $state<string | null>(null);

  const dirty = $derived(JSON.stringify(draft) !== saved);
  const current = $derived(selected?.led != null ? draft[layer][selected.led] : undefined);
  const kind = $derived<Kind>(current?.type ?? "default");
  const fnLocked = $derived(layer === "base" && selected?.led === data?.fnKey);
  /** A rough size of the macros as written (4-byte table entry, name, 2-4 events per character). */
  const macroBytes = $derived(
    draft.macros.reduce(
      (n, m) =>
        n + 4 + 1 + 2 * Math.min(m.name.length, 8) + [...m.text].reduce((k, c) => k + (/[A-Z~!@#$%^&*()_+{}|:"<>?]/.test(c) ? 16 : 8), 0),
      0,
    ),
  );

  function take(payload: AulaKeymapPayload) {
    data = payload;
    draft = structuredClone(payload.keymap);
    saved = JSON.stringify(payload.keymap);
    error = null;
  }

  async function load() {
    try {
      take(await api.aulaGetKeymap(device.id));
    } catch (e) {
      error = api.errorMessage(e);
    }
  }

  function setAction(action: AulaKeyAction | null) {
    if (selected?.led == null) return;
    const map = { ...draft[layer] };
    if (action) map[selected.led] = action;
    else delete map[selected.led];
    draft[layer] = map;
  }

  function pickKind(next: Kind) {
    switch (next) {
      case "default":
        return setAction(null);
      case "disabled":
        return setAction({ type: "disabled" });
      case "key":
        return setAction({ type: "key", usage: 0x04, mods: 0 });
      case "media":
        return setAction({ type: "media", usage: MEDIA_USAGES[0].usage });
      case "macro":
        if (draft.macros.length === 0) addMacro();
        return setAction({ type: "macro", index: 0 });
    }
  }

  function addMacro() {
    draft.macros = [...draft.macros, { name: `Macro ${draft.macros.length + 1}`, text: "", delayMs: 10 }];
  }

  /** Removes macro `i`: keys that played it go back to default, later ones shift down. */
  function removeMacro(i: number) {
    draft.macros = draft.macros.filter((_, j) => j !== i);
    for (const l of ["base", "fn"] as Layer[]) {
      const map: Record<string, AulaKeyAction> = {};
      for (const [k, a] of Object.entries(draft[l])) {
        if (a.type !== "macro") map[k] = a;
        else if (a.index !== i) map[k] = { type: "macro", index: a.index > i ? a.index - 1 : a.index };
      }
      draft[l] = map;
    }
  }

  async function save(map: AulaKeymap) {
    busy = true;
    try {
      take(await api.aulaSetKeymap(device.id, $state.snapshot(map) as AulaKeymap));
      ui.toast("Saved to the keyboard", "success");
    } catch (e) {
      ui.toast(api.errorMessage(e), "error");
    } finally {
      busy = false;
      confirmReset = false;
    }
  }

  function keyLabel(key: AulaKey): string {
    if (key.led == null) return key.label;
    const a = draft[layer][key.led];
    return a ? actionLabel(a, draft.macros) : key.label;
  }

  $effect(() => {
    void device.id;
    void load();
  });
</script>

<DeviceWorkspace title={t("ASSIGNMENTS")}>
  {#snippet panel()}
    {#if error}
      <p class="error">{error}</p>
      <button class="wide" onclick={load}>{t("Try again")}</button>
    {:else if !data}
      <p class="hint">{t("Loading…")}</p>
    {:else}
      <div class="tabs" role="tablist">
        <button class="tab" class:active={layer === "base"} role="tab" aria-selected={layer === "base"} onclick={() => (layer = "base")}>
          {t("Standard")}
        </button>
        <button class="tab" class:active={layer === "fn"} role="tab" aria-selected={layer === "fn"} onclick={() => (layer = "fn")}>
          {t("Fn layer")}
        </button>
      </div>

      {#if !selected}
        <p class="hint">{t("Pick a key on the keyboard to change what it does")}{layer === "fn" ? " while Fn is held" : ""}.</p>
      {:else}
        <div class="field">
          <span class="label">{selected.label}{layer === "fn" ? " (with Fn)" : ""}</span>
          {#if fnLocked}
            <p class="hint">{t("The Fn key stays as it is, so the Fn layer can always be reached.")}</p>
          {:else}
            <select value={kind} onchange={(e) => pickKind(e.currentTarget.value as Kind)}>
              <option value="default">{t("Factory default")}</option>
              <option value="key">{t("Key")}</option>
              <option value="media">{t("Media")}</option>
              <option value="macro">{t("Macro")}</option>
              <option value="disabled">{t("Disabled")}</option>
            </select>
          {/if}
        </div>

        {#if current?.type === "key"}
          {@const k = current}
          <label class="field">
            <span class="label">{t("Key")}</span>
            <select value={k.usage} onchange={(e) => setAction({ ...k, usage: Number(e.currentTarget.value) })}>
              {#each KEY_USAGES as u (u.usage)}
                <option value={u.usage}>{t(u.label)}</option>
              {/each}
            </select>
          </label>
          <div class="mods">
            {#each MODS as m (m.bit)}
              <label class="mod">
                <input
                  type="checkbox"
                  checked={(k.mods & m.bit) !== 0}
                  onchange={(e) => setAction({ ...k, mods: e.currentTarget.checked ? k.mods | m.bit : k.mods & ~m.bit })}
                />
                {t(m.label)}
              </label>
            {/each}
          </div>
        {:else if current?.type === "media"}
          {@const k = current}
          <select value={k.usage} onchange={(e) => setAction({ type: "media", usage: Number(e.currentTarget.value) })}>
            {#each MEDIA_USAGES as u (u.usage)}
              <option value={u.usage}>{t(u.label)}</option>
            {/each}
          </select>
        {:else if current?.type === "macro"}
          {@const k = current}
          <select value={k.index} onchange={(e) => setAction({ type: "macro", index: Number(e.currentTarget.value) })}>
            {#each draft.macros as m, i (i)}
              <option value={i}>{m.name || `Macro ${i + 1}`}</option>
            {/each}
          </select>
        {/if}
      {/if}

      <div class="field">
        <div class="row">
          <span class="label">{t("Macros")}</span>
          <span class="meter" class:over={macroBytes > data.macroLimit}>{macroBytes} / {data.macroLimit} {t("bytes")}</span>
        </div>
        {#each draft.macros as m, i (i)}
          <div class="macro">
            <div class="row">
              <input class="name" maxlength="8" bind:value={m.name} placeholder={t("Name")} />
              <input class="delay" type="number" min="0" max="1000" bind:value={m.delayMs} title={t("Delay between keys, ms")} />
              <span class="unit">{t("ms")}</span>
              <button class="link" onclick={() => removeMacro(i)}>{t("Remove")}</button>
            </div>
            <input class="text" bind:value={m.text} placeholder={t("Text to type (US layout)")} />
          </div>
        {/each}
        <button class="wide" onclick={addMacro}>{t("Add macro")}</button>
      </div>

      <div class="actions">
        <button class="wide accent" disabled={!dirty || busy} onclick={() => save(draft)}>
          {t(busy ? "Saving…" : "Save to keyboard")}
        </button>
        <button class="wide" disabled={!dirty || busy} onclick={() => take({ ...data!, keymap: JSON.parse(saved) })}>{t("Discard changes")}</button>
        <button
          class="wide danger"
          disabled={busy}
          onclick={() => (confirmReset ? save({ base: {}, fn: {}, macros: [] }) : (confirmReset = true))}
          onblur={() => (confirmReset = false)}
        >
          {t(confirmReset ? "Click again to restore" : "Restore factory map")}
        </button>
      </div>
      <p class="hint">{t("Saved on the keyboard, so it works without OpenGHub. Macros type plain text on a US layout.")}</p>
    {/if}
  {/snippet}

  {#snippet stage()}
    {#if data}
      <div class="board">
        {#each data.layout as row, r (r)}
          <div class="krow">
            {#each row as key, i (i)}
              {#if key.led === null && key.label === ""}
                <span class="gap" style:--w={key.width}></span>
              {:else}
                <button
                  class="key"
                  class:changed={key.led !== null && draft[layer][key.led] !== undefined}
                  class:selected={selected === key}
                  style:--w={key.width}
                  disabled={key.led === null}
                  title={key.label}
                  onclick={() => (selected = key)}
                >{keyLabel(key)}</button>
              {/if}
            {/each}
          </div>
        {/each}
      </div>
      <p class="hint">{t(dirty ? "Unsaved changes" : layer === "fn" ? "Fn layer" : "Standard layer")}</p>
    {/if}
  {/snippet}
</DeviceWorkspace>

<style>
  .tabs {
    display: flex;
    gap: 22px;
    border-bottom: 1px solid var(--line);
  }

  .tab {
    padding: 0 0 9px;
    font-size: 13px;
    font-weight: 600;
    letter-spacing: 0.1em;
    text-transform: uppercase;
    color: var(--text-dim);
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
  }

  .tab.active {
    color: var(--text);
    border-bottom-color: var(--cyan);
  }

  .field {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
  }

  .label {
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.08em;
    text-transform: uppercase;
  }

  select,
  input:not([type="checkbox"]) {
    height: 32px;
    padding: 0 8px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: transparent;
    color: inherit;
    font-size: 13px;
    min-width: 0;
  }

  .mods {
    display: flex;
    gap: 12px;
  }

  .mod {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
  }

  .macro {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
  }

  .name {
    flex: 1;
  }

  .delay {
    width: 64px;
  }

  .unit {
    font-size: 11px;
    color: var(--text-dimmer);
  }

  .meter {
    font-size: 11px;
    color: var(--text-dimmer);
  }

  .meter.over {
    color: var(--danger, #e5484d);
  }

  .link {
    font-size: 11px;
    color: var(--text-dim);
    text-decoration: underline;
  }

  .actions {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .wide {
    height: 34px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    font-size: 12px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }

  .wide:disabled {
    opacity: 0.45;
  }

  .wide.accent {
    border-color: var(--accent);
    background: var(--accent);
    color: #fff;
  }

  .wide.danger {
    color: var(--danger, #e5484d);
  }

  .hint {
    font-size: 12px;
    line-height: 1.5;
    color: var(--text-dimmer);
  }

  .error {
    font-size: 12px;
    color: var(--danger, #e5484d);
  }

  .board {
    --u: clamp(26px, 3.4vw, 46px);
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 14px;
    border: 1px solid var(--line-strong);
    border-radius: 14px;
    user-select: none;
  }

  .krow {
    display: flex;
    gap: 4px;
  }

  .gap {
    width: calc(var(--w) * var(--u) + (var(--w) - 1) * 4px);
    flex: none;
  }

  .key {
    width: calc(var(--w) * var(--u) + (var(--w) - 1) * 4px);
    height: var(--u);
    flex: none;
    padding: 0 2px;
    border: 1px solid var(--line-strong);
    border-radius: 6px;
    font-size: 10px;
    font-weight: 700;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .key.changed {
    border-color: var(--accent);
    color: var(--accent);
  }

  .key.selected {
    outline: 2px solid var(--cyan);
    outline-offset: 1px;
  }

  .key:disabled {
    opacity: 0.5;
  }
</style>
