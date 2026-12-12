# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by [SignPath Foundation](https://signpath.org).

## What is signed

Only `MuteSense.exe` from the [Releases](https://github.com/M7-xx/MuteSense/releases) page. It is built from
this repository by GitHub Actions ([release workflow](.github/workflows/release.yml)), never on a personal
computer. Builds made on your own machine are not signed.

## Team roles

| Role | Members |
| --- | --- |
| Authors (committers) | [M7-xx](https://github.com/M7-xx) |
| Reviewers | [M7-xx](https://github.com/M7-xx) |
| Approvers | [M7-xx](https://github.com/M7-xx) |

Changes from people outside the team come in as pull requests and are reviewed before they are merged.
Every signing request is approved by hand.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested
by the user or the person installing or operating it.

MuteSense has no network code at all. It reads the controller and the Windows volume mixer on your PC, and
saves its settings to `%APPDATA%\MuteSense\settings.ini`.
