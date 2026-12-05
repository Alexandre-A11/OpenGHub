# JBL Quantum headsets

OpenGHub drives the **JBL Quantum 910 Wireless** through its USB dongle (`0ecb:2088`, also `0ecb:209c`). The headset is not a HID++ device; its protocol is handled in [`src-tauri/src/jbl.rs`](../src-tauri/src/jbl.rs) next to the HID++ layer.

## What works

| | Over the dongle | Bluetooth |
| --- | --- | --- |
| Battery, microphone state, game/chat dial, firmware | yes | no |
| Noise cancelling: off / on / TalkThru | yes | no |
| Spatial sound on the headset: off / fixed / head tracking | yes | no |
| Sidetone (4 steps) | yes | no |
| Lights on / off | yes | no |
| Light colours and effects | not yet | no |
| Equalizer | not yet (see below) | no |

The card goes offline when the headset is switched off and comes back when it is switched on; the dongle stays plugged in, so the app re-reads the headset every few seconds. Changes made with the buttons on the headset show up on the page within that time.

The headset needs the udev rule (the app offers to install it; it covers both dongle ids).

## Protocol in short

The dongle's HID interface 5 carries short reports, `[report id, value...]`:

- **Feature reports** hold the settings. A setting is written to one id and read back from the id just below it.
- **Input reports** are pushed when something changes on the headset.

| Setting | Write | Read | Values |
| --- | --- | --- | --- |
| Noise cancelling | feature `0x46` | `0x45` | 0 off, 1 on, 2 TalkThru |
| Lights | feature `0x4b` | `0x4a` | 0 off, 1 on |
| Sidetone | feature `0x5d` | `0x5c` | 0 off to 3 high |
| Spatial sound | **output** `0x72` `[mode, FF]` | feature `0x72` | 0 off, 1 fixed, 2 head tracking |
| Battery | | `0x49` | percent, in steps of 5 |
| Microphone | | `0x67` | 1 = boom down and unmuted |
| Game/chat dial | | `0x62` | 0 all chat, 8 even, 16 all game |
| Link | | `0x68` | non-zero while the headset is connected |
| Firmware | | `0x51` | four `major.minor.patch` triplets |
| Serial | | `0x61` | 16 ASCII characters |

## Keeping writes safe

- **No generic "send a report" call exists.** Each setting has its own function, writes one id, and only takes the values JBL's own app sends.
- **Hands off the firmware and command channels.** `0xF0`-`0xFB` and `0x9A` look like the firmware-update path, output `0x06` is an internal command channel. None of them is read or written; a unit test checks the write ids against them.
- **A read is only trusted when the reply echoes the id asked for.** The dongle answers an id it does not have with the nearest lower one.
- **Every change is read back.** The dongle relays settings over the radio and now and then drops one without any error on the USB side. A change is read back until it shows, sent once more if it does not, and reported as an error otherwise, so the page never shows a setting the headset does not have.

The settings are kept by the headset, not written to non-volatile memory by the app.

## The equalizer

JBL's app does not send the equalizer or its PC surround to the headset: recordings of it show no write at all. It processes the sound on Windows. On Linux that would be a PipeWire filter, which is planned separately.

Check a headset without changing anything:

```sh
cd src-tauri
cargo run --example jbl                       # every report, raw and decoded
cargo run --example jbl -- --anc talkthru     # one verified change, then read back
```

## Credits

The report map was worked out on the Quantum 810 and 910P by [QuantumEngine](https://github.com/sidmax7/QuantumEngine), [jbl-quantum-engine-linux](https://github.com/umarabdullah23/jbl-quantum-engine-linux) and [HeadsetControlLinux](https://github.com/AEVYEN/HeadsetControlLinux). OpenGHub re-implements it from their notes and checked each report on a Quantum 910; the read-back and retry on writes is new here.
