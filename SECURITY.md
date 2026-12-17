# Security

## Reporting a vulnerability

Please don't open a public issue for a security problem. Report it privately on GitHub instead: on this repository, open **Security**, then **Report a vulnerability**. Only the maintainer sees it.

Tell us what you found, how to reproduce it, and which MuteSense version you used (right-click `MuteSense.exe`, **Properties**, **Details**). We reply as soon as we can and credit you in the release notes if you like.

## Supported versions

Only the latest release gets security fixes. Download it from [the releases page](https://github.com/M7-xx/MuteSense/releases). Your settings are kept.

## What MuteSense touches

- No network access of any kind. It never downloads, uploads or updates anything by itself.
- It reads the DualSense over HID, in shared mode, and only listens for its input.
- It mutes and unmutes app sessions in the Windows volume mixer, only for the apps you switch on.
- It writes one file, `%APPDATA%\MuteSense\settings.ini`, and one registry value for **Start with Windows** (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run\MuteSense`), only when you turn it on.
- It runs as you, never as administrator.

## Getting MuteSense safely

- Get MuteSense only from the [Microsoft Store](https://apps.microsoft.com/detail/9NFJLLJC59N5) or [the releases page](https://github.com/M7-xx/MuteSense/releases).
- Every release is built in the open by GitHub Actions from the source in this repository, and lists the SHA-256 of the exe in its release notes. To check a download, run this in PowerShell and compare the result:

  ```powershell
  Get-FileHash .\MuteSense.exe
  ```

- The exe isn't code-signed, so Windows may warn about an unknown publisher. The SHA-256 check shows that your file is the one GitHub built. It does not prove who published it.
