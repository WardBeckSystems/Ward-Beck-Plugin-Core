# Uninstall scripts

Every plug-in zip (VST3, CLAP, standalone, AAX) carries an uninstaller for its operating system, made from these
templates by the release workflows (`@CRATE@` → `wbs-m464`, `@NAME@` → `WBS M464`):

| OS | In the zip | Run |
|---|---|---|
| Linux | `uninstall.sh` | `bash uninstall.sh` |
| macOS | `uninstall.command` | double-click, or `bash uninstall.command` |
| Windows | `uninstall.ps1` + `uninstall.cmd` | double-click `uninstall.cmd` |

Each lists what it finds (VST3, CLAP, AAX, standalone app in the standard folders), asks, then removes it.
The Audio Tap has its own (`linux/`, `macos/`, `windows/` in Ward-Beck-Audio-Tap).
