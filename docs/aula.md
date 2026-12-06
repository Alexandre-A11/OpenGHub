# AULA keyboards

OpenGHub drives the **AULA F75** over its USB cable. The keyboard is not a HID++ device; it has its own protocol, handled in [`src-tauri/src/aula.rs`](../src-tauri/src/aula.rs) next to the HID++ layer.

## What works

| | Cable (`258a:010c`) | 2.4 GHz receiver (`3554:fa09`) | Bluetooth |
| --- | --- | --- | --- |
| Detection, model check | yes | yes | no |
| Battery | no (charging) | yes, when the keyboard reports it | no |
| Effect, brightness, speed | yes | yes | no |
| Colour / colour cycle | yes | yes | no |
| Per-key colours | yes | yes | no |
| Key remapping, Fn layer, macros | yes | yes | no |
| Lighting that follows the sound | yes | no | no |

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
| `0x08` | live frame | 378 bytes, RGB per LED (`3 × index`), not stored: shown only in the per-key effect |

In the config block, byte 10 is the effect and byte 9 the per-key flag. Effect *e* keeps its brightness (0-9) at `56 + 2e` and `speed << 4 | colour slot` at `57 + 2e`; slot 7 means colour cycle.

**Per key** is effect 21 with byte 9 set to 1 and byte 59 at `0x47` (with only the first two, the board goes dark). An LED's index is its place in the key matrix, column by column: `6 × column + row`, so Esc is 0, `` ` `` 1, Tab 2, and F1 12. The F75 lights 80 of the 126 slots; the knob has no light. The plane layout was confirmed on an F75 by painting Esc red, 1 green and Tab blue.

## Over the 2.4 GHz receiver

Through its receiver the keyboard has the same Lighting, Per key and Assignments pages, plus a 2.4 GHz page with the battery. The receiver is handled in [`src-tauri/src/aula_rx.rs`](../src-tauri/src/aula_rx.rs).

- The receiver takes 20-byte output reports on report `0x13`, `[13, cmd, chunks, index, page << 4 | length, data[14], checksum]`, the checksum being the sum of bytes 0-18, on interface 1. Payloads go in 14-byte chunks; replies come back the same way.
- The payloads are the cable's, under other command bytes: settings `0x04` (read with `0x44`), palette `0x09`, per-key colours `0x02` (padded to 384 bytes), key map `0x01` (layer in the high nibble of byte 4), macros `0x03`.
- **Identification** is the info request `13 05 01 00 00 … 19`, which the vendor app sends at startup; payload byte 5 is the model, `0xCD`. The receiver id is used by other keyboards, so only one that answers `0xCD` is taken. A sleeping keyboard does not answer; the app asks again on its next scans until it wakes.
- **Battery** cannot be asked for. The keyboard sends `13 0a …` with data `05 level flags` when something changes (woken up, plugged in), flags bit 4 meaning charging; the app shows the last one. Seen on an F75: `05 64 01`, 100 %, not charging.

### Keeping radio writes safe

The radio now and then delivers a chunk twice, and the cable's settings block written over it (byte 14 `00` instead of `01`) stopped F75s typing until their firmware was reflashed. So:

- **Settings are read twice** and trusted only when both copies are whole, identical and pass the usual checks. A chunk that arrives twice lands on its own index, and a reply whose chunk count changes midway is thrown away.
- **Byte 14 names the link**: `00` on the cable, `01` over the radio (both seen on an F75). A block is written only over the link its byte 14 names, on either side, and the app never changes that byte. A unit test with a simulated keyboard checks both directions.
- **Every chunk is confirmed**: the keyboard echoes each one, and it is resent (up to four times) until the echo matches byte for byte; otherwise the write stops with an error.
- **Settings are read back** 800 ms after a write and must match what was written.
- **Only the standard and Fn layers** of the key map go over the radio; the other two have never been seen there, so an empty one is skipped and anything else refused. The Fn2 layer and repairs need the cable.

Confirmed on an F75 over its receiver: brightness 9 to 5 and back read, Caps Lock as Esc and the factory map again.

Check it without the app:

```sh
cargo run --example aula_rx                   # model byte, settings (read twice), battery
cargo run --example aula_rx -- --brightness 5 # one verified settings write
cargo run --example aula_rx -- --remap-test   # Caps Lock types Esc; --remap-reset undoes it
```

## Lighting that follows the sound

On the **Lighting** page, *React to sound* paints the keys from whatever the computer is playing (the default output's monitor, recorded with `parec` and analysed in the app). Styles: **Pulse** (the whole keyboard), **Spectrum** (one frequency band per column, optionally mirrored, with peak markers), **Wave** (from the middle out), **Beat** (a ring on each bass hit) and **Meter** (a volume bar). Colours come from three band colours, a rainbow, a green-to-red level scale, fire or one colour; brightness, sensitivity, fall speed and a background colour for the dark keys can be set.

Turning it on puts the keyboard in its per-key effect once, then streams `0x08` frames at most every 50 ms (the vendor app's floor is about 45 ms), sending an unchanged frame only every 2 s. Frames are volatile: confirmed on an F75 by power-cycling it mid-stream, after which it showed only the stored per-key colours. So streaming does not wear the keyboard's memory. Turning it off, or picking an effect in the app or the tray, ends it; turning it off writes the profile's lighting back. The setting is per keyboard and resumes when the keyboard is plugged in again.

It needs the cable: over the 2.4 GHz receiver, live frames arrive late and out of order, so the switch is disabled there. Details in [`src-tauri/src/aula_fx.rs`](../src-tauri/src/aula_fx.rs).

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
