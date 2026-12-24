<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/logo-dark.png">
    <img src="docs/media/logo-light.png" alt="MuteSense" width="360">
  </picture>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Made%20with%20%E2%9D%A4%EF%B8%8F%20by-M7--xx-22201D?style=for-the-badge&logo=github&logoColor=white" alt="Made with love by M7-xx">
</p>

<h3 align="center">Hold the mute button on your DualSense to mute the game you're playing, and always know how much battery is left. Free.</h3>

<p align="center">
  The mute button does nothing on PC. MuteSense gives it a job: hold it for half a second and your game goes quiet in the Windows volume mixer, while your music, Discord and that video on your second screen keep playing. Hold it again to bring the sound back.<br>
  It also shows your controller's battery and tells you, just once, when it's about to run out or disconnects.<br>
  Works with Steam games and PS Remote Play. Free, open source, private, and tiny.
</p>

<p align="center">
  <a href="https://apps.microsoft.com/detail/9NFJLLJC59N5"><img src="https://img.shields.io/badge/Microsoft%20Store-Get%20it-0078D4?style=for-the-badge&logo=windows&logoColor=white" alt="Get it from the Microsoft Store"></a>
  <img src="https://img.shields.io/badge/made%20with-AI-857F78?style=for-the-badge" alt="Made with AI">
</p>

<p align="center">
  <b>English</b> ·
  <a href="docs/README.ar.md">العربية</a>
</p>

<p align="center">
  <img src="docs/media/popup.png" alt="The popup in the corner of the game's screen" width="380">
</p>

## Why MuteSense

- **Mutes only the game.** You pick which apps count as games. Nothing else is ever touched, and it's never system-wide mute.
- **Knows which game you mean.** The game in front, or, if you clicked over to your other monitor, the game you were playing last.
- **You always know.** The mute button lights up while your game is muted, and a quiet popup in the top-right corner of the game's screen says *Muted* or *Sound on*, with a soft chime you can turn down or off. It never steals focus, and clicks pass right through it.
- **Battery at a glance.** A small battery in the corner of the window, the tray panel and every popup, red, amber or green, with a bolt while it charges. Tap the mute button to see how long it will last.
- **Alerts that don't nag.** A popup when the controller connects or disconnects, one when the battery is almost out, and one if it runs out. Each shows once, and you can switch them all off.
- **Doesn't get in the way.** A quick tap of the button still does whatever the game or Remote Play does with it. Only a hold mutes.
- **Lives in the tray.** Click the icon for a small panel with the quick switches and your games. The full window is there when you want it.
- **Light or dark.** Pick the look that matches your setup, from the window or one click in the tray panel.
- **Light and private.** One small exe, no installer, no account, no network at all. It sleeps until the controller sends input.

## Screenshots

<table>
  <tr>
    <td width="58%"><img src="docs/media/app.png" alt="The MuteSense window"><p align="center"><sub>The window: every setting in one place</sub></p></td>
    <td width="42%"><img src="docs/media/panel.png" alt="The tray panel"><p align="center"><sub>The tray panel, one click from the clock</sub></p></td>
  </tr>
  <tr>
    <td width="58%"><img src="docs/media/app-dark.png" alt="The MuteSense window in dark mode"><p align="center"><sub>Dark mode</sub></p></td>
    <td width="42%"><img src="docs/media/panel-dark.png" alt="The tray panel in dark mode"><p align="center"><sub>The panel, with its light and dark switch</sub></p></td>
  </tr>
</table>

## Download

