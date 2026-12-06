/**
 * An approximate, animated picture of an AULA firmware effect on the drawn
 * keyboard. The board renders its effects itself and cannot report them, so
 * this only shows the character of each one (still, breathing, a wave, a
 * ripple, twinkling keys, a colour wheel) in the chosen colour and speed.
 */
import type { AulaKeyColours, AulaLighting } from "$lib/types";

type Rgb = [number, number, number];

/** Matrix place of an LED: `6 × column + row`, row 0 on top. */
const COLS = 15;
const ROWS = 6;
const CX = (COLS - 1) / 2;
const CY = (ROWS - 1) / 2;

function hue(h: number): Rgb {
  const x = ((h % 1) + 1) % 1;
  const k = (n: number) => (n + x * 6) % 6;
  const f = (n: number) => 1 - Math.max(0, Math.min(k(n), 4 - k(n), 1));
  return [Math.round(f(5) * 255), Math.round(f(3) * 255), Math.round(f(1) * 255)];
}

function scale([r, g, b]: Rgb, k: number): Rgb {
  const c = Math.max(0, Math.min(1, k));
  return [Math.round(r * c), Math.round(g * c), Math.round(b * c)];
}

/** A steady pseudo-random number per key and slot, so twinkles do not flicker. */
function noise(led: number, slot: number): number {
  const x = Math.sin(led * 12.9898 + slot * 78.233) * 43758.5453;
  return x - Math.floor(x);
}

/** How each firmware effect moves, by its id. */
type Motion = "off" | "still" | "breathe" | "cycle" | "ripple" | "twinkle" | "wheel" | "sweep" | "fall";
const MOTION: Record<number, Motion> = {
  0: "off",
  1: "still",
  2: "breathe",
  3: "cycle",
  4: "ripple",
  5: "twinkle",
  6: "wheel",
  7: "ripple",
  8: "twinkle",
  9: "sweep",
  10: "sweep",
  11: "sweep",
  12: "ripple",
  13: "sweep",
  14: "sweep",
  15: "wheel",
  16: "fall",
  17: "ripple",
  18: "twinkle",
};

/**
 * Colours for every lit key at time `t` (seconds). `takesColour` is false for
 * effects that paint their own colours; those, and the colour cycle, use hues.
 */
export function effectFrame(
  leds: number[],
  lighting: AulaLighting,
  colour: Rgb,
  takesColour: boolean,
  maxBrightness: number,
  maxSpeed: number,
  t: number,
): AulaKeyColours {
  const motion = MOTION[lighting.effect] ?? "still";
  const out: AulaKeyColours = {};
  if (motion === "off") return out;
  const bright = maxBrightness ? 0.15 + (0.85 * lighting.brightness) / maxBrightness : 1;
  const speed = 0.4 + (1.6 * lighting.speed) / Math.max(1, maxSpeed);
  const s = t * speed;
  const hues = lighting.rainbow || !takesColour;
  for (const led of leds) {
    const col = Math.floor(led / ROWS);
    const row = led % ROWS;
    const x = col / (COLS - 1);
    const dist = Math.hypot(col - CX, (row - CY) * 1.2) / Math.hypot(CX, CY * 1.2);
    let level = 1;
    let h = 0;
    switch (motion) {
      case "still":
        h = x * 0.8;
        break;
      case "breathe":
        level = 0.5 - 0.5 * Math.cos(s * 2.5);
        h = s * 0.05;
        break;
      case "cycle":
        h = s * 0.12;
        break;
      case "ripple": {
        const phase = (s * 0.6) % 1;
        level = Math.max(0, 1 - Math.abs(dist - phase) * 5);
        h = dist * 0.7 + s * 0.05;
        break;
      }
      case "twinkle": {
        const slot = Math.floor(s * 2);
        const on = noise(led, slot) > 0.8;
        const fade = 1 - ((s * 2) % 1);
        level = on ? fade : 0;
        h = noise(led, slot + 1);
        break;
      }
      case "wheel": {
        const angle = Math.atan2(row - CY, col - CX) / (2 * Math.PI);
        h = angle + s * 0.15;
        // In one colour, the turning wheel shows as brighter and darker spokes.
        level = hues ? 1 : 0.3 + 0.7 * (0.5 + 0.5 * Math.cos(2 * Math.PI * h));
        break;
      }
      case "sweep": {
        const phase = (s * 0.5) % 1.4;
        level = Math.max(0.08, 1 - Math.abs(x - phase + 0.2) * 4);
        h = x * 0.8 + s * 0.05;
        break;
      }
      case "fall": {
        const phase = (s * 0.6 + col * 0.13) % 1;
        level = Math.max(0.1, 1 - Math.abs(row / (ROWS - 1) - phase) * 3);
        h = x * 0.8;
        break;
      }
    }
    const base = hues ? hue(h) : colour;
    const c = scale(base, level * bright);
    if (c[0] + c[1] + c[2] > 0) out[led] = c;
  }
  return out;
}
