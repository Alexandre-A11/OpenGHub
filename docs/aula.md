# AULA keyboards

OpenGHub drives the **AULA F75** over its USB cable. The keyboard is not a HID++ device; it has its own protocol, handled in [`src-tauri/src/aula.rs`](../src-tauri/src/aula.rs) next to the HID++ layer.

## What works

| | Cable (`258a:010c`) | 2.4 GHz receiver (`3554:fa09`) | Bluetooth |
| --- | --- | --- | --- |
| Detection, model check | yes | no | no |
| Effect, brightness, speed | yes | no | no |
| Colour / colour cycle | yes | no | no |
| Per-key colours | yes | no | no |
| Key remapping, Fn layer, macros | yes | no | no |

Settings are stored on the keyboard, so they stay when OpenGHub is closed or the keyboard moves to another computer. The per-key colours are also kept per profile in the app, since the board cannot report them.

The device page has three buttons: **Lighting** for the firmware effects, **Assignments** to remap keys and write macros, and **Per key** to paint the keys (click or drag with the brush colour; *Fill all* and *Clear*). Painting switches the keyboard to its per-key mode; picking an effect on the Lighting page switches back, and the painted colours return when per-key is picked again.

The keyboard shows up as "BY Tech Gaming Keyboard". It needs the udev rule (the app offers to install it; it covers both the cable and the receiver).

## Protocol in short

Every command is HID **feature report `0x06`**, 520 bytes, on the vendor interface (interface 1):

```text
[0]=06 [1]=cmd [2]=page [3]=00 [4]=01 [5]=00 [6..7]=payload length (LE) [8..]=payload
```

A read sends that header, then fetches the reply as a feature report.

| cmd | | |
| --- | --- | --- |
| `0x82` page 1 | device info | reply byte 13 is the model, `0xCD` on an F75 |
| `0x84` / `0x04` | read / write config | 128 bytes ending in `5A A5` |
| `0x0a` | colour palette | 512 bytes, write-only: effect *e* has seven RGB colours at `21·e`, signature at 506 |
| `0x03` page 0-3 | key map | 512 bytes per layer (base, Fn, Fn2, unused), write-only: four bytes per key, ending `00 00 5A A5` |
| `0x05` | macros | at most 512 bytes, write-only: a table of `(offset, length)`, then each macro's name and events |
| `0x06` | per-key colours | 378 bytes, write-only: an R plane, a G plane and a B plane of 126 bytes, one byte per LED |

In the config block, byte 10 is the effect and byte 9 the per-key flag. Effect *e* keeps its brightness (0-9) at `56 + 2e` and `speed << 4 | colour slot` at `57 + 2e`; slot 7 means colour cycle.

**Per key** is effect 21 with byte 9 set to 1 and byte 59 at `0x47` (with only the first two, the board goes dark). An LED's index is its place in the key matrix, column by column: `6 × column + row`, so Esc is 0, `` ` `` 1, Tab 2, and F1 12. The F75 lights 80 of the 126 slots; the knob has no light. The plane layout was confirmed on an F75 by painting Esc red, 1 green and Tab blue.

## Key map and macros

On the **Assignments** page a key on the standard or the Fn layer can send another key (with Ctrl, Shift, Alt or Win), a media key, a macro, or nothing. Changes are collected and written together with *Save to keyboard*; *Restore factory map* puts the factory map back.

A key-map entry is `00 mods 00 usage` for a key, `02 00 hi lo` for a media key, `03 01 01 n` for macro *n* and `00 00 00 00` for nothing; the index is the same matrix index the lighting uses. A macro event is four bytes, `[down << 7 | type << 4 | delay 19..16] [delay 15..8] [delay 7..0] [HID code]`, the delay in milliseconds. The app's macros type a text on a US layout, Shift pressed around capitals and symbols. Details in [`src-tauri/src/aula_keymap.rs`](../src-tauri/src/aula_keymap.rs).

Neither table can be read back, so:

- **The app keeps the key map**, per keyboard and not per profile, since every change is a write to the keyboard's memory.
- **Every write is whole and starts from the factory map**, the one OpenAula checked byte for byte against the vendor app's reset, with the changes on top. A table is never assembled from nothing.
- **The Fn key cannot be moved** on the standard layer, so the Fn layer is always within reach.
- **Only the four entry types above are written.** The factory map's own system and lighting functions stay as they are.
- **Macros are checked before anything is sent**: they must fit in 512 bytes and use characters a US layout can type.

Confirmed on an F75 by turning Caps Lock into Esc and back.

## Keeping writes safe

The config block lives in non-volatile memory on the chip that also scans the keys. A wrong block has stopped F75s from typing until their firmware was reflashed. So:

- **Only a block just read from the same keyboard is written.** It must end in `5A A5` and must not show the known "shifted" corruption (bytes 13-20 repeating bytes 0-7). A busy keyboard can return a damaged copy; the read is retried, never written back.
- **Only the lighting bytes change**: the effect, the per-key flag, and that effect's brightness and speed/slot (plus byte 59 for per key). Unit tests check that nothing else moves.
- **One colour frame, never a stream.** Frames sent back to back blank the board, and the firmware repaints from its config about 400 ms after a config write, wiping a frame sent sooner. So the app waits out the repaint and sends the colours once, after painting pauses for half a second. Only indices of real keys are accepted.
- **No unknown commands.** Several read commands return firmware code, so their write counterparts would overwrite it. Discovery only uses the two reads the vendor app makes itself.
- **Colour picks are debounced**, so dragging the colour wheel is one write, not dozens.
- **The receiver is not written to.** Its protocol differs, and a block from one link written over the other is what bricked boards.

Check a keyboard without changing anything:

```sh
cd src-tauri
cargo run --example aula                   # model byte, lighting, raw config block
cargo run --example aula -- --brightness 5 # changes only the current effect's brightness
cargo run --example aula -- --keytest      # per key: Esc red, 1 green, Tab blue
cargo run --example aula -- --remap-test   # Caps Lock types Esc
cargo run --example aula -- --remap-reset  # factory key map
```

## Credits

The protocol was worked out by [OpenAula](https://github.com/veekk/openaula) (GPL-3.0) and [keylux-linux](https://github.com/headblade-dev/keylux-linux) (MIT/Apache-2.0), among others. OpenGHub re-implements it from their documentation; no code is copied from the GPL project.