1. Get MuteSense from the **[Microsoft Store](https://apps.microsoft.com/detail/9NFJLLJC59N5)**. That's the easiest way: no warnings, it's in the Start menu, and it updates itself.<br>
   Or download **[MuteSense.exe](https://github.com/M7-xx/MuteSense/releases/latest/download/MuteSense.exe)** (always the latest version, nothing to install), or pick a version on the [releases page](https://github.com/M7-xx/MuteSense/releases).
2. Open it. The window opens, and the icon appears next to the clock (look in the hidden icons, ^, and drag it onto the taskbar to keep it handy).
3. Start your game, press **Refresh** under **Games**, and switch your game on. PS Remote Play is on already.
4. Hold the mute button in game.

With the exe, Windows may warn about an unknown publisher, because it isn't signed: choose **More info**, then **Run anyway**.
From then on MuteSense starts with Windows, quietly in the tray. Switch off **Start with Windows** in the window if you'd rather start it yourself.

**Needs:** Windows 10 or 11, 64-bit, and a DualSense or DualSense Edge over USB or Bluetooth.

## Features

<details>
<summary>Everything MuteSense does</summary>

- **Hold to mute:** hold the mute button (0.2 to 1.5 seconds, you choose) to mute the game, hold again to unmute.
- **Mute only while holding:** an option that works like push-to-mute. Let go and the sound comes back.
- **Mute button light:** the light on the mute button turns on while your game is muted, like on a PS5, and goes off when the sound is back.
- **Picking the game:** the game in front if it's one of yours, otherwise the one you were last playing, otherwise any of your games that's making sound. Tracked with a Windows focus event, not by checking over and over.
- **Your games:** every app that's playing sound shows up in the list with its real name (*EA SPORTS FC 27*, not *fc27.exe*). Switch on the ones that count. Windows' own audio processes are left out.
- **Popup:** a small dark card on the game's screen, with a coral speaker for *Muted*, a green one for *Sound on*, and a note when there's nothing to mute. The controller's battery sits on the right. Fades in, stays a moment, and fades out, about two seconds in all.
- **Chime:** two soft notes, falling for mute and rising for unmute, made by the app itself (no sound files). Click the *Sound* row to show its volume slider, from 0 to 100%.
- **Battery:** read from the controller itself, over USB or Bluetooth. Red at 20% and below, amber up to 45%, green above, with a lightning bolt while it charges. Shown in the window, the tray panel and on the popup.
- **Battery time:** tap the mute button for a popup like *Battery 60% · About 2½ h left*, or *Charging · 40% · Full in about 1½ h*. MuteSense times how long each 10% takes on your controller, while you play and while it charges, so the estimate gets better as you use it. Until then it starts from typical DualSense times: about 5 hours on a full battery and about 3 hours to charge.
- **Controller alerts:** one switch for four popups, each with its own quiet sound:
  - *Battery low*, once, when it reaches its 15% step. It won't repeat until it has charged back to 25%.
  - *Battery ran out*, when a Bluetooth controller drops on its last 5%.
  - *Disconnected*, when the cable is unplugged or Bluetooth is switched off or goes out of range. It waits a second first, so switching from cable to Bluetooth doesn't count.
  - *Connected*, when the controller connects over USB or Bluetooth. Not when MuteSense starts with it already connected.
- **Dark mode:** a warm dark look for the window and the tray panel, title bar included. Switch it in the window or with the moon in the panel.
- **Preview:** shows the popup and plays the chime so you can see and hear them.
- **Tray panel:** popup and sound switches and your games, with the list scrolling when you have many. Click the icon to open it, double-click for the window.
- **Window:** resizable, sharp at any display scale, with every setting.
- **Controller:** USB or Bluetooth, DualSense or DualSense Edge. Read in shared mode, so Steam Input and Remote Play keep working. The status shows when it's connected, and the tray icon's tooltip says when it's charging.
- **Start with Windows:** on from the first run, starting quietly in the tray. One switch turns it off.
- **Light:** a single exe of a few hundred KB, idle until the controller sends input.

</details>

## Privacy

- No telemetry, no analytics, no account. MuteSense has no network code at all.
- It reads your controller and the Windows volume mixer on your PC, and nothing else.
- Your settings stay on your PC in `%APPDATA%\MuteSense\settings.ini`.
- The only change it makes to Windows is its **Start with Windows** entry, which you can switch off at any time.
- Found a security problem? Please report it privately: see [SECURITY.md](SECURITY.md).

## FAQ

**Why does Windows warn about an unknown publisher?**

The exe isn't signed with a code-signing certificate, so SmartScreen doesn't recognise it. Choose **More info**, then **Run anyway**, or get MuteSense from the [Microsoft Store](https://apps.microsoft.com/detail/9NFJLLJC59N5) instead, which shows no warning. You can check your download against the SHA-256 on its release page (see [SECURITY.md](SECURITY.md)).

**Nothing happens when I hold the button.**

Open MuteSense and check that it says *DualSense connected*. Tools like DS4Windows in exclusive mode hide the controller from every other app: switch exclusive mode off. Then make sure your game is switched on under **Games**.

**It says "Nothing to mute".**

The game wasn't playing any sound when you held the button, so Windows has no volume entry for it yet. Try again in a menu with music.

**The popup doesn't show over my game.**

Games in exclusive fullscreen draw over everything. Choose *borderless* or *windowed fullscreen* in the game's display settings. The chime plays either way.

**Holding mute also mutes my PS5 in Remote Play.**

The PS5 has its own long-press action on that button. Set the hold time to 0.3 s so MuteSense acts first.

**Why does the battery move in big steps?**

The DualSense only reports its battery in 10% steps, so that's as fine as any app can show it. That's also why MuteSense shows a battery icon rather than a number that would look more exact than it is.

**I unplugged the cable and got no "Disconnected" alert.**

If the controller is paired over Bluetooth, it switches over by itself when you pull the cable. MuteSense waits a second before calling it a disconnect, so a switch to Bluetooth doesn't count.

**How do I remove it?**

Turn off **Start with Windows**, quit from the tray panel, delete `MuteSense.exe`, and delete `%APPDATA%\MuteSense`.

## Build from source

<details>
<summary>For developers</summary>

MuteSense is a small Rust app on the Windows API: HID for the controller, Core Audio for the mixer, and Direct2D for everything you see. No UI framework.

```bat
cargo build --release      :: target\release\mutesense.exe
```

You need [Rust](https://rustup.rs) with the MSVC toolchain (Visual Studio Build Tools).

**Project layout**

```
src/
  main.rs         start-up, tray messages
  startup.rs      Start with Windows (registry for the exe, Windows' startup task for the Store version)
  controller.rs   reads the DualSense (mute button, battery), picks the game, sends alerts
  audio.rs        the Windows volume mixer: find app sessions, mute and unmute
  settings.rs     the settings file
  sound.rs        the chimes, made in memory
  gfx.rs          a small Direct2D drawing layer
  view.rs         the shared look: light and dark colours, toggles, sliders, battery
  app.rs          the window
  tray.rs         the tray icon and panel
  popup.rs        the popup on the game's screen
assets/           icon, manifest, version info
msix/             the Microsoft Store package: manifest, tiles, and pack.ps1 to build it
docs/             Arabic README and images
```

**To release a new version**, raise `version` in `Cargo.toml`, build once (`cargo build`, which updates `Cargo.lock` to match), add a section for it to [`CHANGELOG.md`](CHANGELOG.md), and push to `main`. GitHub Actions runs the tests and publishes `MuteSense.exe` as release `v<version>`, with that section and the exe's SHA-256 as the notes. `MuteSense.msix`, the Microsoft Store package, is attached to the workflow run.

</details>

## License

MuteSense is free software under the [MIT License](LICENSE).

<sub>MuteSense only mutes your game. It cannot mute your teammates. We tried.</sub>
