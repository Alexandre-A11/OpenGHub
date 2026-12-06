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
| Light colours and effects (logo and ring) | yes | no |
| Equalizer (10 bands, presets) | yes, on the PC (see below) | yes, on the PC |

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
| Lighting zone | feature `0x4c` `[zone, speed, colours]` | cannot be read | zone 0 logo, 1 ring; speed byte = 125 - speed (25-100) |
| Lighting colour | feature `0x4d` `[zone, index, R, G, B, effect, start]` | cannot be read | one per colour; the colours share a 10-segment cycle |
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

## Lighting

Effects, by the numbers JBL's app sends: 0 breathing, 1 solid, 2 wave, 3 glitch, 4 spin clockwise, 5 spin counter-clockwise, 6 rise. The last three move around the ring and are not offered on the logo.

- **Off, frames, on.** The headset takes lighting frames only while its lights are off and shows them when they come on, so the app switches them off (confirmed), waits 150 ms, sends the frames 20 ms apart and switches them on again (confirmed).
- **At most five colours per zone.** One community source sends ten; another found that more than five leaves the lighting controller stuck until the headset restarts.
- **Brightness** is not a headset setting: the colours of the solid effect are dimmed before they are sent, every channel by the same amount so the hue holds. The animations run at full brightness either way.
- **Kept by the app.** The headset cannot report its lighting and forgets it when switched off. The app keeps the last lighting per headset and sends it again when the headset comes back on with its lights on.

## The equalizer

JBL's app does not send the equalizer to the headset: recordings of it show no write at all. It processes the sound on Windows, so OpenGHub does the same on Linux with PipeWire ([`src-tauri/src/equalizer.rs`](../src-tauri/src/equalizer.rs)):

- Switching it on starts a small `pipewire -c` client with a filter-chain, which adds an output named "JBL Quantum 910 (EQ)". Sound sent there runs through a pre-gain and ten biquad bands (31 Hz to 16 kHz, a shelf at each end) and on to the headset's own output.
- If the headset was the default output, the EQ output takes its place while the equalizer is on and hands it back when it is switched off.
- Moving a band retunes the running filter through `pw-cli set-param`, without a restart or a gap in the sound.
- The pre-gain leaves headroom for the largest boost, so boosting a band does not clip; the price is that the rest gets quieter by the same amount.
- Only filters built into PipeWire are used. The client is tied to the app (`PR_SET_PDEATHSIG`), so it goes away even if the app crashes, and the equalizer comes back with the app and when the headset is switched on.
- Presets for games and films: Flat, Bass boost, Footsteps, Voice, Movies, Treble boost. For music: Rock, Pop, Electronic, Hip-hop, Jazz, Classical, Acoustic, and Loudness for listening quietly. The music curves stay within +6 dB, so the pre-gain costs little volume.

The filter-chain names its input and output explicitly: the pre-gain is a mixer with eight inputs, and left to guess, PipeWire wires none of them.

Test it without the app (`<pattern>` is part of an output's PipeWire name):

```sh
cargo run --example eq -- <pattern> 6 10   # EQ output with 62 Hz at +6 dB for 10 s
```

Check a headset without changing anything:

```sh
cd src-tauri
cargo run --example jbl                       # every report, raw and decoded
cargo run --example jbl -- --anc talkthru     # one verified change, then read back
```

## Credits

The report map was worked out on the Quantum 810 and 910P by [QuantumEngine](https://github.com/sidmax7/QuantumEngine), [jbl-quantum-engine-linux](https://github.com/umarabdullah23/jbl-quantum-engine-linux) and [HeadsetControlLinux](https://github.com/AEVYEN/HeadsetControlLinux). OpenGHub re-implements it from their notes and checked each report on a Quantum 910; the read-back and retry on writes is new here.
