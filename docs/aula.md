# AULA keyboards

OpenGHub drives the **AULA F75** over its USB cable. The keyboard is not a HID++ device; it has its own protocol, handled in [`src-tauri/src/aula.rs`](../src-tauri/src/aula.rs) next to the HID++ layer.

## What works

| | Cable (`258a:010c`) | 2.4 GHz receiver (`3554:fa09`) | Bluetooth |
| --- | --- | --- | --- |
| Detection, model check | yes | no | no |
| Effect, brightness, speed | yes | no | no |
| Colour / colour cycle | yes | no | no |
| Per-key colours | not yet | no | no |
| Key remapping, Fn layers, macros | not yet | no | no |

Settings are stored on the keyboard, so they stay when OpenGHub is closed or the keyboard moves to another computer.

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

In the config block, byte 10 is the effect and byte 9 the per-key flag. Effect *e* keeps its brightness (0-9) at `56 + 2e` and `speed << 4 | colour slot` at `57 + 2e`; slot 7 means colour cycle.

## Keeping writes safe

The config block lives in non-volatile memory on the chip that also scans the keys. A wrong block has stopped F75s from typing until their firmware was reflashed. So:

- **Only a block just read from the same keyboard is written.** It must end in `5A A5` and must not show the known "shifted" corruption (bytes 13-20 repeating bytes 0-7). A busy keyboard can return a damaged copy; the read is retried, never written back.
- **Only the lighting bytes change**: the effect, the per-key flag, and that effect's brightness and speed/slot. Unit tests check that nothing else moves.
- **No unknown commands.** Several read commands return firmware code, so their write counterparts would overwrite it. Discovery only uses the two reads the vendor app makes itself.
- **Colour picks are debounced**, so dragging the colour wheel is one write, not dozens.
- **The per-key mode is never selected** until its colour layout is confirmed on hardware (two community sources disagree on it).
- **The receiver is not written to.** Its protocol differs, and a block from one link written over the other is what bricked boards.

Check a keyboard without changing anything:

```sh
cd src-tauri
cargo run --example aula                   # model byte, lighting, raw config block
cargo run --example aula -- --brightness 5 # changes only the current effect's brightness
```

## Credits

The protocol was worked out by [OpenAula](https://github.com/veekk/openaula) (GPL-3.0) and [keylux-linux](https://github.com/headblade-dev/keylux-linux) (MIT/Apache-2.0), among others. OpenGHub re-implements it from their documentation; no code is copied from the GPL project.
