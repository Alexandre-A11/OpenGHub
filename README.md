<p align="center">
  <img src="static/logo.svg" width="96" alt="OpenGHub Plus logo">
</p>

<h1 align="center">OpenGHub Plus</h1>

<p align="center">
  Logitech G HUB for Linux — open source, native, no kernel module.<br>
  DPI, polling rate, LIGHTSYNC, button assignments, macros, on-board profiles, racing wheels with force feedback, Lua scripting and firmware updates, in the interface you already know.<br>
  This maintained fork also drives gear from other brands, starting with the <b>AULA F75</b> keyboard and the <b>JBL Quantum 910</b> headset.
</p>

<p align="center">
  <a href="https://github.com/Alexandre-A11/OpenGHub/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Alexandre-A11/OpenGHub?label=release"></a>
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
</p>

<p align="center">
  <img src="docs/screenshots/devices.png" width="860" alt="OpenGHub's device list">
</p>

---

OpenGHub talks to Logitech peripherals directly over **HID++ 2.0** through `hidraw`, the way G HUB does on Windows — so the things the device itself supports work exactly as they do there, and the things G HUB does in software are done here in userspace. Built with Tauri 2, Svelte 5 and Rust.

## About this fork

OpenGHub Plus is a maintained fork of [OpenGHub](https://github.com/Slyvan25/OpenGHub), created by Slyvan25 and no longer updated. It keeps the same app (binary `openghub`, configuration in `~/.config/openghub`), so switching from the original keeps your profiles. It keeps the app working and widens it to devices from other brands, each through its own protocol module next to the HID++ one.

What it adds so far:

- **DPI that stays put.** The selected stage is sent to the mouse when the app starts, on every profile switch, and again when a wireless mouse wakes from sleep (it reloads its on-board DPI then). Before, the mouse ran at its on-board DPI until the stage was clicked again.
- **Starts with your session.** An app started at login before the receiver or a sleeping mouse answered used to fall back to demo devices for good. It now keeps looking and picks the hardware up as soon as it answers.
- **One copy at a time.** Launching it again brings the running window forward instead of adding a second tray icon.
- **AULA F75 keyboard** — lighting over the cable: the keyboard's 18 effects, brightness, speed, and a colour or colour cycle, stored on the keyboard, per-key colours painted on a drawing of the keyboard, key remapping on the standard and Fn layers with text macros, over the cable or its 2.4 GHz receiver (with the battery shown), and lighting that follows the music over the cable (pulse, spectrum, wave, beat and meter styles). See [docs/aula.md](docs/aula.md).
- **JBL Quantum 910 headset** — through its dongle: noise cancelling and TalkThru, spatial sound with head tracking, sidetone, and lighting on the logo and ring (7 effects, up to five colours, restored when the headset is switched back on), a 10-band equalizer with presets (done by PipeWire, as JBL's app does it on Windows), plus battery, microphone and the game/chat dial. Every change is read back from the headset. See [docs/jbl.md](docs/jbl.md).
- **Per-game lighting and equalizer, tray shortcuts** — the AULA and JBL lighting and the headset's equalizer follow the active profile, falling back to Desktop's; the tray menu changes DPI, the keyboard's effect, noise control and the equalizer without opening the window. See [docs/profiles.md](docs/profiles.md#tray-shortcuts).
- **Portuguese (Brazil)** — the interface follows the system language, or the choice under *Settings → General → Language*.
- **Release fixes** — the AppImage is repacked without the bundled Wayland libraries again (a newer `appimagetool` had started refusing the build).

## Install

Grab the package for your distribution from the [latest release](https://github.com/Alexandre-A11/OpenGHub/releases/latest).

| Distribution | Package | Install |
| --- | --- | --- |
| Debian, Ubuntu, Mint, Pop!_OS | `OpenGHub_x.y.z_amd64.deb` | `sudo apt install ./OpenGHub_*_amd64.deb` |
| Fedora, openSUSE, RHEL | `OpenGHub-x.y.z-1.x86_64.rpm` | `sudo dnf install ./OpenGHub-*.rpm` |
| Arch, Manjaro, EndeavourOS | `PKGBUILD` | `makepkg -si` in a folder with the PKGBUILD (AUR: `openghub-bin`) |
| Flatpak (any distribution) | `OpenGHub_x.y.z.flatpak` | `flatpak install --user OpenGHub_*.flatpak` |
| Anything else | `OpenGHub_x.y.z_amd64.AppImage` | `chmod +x OpenGHub_*.AppImage && ./OpenGHub_*.AppImage` |

The .deb and .rpm install the udev rule that lets you talk to the devices. The Flatpak, the AppImage and a build from source offer to install it the first time you start the app — your desktop asks for your password once, nothing else to configure. Details in [docs/permissions.md](docs/permissions.md).

Optional, for the LIGHTSYNC software effects: `gstreamer1.0-tools` + `gstreamer1.0-pipewire` (screen sampler) and `pulseaudio-utils` (audio visualizer).

## What you get

- **Devices** — every HID++ 2.0 device is discovered automatically, wired, over Bluetooth or behind a LIGHTSPEED / Unifying / Bolt receiver, with its battery, firmware and the exact renders and button/zone geometry G HUB uses (fetched from Logitech's public CDN at runtime, never bundled).
- **Sensitivity** — DPI stages, default and shift stage, polling rate up to 8 kHz.
- **Assignments** — drag commands, keys, system actions or macros onto any button, with G-Shift as a second layer and a guard that never leaves you without a primary click. Applied live through the button spy and written to the device's on-board memory so they survive without the app.
- **Macros** — G HUB's three-step editor, written to on-board memory with a backup first.
- **LIGHTSYNC** — per-zone fixed / breathing / colour cycle on the device, plus a screen sampler and an audio visualizer streamed from the app.
- **Profiles** — per game, switched automatically when the game runs; rename, duplicate, disable; import your existing G HUB `settings.db`; share and install community profiles.
- **Games** — a launcher that finds Steam, Heroic (Epic / GOG) and Lutris libraries.
- **Racing wheels** — G923 and its relatives: operating range, centering spring, sensitivity, pedal curves, RPM LEDs, centre calibration, and a userspace force-feedback driver so games get real FFB. TrueForce works under Proton. A *gamepad mode* makes the wheel show up as an Xbox controller for games without wheel support (Rocket League, say).
- **Lua scripting** — G HUB's scripting API (`OnEvent`, `PressKey`, `OutputLogMessage`, …) per profile; scripts written for G HUB run unchanged.
- **AULA F75** — the keyboard's own lighting effects with brightness, speed and colour, written safely to its memory (other brands are added the same way).
- **JBL Quantum 910** — noise control, spatial sound, sidetone and lights, with battery and the game/chat dial on the page.
- **Firmware** — release notes and version checks from Logitech's own firmware packages, and updates over the standard HID++ DFU sequence.
- **Everything else** — tray menu, launch at startup, start minimised, low-battery mode, sleep timers, left-handed layout, on-board memory mode.

## Tested hardware

Developed against a **G502 LIGHTSPEED** (mouse features, on-board memory, lighting, macros, scripting) and a **G923 Racing Wheel** (PS4/PC edition: force feedback, TrueForce, shifter, pedals, gamepad mode). Any other HID++ 2.0 device should work for the features it exposes — the app reads the device's own feature list and adapts. If yours doesn't, open an issue with the output of *Device settings → HID++ features*.

This fork is also tried on a **G305 LIGHTSPEED** (DPI, wake-up handling) and an **AULA F75** over its USB cable (`258a:010c`: lighting). The F75's 2.4 GHz receiver and Bluetooth are not supported yet. The **JBL Quantum 910** is tried through its dongle (`0ecb:2088`); Bluetooth is not covered.

## Launch at startup on Hyprland, Sway and other compositors

*Settings → Launch at startup* writes `~/.config/autostart/openghub.desktop`, which GNOME, KDE, XFCE and other full desktops start with the session. Hyprland (without UWSM), Sway and most bare compositors ignore that folder. Start the app from the compositor's own config instead, for example on Hyprland:

```ini
exec-once = openghub --minimized
```

(with the path to the AppImage if `openghub` is not on your `PATH`).

## Games and Proton

Native games and anything through SDL see OpenGHub's virtual wheel with full force feedback. Proton routes Logitech wheels over hidraw by default (that is what lets TrueForce reach the wheel); to give a Proton game the driver's wheel *and* keep TrueForce, launch it with `PROTON_DISABLE_HIDRAW=0x046d/0xc266 %command%`. The [wheel notes](docs/wheels.md) explain the trade-offs.

## Where things live

| | Path |
| --- | --- |
| Configuration (profiles, settings) | `~/.config/openghub/config.json` |
| Device renders, layouts, firmware packages, backups | `~/.local/share/openghub/` |
| udev rule | `/etc/udev/rules.d/70-openghub.rules` (installed by the package or from the app) |
| Launch at startup | `~/.config/autostart/openghub.desktop` |

## Building from source

```sh
# Debian/Ubuntu: sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libudev-dev libssl-dev build-essential pkg-config patchelf
# Fedora:        sudo dnf install webkit2gtk4.1-devel libayatana-appindicator-gtk3-devel librsvg2-devel systemd-devel openssl-devel gcc patchelf
npm install
npm run tauri dev            # against your hardware
npm run tauri build          # .deb, .rpm and AppImage in src-tauri/target/release/bundle
```

Rust 1.77+ and Node 20+. `npm run dev` serves the interface in a browser against a mock backend, handy for UI work without hardware. Tests: `cargo test --lib` in `src-tauri`, `npm run check` for the frontend. More in [docs/development.md](docs/development.md).

## Documentation

- [Device permissions and startup](docs/permissions.md)
- [HID++ and the device layer](docs/hidpp.md) — protocol, on-board memory, remapping, G-Shift, device settings, firmware
- [Racing wheels](docs/wheels.md) — the classic command channel, the FFB driver, pedals, TrueForce, Proton
- [Lighting and artwork](docs/lighting.md) — zones, software effects, where the renders come from
- [Profiles, games and scripting](docs/profiles.md) — per-game profiles, community profiles, G HUB import, Lua
- [AULA keyboards](docs/aula.md) — the F75 protocol, what is supported and how writes are kept safe
- [JBL Quantum headsets](docs/jbl.md) — the Quantum 910 dongle protocol and how changes are verified
- [Developing](docs/development.md)
- [Publishing on Flathub](docs/flathub.md)

## Contributing

Issues and pull requests are welcome. Community profiles live in a separate repository, [openghub-community](https://github.com/Slyvan25/openghub-community), one JSON file per profile under a CC0 licence; the app's *Share…* menu exports the file for you.

**Translations:** interface text is written in English and wrapped in `t("…")` (see [`src/lib/i18n.svelte.ts`](src/lib/i18n.svelte.ts)); each language is a table from the English text to its own in `src/lib/locales/`. `node scripts/i18n-check.mjs` lists strings that have no entry yet.

Please don't contribute Logitech's own files (artwork, firmware, databases): the app fetches what it needs from Logitech's public CDN at runtime, and the repository stays clean.

## Trademarks and licence

OpenGHub is not affiliated with or endorsed by Logitech, AULA or JBL. G HUB, LIGHTSPEED, LIGHTSYNC and TrueForce are trademarks of Logitech; AULA is a trademark of its owner; JBL and Quantum are trademarks of Harman International.

The original project is by [Slyvan25](https://github.com/Slyvan25/OpenGHub). The AULA F75 protocol was worked out by the community, notably [OpenAula](https://github.com/veekk/openaula) and [keylux-linux](https://github.com/headblade-dev/keylux-linux); OpenGHub re-implements it from their documentation. The JBL Quantum report map comes from [QuantumEngine](https://github.com/sidmax7/QuantumEngine), [jbl-quantum-engine-linux](https://github.com/umarabdullah23/jbl-quantum-engine-linux) and [HeadsetControlLinux](https://github.com/AEVYEN/HeadsetControlLinux).

Released under the [MIT licence](LICENSE).
