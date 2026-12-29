<p align="center">
  <img src="static/logo.svg" width="104" alt="Open Gear Hub Plus logo: an open gear with a plus at its hub">
</p>

<h1 align="center">Open Gear Hub Plus</h1>

<p align="center">
  <b>OpenGHub Plus</b> · one open-source app for your gaming gear on Linux.<br>
  Mice, keyboards, headsets and racing wheels from several brands, native, no kernel module, every change read back from the device.
</p>

<p align="center">
  <a href="https://github.com/Alexandre-A11/OpenGHub/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/Alexandre-A11/OpenGHub?label=release"></a>
  <a href="LICENSE"><img alt="MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <img alt="Linux" src="https://img.shields.io/badge/platform-Linux-informational">
  <img alt="English and Portuguese" src="https://img.shields.io/badge/i18n-en%20%C2%B7%20pt--BR-informational">
</p>

<p align="center">
  <img src="docs/screenshots/devices.png" width="860" alt="The device list with a mouse, keyboards and a headset">
</p>

---

Vendor apps for peripherals rarely run on Linux. Open Gear Hub Plus talks to each device in its own protocol, straight over `hidraw`, so what the device does by itself works as it does on Windows, and what the vendor app does in software (sound-reactive lighting, an equalizer, per-game profiles) is done here in userspace. Built with Tauri 2, Svelte 5 and Rust.

## Supported gear

| Brand | Devices | What works | Tested on |
| --- | --- | --- | --- |
| **Logitech** | Any HID++ 2.0 mouse, keyboard or headset (wired, Bluetooth, LIGHTSPEED, Unifying, Bolt) and the G923 family of wheels | DPI and polling rate, button assignments with G-Shift, macros, on-board memory, zone lighting with screen and audio effects, force feedback with TrueForce, Lua scripts, firmware updates | G502 LIGHTSPEED, G305 LIGHTSPEED, G923 (PS4/PC) |
| **AULA** | F75 keyboard (`258a:010c`) | 18 lighting effects, per-key colours, lighting that follows the music, key remapping on the standard and Fn layers with text macros, battery over the 2.4 GHz receiver | F75 over cable and receiver |
| **JBL** | Quantum 910 through its dongle (`0ecb:2088`) | Noise cancelling and TalkThru, spatial sound with head tracking, sidetone, logo and ring lighting, a 10-band equalizer (done by PipeWire), battery, microphone and the game/chat dial | Quantum 910 |

Other Logitech HID++ 2.0 devices should work for the features they expose: the app reads the device's own feature list and adapts. Bluetooth on the AULA and the JBL is not covered yet. If your device misbehaves, open an issue with the output of *Device settings → HID++ features*, or the device's USB id for other brands.

## Highlights

- **Device settings.** Open a device from the dashboard or the *Devices* list in *Settings*. Each device shows its own controls. For example, choose the F75 photo from the keyboard's gear menu.
- **Battery alerts.** Set warning and critical thresholds under *Settings → Battery*. The G305 reports four charge levels, shown as Critical, Low, Normal and High. Devices that report a percentage keep their numeric display.
- **Battery history.** *Settings → Battery* lists charge changes from existing wireless readings. History stays in the local webview for up to 30 days, capped at 720 entries per device. You can clear each device separately.
- **Check DPI.** Open *Sensitivity → Check DPI* to read the mouse sensor directly. If the reading differs from the selected profile, the page shows both values. Editing an inactive speed keeps the selected speed active.
- **Per-game profiles.** Lighting, DPI, assignments and the headset's equalizer switch with the game that is running, falling back to your persistent profile. Check *Profiles → Game detection* to see which game and profile are active.
- **Tray shortcuts.** DPI, the keyboard's effect, noise control and the equalizer from the tray menu, without opening the window.
- **Safe writes.** Device memory is read and validated before anything is written, and every change is read back, so the page shows what the device took.
- **Starts with your session**, picks up devices that wake late, and keeps a single copy running.
- **In your language.** English and Portuguese (Brazil), following the system or the choice under *Settings → General → Language*.

## About the name and this fork

