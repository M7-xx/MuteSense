<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/media/logo-dark.png">
    <img src="docs/media/logo-light.png" alt="MuteSense" width="360">
  </picture>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Made%20with%20%E2%9D%A4%EF%B8%8F%20by-M7--xx-22201D?style=for-the-badge&logo=github&logoColor=white" alt="Made with love by M7-xx">
</p>

<h3 align="center">Hold the mute button on your DualSense to mute the game you're playing. Free.</h3>

<p align="center">
  The mute button does nothing on PC. MuteSense gives it a job: hold it for half a second and your game goes quiet in the Windows volume mixer, while your music, Discord and that video on your second screen keep playing. Hold it again to bring the sound back.<br>
  Works with Steam games and PS Remote Play. Free, open source, private, and tiny.
</p>

<p align="center">
  <a href="https://github.com/M7-xx/MuteSense/releases/latest/download/MuteSense.exe"><img src="https://img.shields.io/badge/Download-Windows%2010%20%7C%2011-DE6650?style=for-the-badge&logo=windows&logoColor=white" alt="Download for Windows"></a>
  <img src="https://img.shields.io/badge/license-MIT-5B5650?style=for-the-badge" alt="License: MIT">
  <img src="https://img.shields.io/badge/made%20with-AI%20(Claude)-857F78?style=for-the-badge" alt="Made with AI">
</p>

<p align="center">
  <b>English</b> ·
  <a href="docs/README.ar.md">العربية</a>
</p>

<p align="center">
  <img src="docs/media/popup.png" alt="The popup in the corner of the game's screen" width="360">
</p>

## Why MuteSense

- **Mutes only the game.** You pick which apps count as games. Nothing else is ever touched, and it's never system-wide mute.
- **Knows which game you mean.** The game in front, or, if you clicked over to your other monitor, the game you were playing last.
- **You always know.** A quiet popup in the top-right corner of the game's screen says *Muted* or *Sound on*, with a soft chime you can turn down or off. It never steals focus, and clicks pass right through it.
- **Doesn't get in the way.** A quick tap of the button still does whatever the game or Remote Play does with it. Only a hold counts.
- **Lives in the tray.** Click the icon for a small panel with the quick switches and your games. The full window is there when you want it.
- **Light and private.** One small exe, no installer, no account, no network at all. It sleeps until the controller sends input.

## Screenshots

<table>
  <tr>
    <td width="58%"><img src="docs/media/app.png" alt="The MuteSense window"><p align="center"><sub>The window: every setting in one place</sub></p></td>
    <td width="42%"><img src="docs/media/panel.png" alt="The tray panel"><p align="center"><sub>The tray panel, one click from the clock</sub></p></td>
  </tr>
</table>

## Download

