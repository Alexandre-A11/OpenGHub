import type { BatteryState, Device } from "$lib/types";

interface Reading extends BatteryState {
  at: number;
}

interface History {
  id: string;
  name: string;
  readings: Reading[];
}

const key = "openghub.batteryHistory.v1";
const retention = 30 * 24 * 60 * 60 * 1000;
const maxReadings = 720;

function load(): History[] {
  try {
    const data: History[] = JSON.parse(localStorage.getItem(key) ?? "[]");
    return data.filter((item) => typeof item.id === "string" && typeof item.name === "string" && Array.isArray(item.readings))
      .map((item) => ({ ...item, readings: item.readings.filter((r) =>
        r && Number.isFinite(r.at) && r.at > 0 && r.at <= Date.now()
          && Number.isFinite(r.percentage) && r.percentage >= 0 && r.percentage <= 100
          && (r.chargeLevel == null || [1, 2, 3, 4].includes(r.chargeLevel))
      ).slice(-maxReadings) }));
  } catch {
    return [];
  }
}

class BatteryHistory {
  devices = $state<History[]>(load());
  storageError = $state(false);

  private save() {
    try {
      localStorage.setItem(key, JSON.stringify(this.devices));
      this.storageError = false;
    } catch {
      this.storageError = true;
    }
  }

  prune() {
    const cutoff = Date.now() - retention;
    if (!this.devices.some((d) => !d.readings.length || d.readings[0].at < cutoff)) return;
    this.devices = this.devices.map((d) => ({ ...d, readings: d.readings.filter((r) => r.at >= cutoff) }))
      .filter((d) => d.readings.length);
    this.save();
  }

  observe(device: Device) {
    const b = device.battery;
    if (device.demo || !device.online || device.connection === "wired" || !b || b.status === "error") return;
    if (b.approximate && !b.percentage && !b.chargeLevel && !b.voltageMv) return;
    this.prune();
    const entry = this.devices.find((d) => d.id === device.id);
    const prev = entry?.readings.at(-1);
    // Repeated snapshots and device updates are not additional measurements.
    if (prev && prev.status === b.status && prev.chargeLevel === b.chargeLevel &&
        prev.approximate === b.approximate && (b.chargeLevel || prev.percentage === b.percentage)) return;
    const reading = { ...b, at: Date.now() };
    if (entry) {
      entry.name = device.name;
      entry.readings.push(reading);
      if (entry.readings.length > maxReadings) entry.readings.shift();
    } else {
      this.devices.push({ id: device.id, name: device.name, readings: [reading] });
    }
    this.save();
  }

  clear(id: string) {
    this.devices = this.devices.filter((d) => d.id !== id);
    this.save();
  }
}

export const batteryHistory = new BatteryHistory();