Open Gear Hub Plus (OpenGHub Plus for short) began as a fork of [OpenGHub](https://github.com/Slyvan25/OpenGHub) by Slyvan25, a Linux take on Logitech's software that is no longer updated. It keeps the same binary (`openghub`) and configuration folder (`~/.config/openghub`), so switching from the original keeps your profiles, and it opens the app to gear from other brands, each through its own protocol module next to the HID++ one.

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

## Everything it does

- **Logitech devices** — every HID++ 2.0 device is discovered automatically, wired, over Bluetooth or behind a LIGHTSPEED / Unifying / Bolt receiver, with its battery, firmware and the exact renders and button/zone geometry G HUB uses (fetched from Logitech's public CDN at runtime, never bundled).
- **Sensitivity** — DPI stages, default and shift stage, polling rate up to 8 kHz.
- **Assignments** — drag commands, keys, system actions or macros onto any button, with G-Shift as a second layer and a guard that never leaves you without a primary click. Applied live through the button spy and written to the device's on-board memory so they survive without the app.
- **Macros** — G HUB's three-step editor, written to on-board memory with a backup first.
- **LIGHTSYNC** — per-zone fixed / breathing / colour cycle on the device, plus a screen sampler and an audio visualizer streamed from the app.
- **Profiles** — per game, switched automatically when the game runs; rename, duplicate, disable; import your existing G HUB `settings.db`; share and install community profiles.
- **Games** — a launcher that finds Steam, Heroic (Epic / GOG) and Lutris libraries.
- **Racing wheels** — G923 and its relatives: operating range, centering spring, sensitivity, pedal curves, RPM LEDs, centre calibration, and a userspace force-feedback driver so games get real FFB. TrueForce works under Proton. A *gamepad mode* makes the wheel show up as an Xbox controller for games without wheel support (Rocket League, say).
- **Lua scripting** — G HUB's scripting API (`OnEvent`, `PressKey`, `OutputLogMessage`, …) per profile; scripts written for G HUB run unchanged.
- **AULA F75** — the keyboard's 18 effects with brightness, speed and colour, written safely to its memory; per-key colours painted on a drawing of the keyboard with a live preview; sound-reactive lighting (pulse, bars, wave, beat and meter styles, five colour modes); key remapping and text macros. See [docs/aula.md](docs/aula.md).
- **JBL Quantum 910** — controls (noise, spatial sound, sidetone), lighting on the logo and ring with up to five colours, restored when the headset comes back on, and an equalizer drawn as a curve you drag, with presets. See [docs/jbl.md](docs/jbl.md).
- **Firmware** — release notes and version checks from Logitech's own firmware packages, and updates over the standard HID++ DFU sequence.
- **Everything else** — tray menu, a demo mode in the browser (`npm run dev`) with mock Logitech, AULA and JBL devices, launch at startup, start minimised, low-battery mode, sleep timers, left-handed layout, on-board memory mode.

## Launch at startup on Hyprland, Sway and other compositors

*Settings → General → Launch at startup* writes `~/.config/autostart/openghub.desktop`, which GNOME, KDE, XFCE and other full desktops start with the session. Hyprland (without UWSM), Sway and most bare compositors ignore that folder. Start the app from the compositor's own config instead, for example on Hyprland:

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

Open Gear Hub Plus is not affiliated with or endorsed by Logitech, AULA or JBL. G HUB, LIGHTSPEED, LIGHTSYNC and TrueForce are trademarks of Logitech; AULA is a trademark of its owner; JBL and Quantum are trademarks of Harman International.

The original project is by [Slyvan25](https://github.com/Slyvan25/OpenGHub). The AULA F75 protocol was worked out by the community, notably [OpenAula](https://github.com/veekk/openaula) and [keylux-linux](https://github.com/headblade-dev/keylux-linux); OpenGHub re-implements it from their documentation. The JBL Quantum report map comes from [QuantumEngine](https://github.com/sidmax7/QuantumEngine), [jbl-quantum-engine-linux](https://github.com/umarabdullah23/jbl-quantum-engine-linux) and [HeadsetControlLinux](https://github.com/AEVYEN/HeadsetControlLinux).

Released under the [MIT licence](LICENSE).
