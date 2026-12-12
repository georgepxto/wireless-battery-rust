# Wireless Battery

Battery levels of your wireless mouse, keyboard, headset, earbuds and controllers, right on the
Windows taskbar. One small native executable, no vendor software, no installer.

<p align="center">
  <img src="docs/taskbar-dark.png" alt="Widget on a dark taskbar: headset 64% charging, earbuds 12% (low), mouse 87% in Logitech blue with its level bar, keyboard 45%, Xbox controller charging in green" width="564"><br>
  <img src="docs/taskbar-light.png" alt="The same widget on a light taskbar" width="564">
</p>

<sub>All images in this README are rendered by the app itself (`--snapshot`, see
[Regenerating the screenshots](#regenerating-the-screenshots)), using the same drawing code as the
taskbar widget.</sub>

## Contents

- [Features](#features)
- [What you see](#what-you-see)
- [Supported devices](#supported-devices)
- [Install](#install)
- [Using it](#using-it)
- [How it works](#how-it-works)
- [Performance](#performance)
- [Limitations](#limitations)
- [Building from source](#building-from-source)
- [Credits](#credits)
- [License](#license)

## Features

- **Taskbar widget** next to the notification area, with an icon and a percentage per device.
- **Show all devices or only one**, and hide individual devices.
- **Battery history card**: left-click the widget to see each device's level over the last 24
  hours, with an estimate of the time left (or the time until full while charging). The estimate
  also appears in the tooltip.

<p align="center"><img src="docs/card-dark.png" alt="Battery history card" width="344"></p>

- **Low-battery notifications** at 20%, 10% and 5%, once each per discharge. Optionally, a
  notification when a charging device reaches 80%.
- **Brand colors**: devices of 16 known brands (Logitech, Razer, SteelSeries, Corsair, HyperX, ROG,
  ZOWIE, PlayStation, Xbox, Samsung, Apple, Jabra, JBL, Cooler Master, Steam, Redragon) get their
  maker's color on the taskbar: the icon with a soft glow and a thin level bar under the
  percentage (red when low). Can be turned off from the menu.
- **Follows Windows**: light/dark taskbar theme, DPI scaling, a taskbar docked to the left or
  right (devices stacked in a column), and comes back by itself if Explorer restarts.
- **Pauses while you play**: no device is queried while a game or any other app is full screen.
  Optionally, it also pauses after 5 minutes without keyboard or mouse input, so idle devices can
  sleep.
- **Lightweight**: a single executable of about 500 KB, written in Rust with plain Win32 for the
  UI. No telemetry; the network is only used when you check for updates.
- **Start with Windows** (optional, from the menu).
- **Built-in updater**: check for a new version from the menu and install it in place, without
  downloading anything by hand.

## What you see

### Device types

Each device gets its own icon, using the Windows system icon font (Segoe Fluent Icons).

| Headset | Earbuds | Mouse | Keyboard | Controller | Other |
|:---:|:---:|:---:|:---:|:---:|:---:|
| <img src="docs/kind-headset.png" alt="Headset" width="150"> | <img src="docs/kind-earbuds.png" alt="Earbuds" width="150"> | <img src="docs/kind-mouse.png" alt="Mouse" width="150"> | <img src="docs/kind-keyboard.png" alt="Keyboard" width="150"> | <img src="docs/kind-gamepad.png" alt="Controller" width="150"> | <img src="docs/kind-other.png" alt="Other" width="150"> |

### States

| State | Looks like | Meaning |
|---|---|---|
| Normal | <img src="docs/state-normal.png" alt="Mouse 87%" width="180"> | Current level. |
| Low | <img src="docs/state-low.png" alt="Earbuds 12% in red" width="180"> | 20% or less, shown in red. A notification is sent once. |
| Charging | <img src="docs/state-charging.png" alt="Headset 64% with a green bolt" width="180"> | Charging, with the current level (when the device reports it). |
| Charging, no level | <img src="docs/state-charging-no-level.png" alt="Keyboard with a green bolt" width="180"> | Charging, but the device doesn't report a percentage while the cable is in (e.g. AULA F75). |

A device that stops answering (usually because it went to sleep) keeps showing its last known
level, since the battery doesn't change while it sleeps. A device that is disconnected is removed
from the taskbar and listed as "desconectado" in the menu.

### Show only one device

| Dark taskbar | Light taskbar |
|:---:|:---:|
| <img src="docs/single-dark.png" alt="Only the mouse, dark taskbar" width="110"> | <img src="docs/single-light.png" alt="Only the mouse, light taskbar" width="110"> |

## Supported devices

| Devices | Connection | How the battery is read |
|---|---|---|
| **Logitech** mice and keyboards (e.g. PRO X Superlight 2) | Lightspeed, Unifying or Bolt receiver | Logitech HID++ protocol, features `0x1004`, `0x1000`, `0x1001`, `0x1F20` |
| **Logitech** headsets with their own dongle | USB dongle | HID++ over the dongle |
| **MCHOSE V9 Pro** headset | 2.4 GHz dongle (`291D:385D`) or USB cable (`0D8C:0343`) | MCHOSE vendor protocol (`0x65` battery request) |
| **AULA F75** keyboard | 2.4 GHz receiver (`3554:FA09`) | AULA receiver protocol (`0x13 0x4A` battery request) |
| **Bluetooth headphones and earbuds** (AirPods, Galaxy Buds, Sony, JBL...) | Classic Bluetooth | The level the device reports to Windows, the same value shown in Settings > Bluetooth |
| **Bluetooth LE** mice, keyboards and controllers (including AULA F75 in BT mode) | Bluetooth LE | Standard GATT Battery Service (`0x180F` / `0x2A19`) |
| **Xbox and XInput-compatible controllers** | Xbox Wireless adapter, Bluetooth or USB | `Windows.Gaming.Input` battery report |
| **DualSense, DualSense Edge, DualShock 4** | USB or Bluetooth | The controller's own input report (10% steps) |
| **SteelSeries, HyperX, Corsair, Audeze, Roccat** and other headsets | USB dongle | [HeadsetControl](#other-headsets-headsetcontrol), optional |

### More brands (new in 0.8.0, ported from Wireless-Device-Battery-Monitor)

These readers are ported from [krisgfx9/Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)
and use each vendor's own receiver protocol. Most of them have been verified on hardware by that
project, but not yet with this app. Reports are welcome.

- **Mice**: Kysona, Pulsar (including XS-1), ATK / VXE (Dragonfly R1 family, ATK Zero, 8K Nano
  dongle), Hitscan, G-Wolves, Glorious (Model O/D/I 2 and others), Lamzu, Endgame Gear, VAXEE,
  WLmouse, Ninjutso Sora V2, Sprime PM1, MCHOSE (L7 / M7 / A7 / K7, A5 Pro / Pro Max, A5 V2 Ultra,
  K7 V2 Ultra+ and the other Realtek / Nordic receivers), Dareu, Rapoo VT series, Redragon (Compx,
  Areson, Evision and SinoWealth receivers, Invader Pro), Fantech Helios Go XD5 / Raigor III,
  Motospeed X6, Delux M800 / M900, Attack Shark (including V6), Inphic IN10 MAX, Ajazz, Incott,
  Wraith W1, RK MG6 Pro, ZOWIE EC-CW / DW / U2, ASUS ROG, Razer, SteelSeries (Aerox 3 / 5 / 9
  including Gen 2 and special editions, Prime, Rival 3 / 650 / Pro), Corsair Slipstream and Sabre V2
  Pro, Cooler Master MM712 / MM731, HyperX Pulsefire Haste 2 (Core / Mini, also on its cable),
  Pulsefire Haste (original), Pulsefire Dart, Pulsefire Saga Pro, Akko V9 Dash Pro / Dash V9 Ultra,
  Cherry XTRFY, Press Play ICARUS V2. New in 0.13.0: MCHOSE L7 Ultra+ and A5 Ultra, WLMouse 1K
  receiver and more cables, Keychron M1 / M2 / M3 / M6 / M6S / M7 on the 1K receiver or cable, M5,
  BM25, G6 HE 8K and mice on the Link-KM / TurboLink 8K, SteelSeries Prime Mini and Aerox 5
  Destiny 2 Edition, ROCCAT Kone XP Air and Kone Pro Air, Glorious Model I 2 Wireless, Thunderobot
  ML903 (NearLink), and a Razer mouse paired to a Razer keyboard's receiver.
- **Controllers on their own 2.4 GHz dongles** (XInput sees most of them as wired pads, so the
  level is read from the vendor channel): GameSir Nova / Nova 2 / Nova Lite / Nova Vision / T3XS /
  Cyclone 2 / Cyclone 3 / N3S / G7 Pro 8K / Tarantula Pro / NovaPro, Flydigi Vader 5 Pro / Apex 5, 8BitDo Ultimate 2 / 2C / 3-mode / Pro 2 / Pro 3 /
  SN30 Pro / SF30 Pro (Ultimate 3 Controller for Xbox through Windows), BEITONG KP20 / KP40D, Steam Controller, and Switch Pro-compatible pads (while
  Steam Input is on).
- **Anything else on USB** that reports its battery the standard HID way (a "Battery Strength" or
  "Absolute State Of Charge" field), read straight from the device's report descriptor.
- **Keyboards**: AULA (more receivers, MCHOSE G98 V2), MCHOSE (G75 V2, G87 V2, K99 V3, K87 V3,
  Mix 87-III), Keychron (classic, 8K, 4K, Nape, K5 Max / K8 Max with the battery firmware), 8BitDo
  Retro 87, Rongyuan-based boards, SONiX-based boards (AJAZZ AK820 / AK980, EPOMAKER P75, RK R75,
  Redragon K742B, Lofree Flow 2, NuPhy Air75 V2, NUT65, WEIKAV MAX102, Lemokey Link and others),
  about 20 more SONiX receivers (ATK A87 Pro / A98 Pro / YOGO 75 Pro, Meletrix Zoom 75 / Zoom64,
  CIDOO QK61 / QK104 Pro, NuPhy Halo75 V2, EPOMAKER TIDE 75 / Galaxy100, MSI FORGE GK600 and others),
  CHERRY MX 3.0S Wireless and MX-LP 2.1 Compact Wireless, ATK V75X, ATK Z87, VGN / VXE (S99, V98 Pro, N75 Pro, VXE75, V87), Feker
  Alice80, Razer.
- **Headsets**: Corsair (VOID family, VOID WIRELESS V2, VIRTUOSO, HS80 MAX), SteelSeries (Arctis 1,
  7, 9, Pro Wireless, 7+, Nova 3P / 5 / 7 / Pro Wireless, GameBuds, GameBuds X), MCHOSE X9, V9 Pro 2
  and V9 Turbo / Turbo+, HyperX (Cloud III, III S, II, II Core, Alpha, Alpha 2, Flight, Flight S,
  Flight for PS, Stinger Core, Stinger 2, Stinger 3, Cloud Core Wireless DTS), Razer (BlackShark V2
  HyperSpeed, V2 Pro 2020 / 2023 / Xbox, V3, V3 Pro, V3 Pro for Xbox, V3 X, Barracuda X 2021 /
  2022 / Chroma, Nari), Audeze Maxwell / Maxwell 2, Logitech G435 (`046D:0ADF` dongle) and G735,
  Sony INZONE (H9 II, H5, Buds), Jabra, JBL Quantum (including 350 / 360 / 610 / 800 / 810 / 910),
  Fractal Scape, ROCCAT Syn Max Air, ASUS ROG.

### Tested on real hardware

| Device | Connection | Status |
|---|---|---|
| Logitech PRO X Superlight 2 | Lightspeed receiver | Working |
| AULA F75 | 2.4 GHz receiver | Working |
| Logitech G Pro Wireless (mouse) | Lightspeed receiver | Working (tested in [taskbar-battery](https://github.com/renanleonel/windows-taskbar-battery)) |
| Logitech PRO X Wireless (headset) | USB dongle | Working (tested in [taskbar-battery](https://github.com/renanleonel/windows-taskbar-battery)) |
| Apple AirPods | Classic Bluetooth | Working (tested in [taskbar-battery](https://github.com/renanleonel/windows-taskbar-battery)) |
| MCHOSE V9 Pro | USB cable | Working, including the charging state |
| MCHOSE V9 Pro | 2.4 GHz dongle | Same protocol, not yet confirmed while the headset is on battery |
| Bluetooth LE devices, Xbox and PlayStation controllers, HeadsetControl headsets | all | Implemented, not yet tested on hardware |
| Machenike G5 Pro | 2.4 GHz dongle / USB cable | **Not supported**, see [Limitations](#limitations) |

### Other headsets (HeadsetControl)

[HeadsetControl](https://github.com/Sapd/HeadsetControl) reads dozens of headsets that use their
own USB dongle. To use it:

1. Download `headsetcontrol-windows-x86_64.exe` from
   [its releases](https://github.com/Sapd/HeadsetControl/releases/latest).
2. Put it **in the same folder as `wireless-battery.exe`**, or anywhere on your `PATH`.
3. Restart Wireless Battery.

It runs hidden every 3 minutes. Headsets that Wireless Battery already reads by itself (Logitech,
MCHOSE) are not listed twice. HeadsetControl is not bundled, and its GPL license does not apply to
this project.

## Install

1. Download **`wireless-battery.exe`** from the [latest release](../../releases/latest).
2. Move it to a permanent folder, for example `%LOCALAPPDATA%\Programs\wireless-battery\`.
3. Run it. The widget appears on the taskbar, to the left of the notification area.

The executable is not code-signed, so Windows SmartScreen may warn on the first run: click
**More info > Run anyway**, or [build it yourself](#building-from-source).

**Requirements:** Windows 11, 64-bit. Windows 10 should work but is untested.

## Using it

Left-click the widget to open the battery history card (click again, press Esc or click elsewhere to
close it). Right-click to open the menu:

- **Device list**: every device found in this session, with its status. Uncheck a device to hide
  it from the taskbar.
- **Mostrar na barra** (show on the taskbar): **all devices**, or **only** one specific device.
  In "only one" mode, the device stays on the taskbar (with "—") even while disconnected.
- **Atualizar agora**: read every device now.
- **Avisos de bateria baixa**: turn the low-battery notifications (20%, 10%, 5%) on or off.
- **Avisar em 80% carregando**: notify when a charging device reaches 80% (off by default).
- **Cores das marcas** (brand colors): turn the brand colors on or off.
- **Pausar com o PC ocioso**: skip readings after 5 minutes without keyboard or mouse input
  (off by default).
- **Iniciar com o Windows**: start with Windows.
- **Limpar histórico de bateria**: delete the 24-hour history of every device.
- **Procurar atualizações** (check for updates): asks GitHub for the latest release. If there is a
  newer version, it downloads `wireless-battery.exe`, checks it against the SHA-256 published with
  the release, replaces the running executable in place and restarts. The previous executable is
  kept as `wireless-battery.old` until the next start.
- **Sair**: exit.

Hover the widget to see each device's full name, status and estimated time left.

> The menu and tooltip text are currently in Portuguese.

### Command line

```powershell
wireless-battery.exe           # taskbar widget
wireless-battery.exe --demo    # widget with sample readings covering every state
wireless-battery.exe --once    # print the devices found and exit
wireless-battery.exe --once --verbose   # same, plus the raw replies of the MCHOSE and AULA readers
wireless-battery.exe --hid     # list every HID interface (VID:PID, usage page), for diagnostics
wireless-battery.exe --bt      # list every Bluetooth device node and the battery level Windows stored
wireless-battery.exe --check-update   # print whether a newer release exists
```

Only one instance runs at a time: exit the running widget before starting `--demo`.

## How it works

- **The widget** is a small transparent window attached to the taskbar (`Shell_TrayWnd`) as a
  child window, placed just left of the notification area and drawn with per-pixel alpha, so it
  blends with the taskbar's translucency. The same technique is used by
  [TrafficMonitor](https://github.com/zhongyang219/TrafficMonitor) and
  [taskbar-battery](https://github.com/renanleonel/windows-taskbar-battery).
- **Readings** run on a separate thread, so the menu never freezes while a receiver takes time to
  answer. Each source returns observations, and a small tracker merges them over time (keeping the
  last level of a device that stopped answering, marking vanished devices as disconnected).
- **Vendor protocols** only send read-only battery queries. Nothing is written to the devices'
  configuration.

## Performance

| | |
|---|---|
| Executable | about 500 KB, no installer, no DLLs |
| HID receivers and controllers | read every 60 s |
| Bluetooth and HeadsetControl | read every 3 min (reading wakes the device's radio, and HeadsetControl starts a process) |
| Device plugged in or out, PC resumed from sleep | read immediately |
| Game or app in full screen | **no reads at all**; one check every 10 s to see if it ended, then everything is read at once |
| Memory | the working set is handed back to Windows after each read; the app is idle in between |
| Network | none, except when you choose **Procurar atualizações** (one request to the GitHub API, plus the download) |

Each HID read is a few packets of 20 to 64 bytes and takes a few milliseconds. Between reads the
thread is idle.

### Settings stored

| Location | Purpose |
|---|---|
| `HKCU\Software\wireless-battery` (`Display`, `Hidden`, `LowBatteryAlerts`, `ChargeAlert`, `IdlePause`, `BrandColors`) | Menu choices |
| `%LOCALAPPDATA%\WirelessBattery\history.tsv` | Battery history of the last 24 hours |
| `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` → `WirelessBattery` | Start with Windows |
| `HKCU\Software\Classes\AppUserModelId\WirelessBattery` | Allows Windows notifications |

## Limitations

- **Taskbar placement** relies on the internal window layout of the Windows 11 taskbar, which is
  not a public API. A Windows update may require an adjustment.
- **Main taskbar only.** Taskbars on secondary monitors are not supported yet.
- **2.4 GHz dongles from other brands** (Razer, SteelSeries and Corsair mice and keyboards,
  Redragon, Attack Shark...) are not supported: each uses its own undocumented protocol. The same
  devices work over Bluetooth when they report their battery there. Headsets from several of these
  brands work through [HeadsetControl](#other-headsets-headsetcontrol).
- **Machenike G5 Pro** (and similar controllers): the 2.4 GHz dongle and the USB cable present the
  controller to Windows as a wired Xbox controller with a fixed "full" battery, unrelated to the
  real level. The app ignores that value, so the controller is not shown on the dongle. Over
  Bluetooth in PC mode it appears as an Xbox controller.
- **AULA** (and MCHOSE G98 V2): with the cable in, the keyboard reports a level frozen at the
  moment charging began, so the app keeps the last real level with the charging mark until the
  cable comes out (or the keyboard reports 100%).
- **Battery estimates** need about 20 minutes of use with the level moving by at least 3% before
  they appear, and assume the device keeps being used the same way.
- **Not ported yet**: Sony WH / WF and Anker Soundcore earbuds read over their own Bluetooth
  protocol (the per-bud and case levels; the level Windows shows is still used), and the Logitech
  G435 on its older `046D:0ACB` dongle, whose only battery read briefly stops the headset's audio.
- **MCHOSE**: only the V9 Pro protocol is known. Other MCHOSE headsets with the same interface may
  work, but are untested. While the USB cable is plugged in, the headset stops talking through the
  2.4 GHz dongle; the app reads it through the cable instead, as a single device.
- **Sleeping vs. off**: for Logitech and AULA receivers, a device that is switched off looks the
  same as one that is asleep, so it keeps its last level until the receiver is unplugged.
- **Charging state** is not available for Bluetooth devices.
- **PlayStation controllers over Bluetooth** only report their battery after a game or Steam has
  used them once.
- **Windows 10** has no Segoe Fluent Icons font: the app falls back to Segoe MDL2 Assets, and
  earbuds use the headset icon there.
- The menu and notifications are in Portuguese.

## Building from source

Requirements: [Rust](https://rustup.rs) with the **GNU** toolchain. The Visual Studio Build Tools
are not needed.

```powershell
git clone https://github.com/georgepxto/wireless-battery-rust
cd wireless-battery-rust
rustup override set stable-x86_64-pc-windows-gnu
cargo build --release          # -> target\release\wireless-battery.exe
```

Notes:

- The Windows manifest (required for the taskbar child window), the icon and the version info are
  embedded from a precompiled resource object, `res/resources.o`, because the GNU toolchain from
  rustup ships without `windres`. To regenerate it after changing `res/app.rc`,
  `res/app.manifest` or `res/app.ico`:
  `x86_64-w64-mingw32-windres res/app.rc -O coff -o res/resources.o`.
- HID access is done directly through the Windows HID API (`src/hid.rs`), so no `hidapi` or
  `dlltool` is needed.

### Regenerating the screenshots

```powershell
cargo run --release --features snapshot -- --snapshot docs\raw
```

This renders every state to transparent PNGs at 2x scale with the same code as the widget. The
`snapshot` feature is not part of release builds.

### Probing the MCHOSE protocol

```powershell
cargo run --release --features probe -- --probe-mchose
```

Tries every known battery request on the dongle and on the USB cable, and prints every reply from
every HID collection. Also not part of release builds.

### Releases

The [Release workflow](.github/workflows/release.yml) builds the executable on Windows and
publishes it. Push a tag (`git tag v0.6.0 && git push origin v0.6.0`) or run the workflow from the
Actions tab with a version.

## Credits

- **[taskbar-battery](https://github.com/renanleonel/windows-taskbar-battery)** by Renan Leonel
  (MIT): the taskbar widget, rendering, notifications, settings, the Logitech HID++ (with its
  tests and the fix for late replies), Bluetooth (SetupAPI-only), Xbox, PlayStation and
  HeadsetControl readers, the vertical-taskbar layout, the MCHOSE X9 ids, the Corsair Wireless V2
  wake-up sequence and the working-set trimming come from this project, with adaptations.
- **[mchose-hub-native](https://github.com/jmjp/mchose-hub-native)** by João (jmjp) (MIT): the
  reverse-engineered MCHOSE V9 Pro battery protocol.
- **[sanshoku](https://github.com/ushineko/sanshoku/issues/36)** (MIT) and
  **[Device-Battery-Info](https://github.com/PyFlat/Device-Battery-Info)**: the AULA F75 receiver
  battery protocol and captured frames.
- **[Machenike-G2-Pro-V2-PC](https://github.com/Kozato01/Machenike-G2-Pro-V2-PC)** by Kozato01: the
  research showing that the Machenike dongle exposes no battery information.
- **[Solaar](https://github.com/pwr-Solaar/Solaar)**: the reference for Logitech's HID++ protocol.
- **[HeadsetControl](https://github.com/Sapd/HeadsetControl)** (GPL, optional external program):
  headset support for many brands.
- **[TrafficMonitor](https://github.com/zhongyang219/TrafficMonitor)**: the taskbar child-window
  technique.
- **[Wireless-Device-Battery-Monitor](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor)**
  by krisgfx9 (GPL-3.0): the vendor readers in `src/drivers/` (Kysona, Pulsar, Glorious, Razer,
  HyperX, the controller dongles and the other brands listed above) are ported from its C++
  drivers, as are the brand colors, glow and level bar (`src/brands.rs`, from its contributors), together with the
  retry logic of the new AULA reader and the way the HID layer handles report ids. Each file names
  the protocol sources it credits.

Full license texts of the third-party code are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md).

## License

Since version 0.8.0 this project is licensed under the **GNU General Public License v3.0**
([LICENSE](LICENSE)), because it includes code ported from Wireless-Device-Battery-Monitor. The
MIT-licensed parts taken from other projects keep their original notices.

This project is not affiliated with or endorsed by Logitech, MCHOSE, AULA, Machenike, Sony,
Microsoft, Apple or any other brand mentioned. All trademarks belong to their owners.
