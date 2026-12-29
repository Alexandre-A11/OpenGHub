<script lang="ts">
  import { t } from "$lib/i18n.svelte";
  import { activity } from "$lib/stores/activity.svelte";
  import { ui } from "$lib/stores/ui.svelte";
  import Icon from "./Icon.svelte";
</script>

<div class="stack" role="status" aria-live="polite">
  {#each ui.toasts as toast (toast.id)}
    <div class="toast {toast.tone}">
      <Icon name={toast.tone === "error" ? "alert" : toast.tone === "success" ? "check" : "info"} size={15} />
      <span>{toast.message}</span>
      <button onclick={() => ui.dismiss(toast.id)} aria-label={t("Dismiss")}>
        <Icon name="close" size={13} />
      </button>
    </div>
  {/each}
  {#if activity.shown}
    {@const work = activity.shown}
    <div class="toast busy" class:done={work.state === "done"}>
      {#if work.state === "done"}
        <Icon name="check" size={15} />
      {:else}
        <span class="spinner" aria-hidden="true"></span>
      {/if}
      <span>
        {t(work.label)}{work.subject ? ` · ${work.subject}` : ""}{work.state === "done" ? "" : "…"}
      </span>
    </div>
  {/if}
</div>

<style>
  .stack {
    position: fixed;
    right: 20px;
    bottom: 20px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 80;
    pointer-events: none;
  }

  .toast {
    display: flex;
    align-items: center;
    gap: 10px;
    max-width: 420px;
    padding: 11px 12px;
    border: 1px solid var(--line);
    border-left: 3px solid var(--text-dim);
    border-radius: var(--radius-sm);
    background: #161616;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.55);
    font-size: 13px;
    pointer-events: auto;
    animation: rise 180ms var(--ease);
  }

  .toast.error {
    border-left-color: var(--danger);
  }
  .toast.success {
    border-left-color: var(--success);
  }
  .toast.info {
    border-left-color: var(--accent);
  }

  .toast > span:not(.spinner) {
    flex: 1;
  }

  .toast.busy {
    align-self: flex-end;
    padding-right: 16px;
    border-left-color: var(--accent);
  }
  .toast.busy.done {
    border-left-color: var(--success);
  }

  .spinner {
    flex: none;
    width: 15px;
    height: 15px;
    border: 2px solid var(--line-strong);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 800ms linear infinite;
  }

  @keyframes spin {
    to { transform: rotate(360deg); }
  }

  @media (prefers-reduced-motion: reduce) {
    .toast { animation: none; }
    .spinner { animation-duration: 2.4s; }
  }

  .toast button {
    color: var(--text-dimmer);
  }

  .toast button:hover {
    color: var(--text);
  }

  @keyframes rise {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }
</style>