1. Download **[MuteSense.exe](https://github.com/M7-xx/MuteSense/releases/latest/download/MuteSense.exe)** (always the latest version), or pick a version on the [releases page](https://github.com/M7-xx/MuteSense/releases).
2. Run it. There's nothing to install. The window opens, and the icon appears next to the clock (look in the hidden icons, ^, and drag it onto the taskbar to keep it handy).
3. Start your game, press **Refresh** under **Games**, and switch your game on. PS Remote Play is on already.
4. Hold the mute button in game.

Windows may warn about an unknown publisher, because the exe is not signed yet: choose **More info**, then **Run anyway**. See the [code signing policy](CODE_SIGNING_POLICY.md).
Turn on **Start with Windows** in the window if you want it there every time.

**Needs:** Windows 10 or 11, 64-bit, and a DualSense or DualSense Edge over USB or Bluetooth.

## Features

<details>
<summary>Everything MuteSense does</summary>

- **Hold to mute:** hold the mute button (0.2 to 1.5 seconds, you choose) to mute the game, hold again to unmute.
- **Mute only while holding:** an option that works like push-to-mute. Let go and the sound comes back.
- **Picking the game:** the game in front if it's one of yours, otherwise the one you were last playing, otherwise any of your games that's making sound. Tracked with a Windows focus event, not by checking over and over.
- **Your games:** every app that's playing sound shows up in the list with its real name (*EA SPORTS FC 27*, not *fc27.exe*). Switch on the ones that count. Windows' own audio processes are left out.
- **Popup:** a small dark card on the game's screen, with a coral speaker for *Muted*, a green one for *Sound on*, and a note when there's nothing to mute. Fades in, stays a moment, and fades out, about two seconds in all.
- **Chime:** two soft notes, falling for mute and rising for unmute, made by the app itself (no sound files). Its own volume slider, from 0 to 100%.
- **Preview:** shows the popup and plays the chime so you can see and hear them.
- **Tray panel:** popup and sound switches and your games, with the list scrolling when you have many. Click the icon to open it, double-click for the window.
- **Window:** resizable, sharp at any display scale, with every setting.
- **Controller:** USB or Bluetooth, DualSense or DualSense Edge. Read in shared mode, so Steam Input and Remote Play keep working. The status shows when it's connected.
- **Start with Windows:** one switch, and it starts quietly in the tray.
- **Light:** a single exe of a few hundred KB, idle until the controller sends input.

</details>

## Privacy

- No telemetry, no analytics, no account. MuteSense has no network code at all.
- It reads your controller and the Windows volume mixer on your PC, and nothing else.
- Your settings stay on your PC in `%APPDATA%\MuteSense\settings.ini`.
- The only change it makes to Windows is the **Start with Windows** entry, and only when you turn it on.
- Found a security problem? Please report it privately: see [SECURITY.md](SECURITY.md).

## FAQ

**Why does Windows warn about an unknown publisher?**

The exe isn't signed with a code-signing certificate yet, so SmartScreen doesn't recognise it. Choose **More info**, then **Run anyway**. You can check your download against the SHA-256 on its release page (see [SECURITY.md](SECURITY.md)).

**Nothing happens when I hold the button.**

Open MuteSense and check that it says *DualSense connected*. Tools like DS4Windows in exclusive mode hide the controller from every other app: switch exclusive mode off. Then make sure your game is switched on under **Games**.

**It says "Nothing to mute".**

The game wasn't playing any sound when you held the button, so Windows has no volume entry for it yet. Try again in a menu with music.

**The popup doesn't show over my game.**

Games in exclusive fullscreen draw over everything. Choose *borderless* or *windowed fullscreen* in the game's display settings. The chime plays either way.

**Holding mute also mutes my PS5 in Remote Play.**

The PS5 has its own long-press action on that button. Set the hold time to 0.3 s so MuteSense acts first.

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
  main.rs         start-up, tray messages, Start with Windows
  controller.rs   reads the DualSense, decides which game to mute
  audio.rs        the Windows volume mixer: find app sessions, mute and unmute
  settings.rs     the settings file
  sound.rs        the chimes, made in memory
  gfx.rs          a small Direct2D drawing layer
  view.rs         the shared look: colours, toggles, sliders, rows
  app.rs          the window
  tray.rs         the tray icon and panel
  popup.rs        the popup on the game's screen
assets/           icon, manifest, version info
docs/             Arabic README and images
```

**To release a new version**, raise `version` in `Cargo.toml`, commit and push, then push a tag like `v1.0.1`. GitHub Actions builds `MuteSense.exe` and publishes it with its SHA-256 on the Releases page.

</details>

## Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org). Team roles and details: [CODE_SIGNING_POLICY.md](CODE_SIGNING_POLICY.md).

## Made with AI

MuteSense was built through a conversation with [Claude](https://claude.ai), an AI assistant made by Anthropic. Claude wrote the code, drew the icon and the interface in code, and set up the GitHub build. A human (the repository owner) came up with the idea, tested every version on Windows with a real controller, and decided what to keep.

## License

MuteSense is free software under the [MIT License](LICENSE).

<sub>MuteSense only mutes your game. It cannot mute your teammates. We tried.</sub>
