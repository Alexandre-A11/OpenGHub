/**
 * What an AULA key can be set to: HID keyboard usages and media (consumer)
 * usages, with labels, and the label of an action for the keyboard drawing.
 */
import type { AulaKeyAction, AulaMacro } from "$lib/types";

export const KEY_USAGES: { usage: number; label: string }[] = [
  { usage: 0, label: "None (modifiers only)" },
  ..."ABCDEFGHIJKLMNOPQRSTUVWXYZ".split("").map((c, i) => ({ usage: 0x04 + i, label: c })),
  ..."1234567890".split("").map((c, i) => ({ usage: 0x1e + i, label: c })),
  { usage: 0x28, label: "Enter" },
  { usage: 0x29, label: "Esc" },
  { usage: 0x2a, label: "Backspace" },
  { usage: 0x2b, label: "Tab" },
  { usage: 0x2c, label: "Space" },
  { usage: 0x2d, label: "-" },
  { usage: 0x2e, label: "=" },
  { usage: 0x2f, label: "[" },
  { usage: 0x30, label: "]" },
  { usage: 0x31, label: "\\" },
  { usage: 0x33, label: ";" },
  { usage: 0x34, label: "'" },
  { usage: 0x35, label: "`" },
  { usage: 0x36, label: "," },
  { usage: 0x37, label: "." },
  { usage: 0x38, label: "/" },
  { usage: 0x39, label: "Caps Lock" },
  ...Array.from({ length: 12 }, (_, i) => ({ usage: 0x3a + i, label: `F${i + 1}` })),
  { usage: 0x46, label: "Print Screen" },
  { usage: 0x47, label: "Scroll Lock" },
  { usage: 0x48, label: "Pause" },
  { usage: 0x49, label: "Insert" },
  { usage: 0x4a, label: "Home" },
  { usage: 0x4b, label: "Page Up" },
  { usage: 0x4c, label: "Delete" },
  { usage: 0x4d, label: "End" },
  { usage: 0x4e, label: "Page Down" },
  { usage: 0x4f, label: "Right" },
  { usage: 0x50, label: "Left" },
  { usage: 0x51, label: "Down" },
  { usage: 0x52, label: "Up" },
  { usage: 0x53, label: "Num Lock" },
  { usage: 0x54, label: "Keypad /" },
  { usage: 0x55, label: "Keypad *" },
  { usage: 0x56, label: "Keypad -" },
  { usage: 0x57, label: "Keypad +" },
  { usage: 0x58, label: "Keypad Enter" },
  ...Array.from({ length: 9 }, (_, i) => ({ usage: 0x59 + i, label: `Keypad ${i + 1}` })),
  { usage: 0x62, label: "Keypad 0" },
  { usage: 0x63, label: "Keypad ." },
  { usage: 0x65, label: "Menu" },
  ...Array.from({ length: 12 }, (_, i) => ({ usage: 0x68 + i, label: `F${i + 13}` })),
];

export const MEDIA_USAGES: { usage: number; label: string }[] = [
  { usage: 0xcd, label: "Play / Pause" },
  { usage: 0xb5, label: "Next track" },
  { usage: 0xb6, label: "Previous track" },
  { usage: 0xb7, label: "Stop" },
  { usage: 0xe2, label: "Mute" },
  { usage: 0xe9, label: "Volume up" },
  { usage: 0xea, label: "Volume down" },
  { usage: 0x192, label: "Calculator" },
  { usage: 0x18a, label: "Mail" },
  { usage: 0x223, label: "Browser home" },
];

/** Modifier bits as the board takes them (left-hand keys). */
export const MODS: { bit: number; label: string }[] = [
  { bit: 0x01, label: "Ctrl" },
  { bit: 0x02, label: "Shift" },
  { bit: 0x04, label: "Alt" },
  { bit: 0x08, label: "Win" },
];

/** Short label for the keyboard drawing. */
export function actionLabel(action: AulaKeyAction, macros: AulaMacro[]): string {
  switch (action.type) {
    case "disabled":
      return "—";
    case "media":
      return MEDIA_USAGES.find((m) => m.usage === action.usage)?.label ?? "Media";
    case "macro":
      return macros[action.index]?.name || `Macro ${action.index + 1}`;
    case "key": {
      const mods = MODS.filter((m) => action.mods & m.bit).map((m) => m.label);
      const key = action.usage ? (KEY_USAGES.find((k) => k.usage === action.usage)?.label ?? "?") : "";
      return [...mods, key].filter(Boolean).join("+") || "—";
    }
  }
}
