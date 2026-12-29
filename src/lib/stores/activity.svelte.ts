/**
 * What the app is busy with, for the indicator in the corner.
 *
 * Commands register here through `api.ts`, backend work through `activity`
 * events. Quick work stays invisible: the indicator only appears once
 * something has been running for a moment, and then says how it ended.
 */

/** Work shorter than this is not worth showing. */
const SHOW_AFTER = 250;
/** Once shown, long enough to be read. */
const MIN_VISIBLE = 600;
const DONE_VISIBLE = 1800;

/** Commands that talk to hardware or the network: what the user reads. */
const LABELS: Record<string, string> = {
  get_connected_devices: "Reading devices",
  set_active_profile: "Applying profile",
  restore_profiles: "Applying profile",
  read_device_dpi: "Reading the sensor",
  set_device_dpi: "Applying DPI",
  set_polling_rate: "Applying report rate",
  set_onboard_mode: "Switching memory mode",
  set_device_settings: "Applying device settings",
  set_device_lighting: "Applying lighting",
  set_per_key_lighting: "Applying lighting",
  reapply_lighting: "Applying lighting",
  aula_set_lighting: "Applying lighting",
  jbl_set_lighting: "Applying lighting",
  aula_set_keymap: "Applying assignments",
  apply_assignments: "Applying assignments",
  apply_onboard_macros: "Applying assignments",
  jbl_set_equalizer: "Applying equalizer",
  jbl_apply: "Applying device settings",
  write_profile_to_slot: "Writing to the device memory",
  restore_onboard_memory: "Writing to the device memory",
  backup_onboard_memory: "Reading the device memory",
  get_onboard_slots: "Reading the device memory",
  refresh_application_database: "Loading the game catalogue",
  get_community_index: "Loading community profiles",
  preview_community_profile: "Loading community profiles",
  refresh_firmware_catalog: "Checking firmware",
  fetch_aula_photo: "Downloading device artwork",
  import_ghub_settings: "Importing settings",
};

/** The same work, once finished. */
const FINISHED: Record<string, string> = {
  "Reading devices": "Devices up to date",
  "Applying profile": "Profile applied",
  "Reading the sensor": "Sensor read",
  "Applying DPI": "DPI applied",
  "Applying report rate": "Report rate applied",
  "Switching memory mode": "Memory mode switched",
  "Applying device settings": "Device settings applied",
  "Applying lighting": "Lighting applied",
  "Applying assignments": "Assignments applied",
  "Applying equalizer": "Equalizer applied",
  "Writing to the device memory": "Device memory written",
  "Reading the device memory": "Device memory read",
  "Loading the game catalogue": "Game catalogue loaded",
  "Loading community profiles": "Community profiles loaded",
  "Checking firmware": "Firmware checked",
  "Downloading device artwork": "Artwork download finished",
  "Importing settings": "Settings imported",
};

interface Work {
  label: string;
  subject: string | null;
}

export interface BackendActivity extends Work {
  key: number;
  active: boolean;
}

class ActivityStore {
  /** What the indicator shows; null hides it. */
  shown = $state<(Work & { state: "busy" | "done" }) | null>(null);

  #running = new Map<string, Work>();
  #next = 0;
  #shownAt = 0;
  #failed = false;
  #timer: ReturnType<typeof setTimeout> | undefined;

  /** Follows a command until it settles. Commands without a label pass through. */
  async track<T>(command: string, work: Promise<T>): Promise<T> {
    const label = LABELS[command];
    if (!label) return work;
    const key = `c${++this.#next}`;
    this.#begin(key, { label, subject: null });
    try {
      const result = await work;
      this.#end(key, false);
      return result;
    } catch (e) {
      // The caller reports the error; saying "done" here would contradict it.
      this.#end(key, true);
      throw e;
    }
  }

  backend({ key, label, subject, active }: BackendActivity) {
    if (active) this.#begin(`b${key}`, { label, subject });
    else this.#end(`b${key}`, false);
  }

  #begin(key: string, work: Work) {
    if (this.#running.size === 0) this.#failed = false;
    this.#running.set(key, work);
    if (this.shown?.state === "busy") this.#showLatest();
    else if (this.#running.size === 1) this.#after(SHOW_AFTER, () => this.#showLatest());
  }

  #end(key: string, failed: boolean) {
    if (!this.#running.delete(key)) return;
    this.#failed ||= failed;
    if (this.#running.size > 0) {
      if (this.shown?.state === "busy") this.#showLatest();
      return;
    }
    if (this.shown?.state !== "busy") {
      // Finished before it was worth showing.
      if (!this.shown) clearTimeout(this.#timer);
      else this.#after(DONE_VISIBLE, () => (this.shown = null));
      return;
    }
    const wait = Math.max(0, MIN_VISIBLE - (Date.now() - this.#shownAt));
    this.#after(wait, () => {
      if (this.#failed || !this.shown) {
        this.shown = null;
        return;
      }
      this.shown = { ...this.shown, label: FINISHED[this.shown.label] ?? "Done", state: "done" };
      this.#after(DONE_VISIBLE, () => (this.shown = null));
    });
  }

  #showLatest() {
    const latest = [...this.#running.values()].at(-1);
    if (!latest) return;
    clearTimeout(this.#timer);
    if (this.shown?.state !== "busy") this.#shownAt = Date.now();
    this.shown = { ...latest, state: "busy" };
  }

  #after(ms: number, run: () => void) {
    clearTimeout(this.#timer);
    this.#timer = setTimeout(run, ms);
  }
}

export const activity = new ActivityStore();
