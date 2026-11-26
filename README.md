<p align="center">
  <img src="docs/icon.png" alt="The rvt icon: a white mouse on a blue tile" width="96">
</p>

# rvt

**English** | [Português (Brasil)](README.pt-BR.md)

Settings for Rapoo VT mice on Windows, as a window or a command line. No vendor app needed.

rvt configures Rapoo VT-series gaming mice on Windows without the vendor's app ("A HUB"): DPI, polling rate, sensor, buttons, macros, profiles, power and backups. It is open source, has no account, no telemetry and no network code, and talks to the mouse only over USB. Unofficial, not affiliated with Rapoo.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/screenshots/dpi-dark-en.png">
    <img src="docs/screenshots/dpi-light-en.png" alt="The DPI page of the rvt window: the active stage, 3200 DPI, and the seven stages with their sliders" width="760">
  </picture>
</p>

The window above is running in demo mode, against a simulated mouse.

**Download:** [latest release](https://github.com/matheusgomes062/rvt/releases/latest) (Windows 10 or 11, 64-bit, no installer).<br>
**Tested on:** a VT7 MAX through its 2.4 GHz receiver. Other models and pairing are untested, see [Status](#status).<br>
**Be careful:** rvt writes to the mouse's memory. It saves a backup before changes to a profile's settings or buttons, see [Safety](#safety).

## Contents

- [Status](#status)
- [Features](#features)
- [Download and run](#download-and-run)
- [Safety](#safety)
- [Using rvt](#using-rvt)
- [Privacy](#privacy)
- [Build from source](#build-from-source)
- [How it works and project layout](#how-it-works-and-project-layout)
- [Limitations and ideas](#limitations-and-ideas)
- [Credits and licence](#credits-and-licence)
- [Disclaimer](#disclaimer)

## Status

rvt is at version 0.1.1. What has and has not been checked on a real mouse:

- **Tested on real hardware.** A VT7 MAX (mouse firmware 1.45) through its 2.4 GHz receiver (USB id `24AE:1416`; receiver firmware read as 30 and 175, shown as 0.30 and 1.75), on Windows 11, using the command line:
  - reading the mouse and its settings;
  - changing settings (the settings tried were written, read back and then undone);
  - remapping a button, and the refusal to remove the last left click;
  - creating, switching to and deleting a profile;
  - saving, binding to a button and deleting a macro.

  The window opened and read the real mouse before its redesign. Writing from the window has not been tried on real hardware.
- **Implemented, not tested on real hardware.**
  - Pairing the mouse with the receiver (`rvt pair`, the Receiver page). Only its read-only status query has been run on a real receiver.
  - The USB cable link. It uses a different link byte and was never tried.
  - What a remapped button or a macro does when it is pressed. Only that the data stays on the mouse was checked.
  - Writing from the window: Apply on the DPI, Performance, Sensor, Power and Buttons pages, and the Macros, Profiles, Backup and Receiver pages. The window has only run against the simulated mouse and receiver.
  - Restoring a backup (`rvt restore`, the Backup page).
- **Not offered.** Firmware update and factory reset. The code has neither, and the transport guard refuses them. For those you still need the vendor's app.
- **Untested.** Other VT models. Models with the same chip should use the same protocol, but none has been tried.

rvt runs only on Windows. More than 570 automated tests cover it, and they run without any hardware.

## Features

### What it configures

| Setting | Values |
|---|---|
| DPI stages | 1 to 7 stages, 50 to 30,000 in steps of 50, with separate X and Y if you want |
| Active stage | Any enabled stage |
| Polling rate | 125, 250, 500, 1000, 2000, 4000, 8000 Hz |
| Button scan rate | 1000, 2000, 4000, 8000 Hz |
| Sensor mode | Office, balanced, firepower, hypercore, competitive, frenzy (depending on the polling rate) |
| Lift-off distance | 0.7 to 1.7 mm |
| Motion sync, angle snapping, ripple control, glass mode | On or off |
| Sensor angle | -30 to 30 degrees |
| Click delay (debounce) on press and on release | 0 to 32 ms (above 16, even values only) |
| Sleep after | 2 to 120 min |
| Radio power, low-battery light | Adaptive or maximum; on or off |
| Buttons | All ten buttons: mouse button, key, combination, up to three keys together, media key, DPI functions, sniper, rapid fire, polling switch, next profile, next receiver, macro, scroll, disabled, default |
| Macros | 12 macros: list, show, save from a text file, delete, export |
| Profiles | 8 profiles: list, switch, create (optionally copying another), rename, delete |
| Pairing | Pair the mouse with the 2.4 GHz receiver. Not tested on real hardware, see [Status](#status) |

It also shows the battery, the current DPI, the firmware versions and the function of each button. Firmware update and factory reset are not offered.

### The window

The sidebar shows the mouse (name, active profile, connection type, battery and current DPI, with a button to read the mouse again) and one page per topic.

- **DPI, Performance, Sensor, Power.** DPI stages and axes; polling rate, button scan rate and sensor mode; lift-off distance, sensor angle and the correction options; sleep time, low-battery light and radio power.
- **Buttons.** Click delay and the list of the ten buttons. Choosing a button opens a function picker with the tabs Mouse, Wheel (only for the two wheel buttons), Keyboard (press the key while the picker listens, or search by name), Combination (Ctrl, Shift, Alt, Win and one or two keys; with no modifier, up to three keys), Media, DPI, Functions (sniper, rapid fire, polling switch, next profile, next receiver), Macro (the macros on the mouse), Disabled and Default. The choice becomes an unsaved change, with a blue dot on the row, and a row that is not on its default gets a button to restore it. rvt checks the mouse rules against the whole profile as it would be after the change. If one is broken (for example "At least one button has to stay a left click"), the page says which, offers **Restore default** and blocks Apply.
- **Macros.** Up to twelve, each with its own page: name, playback mode (repeat N times, toggle on each click, while held) and events, which you can type or record.
- **Profiles.** Up to eight: use, rename, delete, or create one in the first free slot, optionally copying the current profile.
- **Backup.** Save a backup, list the saved ones, and restore one after seeing exactly what would change.
- **Receiver.** Receiver firmware, work mode, radio address and connection type, plus the **Pair…** dialog.
- **Preferences and About.** Language (Portuguese or English) and theme (system, light or dark); About shows the version, what rvt does not do, the mouse model and firmware, and the files rvt keeps.

### The command line

`rvt.exe` does the same through commands: `list`, `info`, `status`, `get`, `set`, `buttons`, `keys`, `profile`, `macro`, `pair`, `backup`, `restore`, `dump` (reads memory) and `help`. See [Using the command line](#using-the-command-line).

### Screenshots

All screenshots are of the demo mode (simulated mouse), in the dark theme. The window also has a light theme. [docs/screenshots](docs/screenshots) holds every page in both themes and every state in Portuguese, and the eight English images used in this README.

<table>
<tr>
<td valign="top"><img src="docs/screenshots/dpi-dark-en-pending.png" alt="The DPI page with three unsaved changes and the floating Apply bar" width="380"><br>Unsaved changes: the blue dots mark the pages and rows that changed, and the bar at the bottom counts them. Nothing is sent until Apply.</td>
<td valign="top"><img src="docs/screenshots/performance-dark-en.png" alt="The Performance page with the polling rate and the sensor mode" width="380"><br>Performance: polling rate, button scan rate and the sensor mode, which each polling rate keeps for itself.</td>
</tr>
<tr>
<td valign="top"><img src="docs/screenshots/sensor-dark-en.png" alt="The Sensor page with lift-off distance, sensor angle and the correction options" width="380"><br>Sensor: lift-off distance, sensor angle and the correction options.</td>
<td valign="top"><img src="docs/screenshots/buttons-dark-en-picker.png" alt="The function picker for the bottom button, on the Combination tab" width="380"><br>The function picker of a button, here building the combination Ctrl+S.</td>
</tr>
<tr>
<td valign="top"><img src="docs/screenshots/backup-dark-en-compare.png" alt="The Backup page comparing a saved backup with the mouse" width="380"><br>Restoring a backup: only the settings that differ are listed, and nothing is sent until you confirm.</td>
<td valign="top"><img src="docs/screenshots/receiver-dark-en-pair-confirm.png" alt="The pairing dialog with the risk notice and the checks before starting" width="380"><br>The pairing dialog: the risk, the checks and the current radio address come first, and pairing starts only after you type the word.</td>
</tr>
</table>

## Download and run

1. Download `rvt-gui.exe` (the window) and `rvt.exe` (the command line) from the [latest release](https://github.com/matheusgomes062/rvt/releases/latest) (v0.1.1). The release also carries `LICENSE` and `THIRD-PARTY-NOTICES.txt`.
2. Run `rvt-gui.exe`, or open PowerShell in the folder that holds the files and run `.\rvt.exe help`.

There is no installer. rvt needs Windows 10 or 11, 64-bit (tested on Windows 11), and no other runtime: the C runtime is linked in. The window needs a graphics driver with OpenGL 2.0 or newer (any normal GPU driver has it). If the window does not open, `rvt.exe` still works.

**The files are not code-signed.** The first time you run a downloaded copy, Windows SmartScreen may show "Windows protected your PC" with a "More info" link; after it, a "Run anyway" button appears. This only means Windows has no reputation data for the file, which is normal for a new, unsigned program. Your antivirus may ask too. If you prefer not to run a downloaded executable, [build it from source](#build-from-source). [Privacy](#privacy) shows how to check what a build can do.

**Where it keeps files.** In `%LOCALAPPDATA%\rvt`: the profile backups (`backups\`) and `gui.txt` (language, theme and window size). Nothing else is installed and nothing starts with Windows. To remove rvt completely, delete the executables and the `%LOCALAPPDATA%\rvt` folder.

**Demo mode.** `rvt-gui.exe --demo` opens the window with a simulated mouse and receiver, so you can look around without a mouse. It touches no device and keeps its backups in memory only.

## Safety

- **A backup is saved before changes to a profile's settings or buttons.** Before the first write of `set`, `restore`, `profile create --copy-from` and `profile delete` (the command line can skip this with `--no-backup`), and of Apply, Restore, **New profile** with a copy and Delete profile in the window, rvt saves the whole profile to `%LOCALAPPDATA%\rvt\backups`. A backup can be restored from the Backup page or with `rvt restore`. Macros are not part of a profile backup: saving over a macro or deleting one saves nothing and cannot be undone. Switching or renaming a profile saves no backup either.
- **Close the vendor's app while you use rvt.** Two programs sending commands to the mouse at the same time can take each other's replies. rvt looks for `A HUB.exe` and warns you when it is running; the window shows a banner, and the command line prints a warning before commands that write.
- **Pairing can leave the mouse without its wireless link.** Pairing has never been run on a real mouse. If it stops halfway, the mouse loses its 2.4 GHz link until it is paired again; on the USB cable it keeps working. For this, rvt talks only to the receiver, requires exactly one receiver plugged in and the mouse's cable unplugged, shows the risk and the current radio address, and starts only after you type the word `pair` (`parear` in the Portuguese window). If anything goes wrong it takes the receiver out of pairing mode and tells you the state it reached and which command recovers it (`rvt pair exit`, or **Leave pairing mode** in the window).
- **Deleting is final.** When a profile is deleted, the firmware resets its settings to the defaults, so rvt saves a backup first and asks you to confirm. Profile 1 can never be deleted. A deleted macro cannot be brought back, and a macro that a button uses cannot be deleted.
- **If the mouse does not answer, it is probably asleep.** Move the mouse. The window tries again as soon as it wakes up, and the changes you made stay in the window until the mouse answers. If it keeps failing, unplug and replug the receiver or the cable.
- **If a write fails halfway,** the message says what state the mouse is in and which command or button finishes or undoes the change.

## Using rvt

### Using the window

**Unsaved changes.** The changes you make on DPI, Performance, Sensor, Power and Buttons stay unsaved. The bar at the bottom counts them, and only **Apply** sends them to the mouse; **Discard** goes back to what the mouse has. A blue dot in the sidebar marks a page with unsaved changes. If a rule of the mouse is broken, Apply is blocked and the page says why. If you close the window with unsaved changes, it asks "Close without applying?" first. Profiles, Macros, Backup and pairing take effect at once and do not go through Apply.

**Shortcuts.** They work only while the rvt window has the focus, and not while a dialog is open, a text field is being edited, a key is being picked or a macro is recording.

| Keys | Action |
|---|---|
| Ctrl+S | Apply (on a macro's page: save the macro to the mouse) |
| F5 | Read the mouse again (search again when no mouse is connected) |
| Ctrl+1 to Ctrl+9, Ctrl+0 | Open the first ten pages in the order of the sidebar, DPI to Preferences |
| Esc | Close the open dialog (for example the function picker); stop recording a macro |

**Profiles.** The mouse keeps up to eight; the list shows the profiles that exist (the name, and "In use" on the active one) and "N of 8 profiles". **Use**, rename (pencil), delete (bin) and **New profile** take effect at once. **New profile** fills the first free slot; `rvt profile create N NAME` lets you choose the slot. If there are unsaved changes, switching profile asks whether to apply or discard them first. Creating a profile takes a name of 1 to 16 bytes (a longer one is cut to 16 bytes and the window says so) and can copy the settings of the current profile. Deleting says what happens: the mouse resets that profile to the factory defaults, a backup is saved first and, if it was the active profile, the mouse moves to profile 1. Profile 1 cannot be deleted. When the mouse itself changes profile (a "next profile" button), the window follows without leaving the page you are on.

**Macros.** A macro is a sequence of keys and clicks with the waits between them. **Record** captures the keys and clicks you make inside the marked area of the window, with their timing; Esc or the same button stops it. Only the rvt window is listened to, and only while it records. **Save to mouse** and **Delete macro** take effect at once. The bar at the bottom shows recording, checking (the mouse takes 4 seconds to save), saved, or the error. A macro that a button uses is not deleted: the window says which buttons use it. An unsaved edit stays on the macro's page, and leaving it or choosing another macro asks before discarding.

**Backup and restore.** **Save backup** keeps the current settings; the list shows each backup's date, profile and firmware. **Restore…** compares the backup with the mouse and lists only what would change. Nothing is sent until you confirm, and buttons, the profile name and everything else stay as they are.

**Pairing.** **Pair…** on the Receiver page opens the dialog. It first shows the risk, the current radio address and the conditions (one receiver, the mouse's cable unplugged), and **Start pairing** is enabled only after you type "pair" ("parear" in the Portuguese window). Then it asks you to switch the mouse off and on and to hold the left, middle and right buttons together for 3 seconds. While pairing runs the window does nothing else and the dialog cannot be closed; if you close the window, rvt first takes the receiver out of pairing mode (`A1 84` and a check of the mode) and only then closes. At the end the dialog shows the new radio address, or the exact state the receiver was left in, with the recovery button rvt suggests (**Leave pairing mode** or **Try again**). Not tested on real hardware.

**Language and theme.** Both follow Windows until you choose in **Preferences**. With no mouse, with several mice, with the mouse asleep or after an error, the window says what happened and what to do.

### Using the command line

```powershell
rvt info                      # connection, ids and firmware versions
rvt status                    # current battery, DPI and polling rate
rvt get                       # every setting of the profile
rvt set polling=1000 dpi-stage=3
rvt set dpi-list=800,1600,3200
rvt --dry-run set sleep=30    # show what would be sent, write nothing
rvt backup my-profile.txt
rvt restore my-profile.txt
rvt buttons                   # the ten buttons and what each does
rvt set button.back=media:volume-down button.forward=media:volume-up
rvt set button.bottom=macro:1 # macro 1 must exist
rvt keys                      # key and media key names
rvt profile list
rvt profile create 2 Games --copy-from 1
rvt profile switch 2
rvt macro save 1 click.txt    # read the file and save it as macro 1 (UTF-8)
rvt macro list
rvt pair status               # read-only
rvt help
```

A macro file (`click.txt`) is plain text, one event per line:

```text
name Double click
play repeat 1
click left 20 50
click left 20
```

Exit codes: 0 ok, 1 usage or validation error, 2 no device found, 3 device or protocol error.

<details>
<summary>Command reference: every command, option and setting</summary>

**Commands**

| Command | What it does |
|---|---|
| `list` | HID interfaces of connected Rapoo devices; marks the two rvt uses |
| `info` | Connection type, product ids, firmware versions, work mode |
| `status [--timeout S]` | Wait for one status report (default 8 s) and print it decoded |
| `get [--json] [--buttons]` | Read the profile and print every setting |
| `set KEY=VALUE ...` | Change settings and buttons (settings below) |
| `buttons [--json]` | The ten buttons of the profile and what each does |
| `keys` | The key and media names that `key:`, `combo:`, `keys:` and `media:` accept |
| `profile list` | The 8 profiles: name, existing or empty, which one is active |
| `profile switch N` | Switch the mouse to an existing profile |
| `profile create N NAME [--copy-from M]` | Fill an empty slot with a named profile; `--copy-from` copies all settings and the ten buttons of profile M |
| `profile rename N NAME` | Rename an existing profile |
| `profile delete N` | Delete a profile (never profile 1); the firmware also resets its settings to the defaults, so a backup is saved first |
| `macro list` | The 12 macros: number, name, play mode, number of events |
| `macro show N` | Print macro N in the text format |
| `macro save N FILE [--name NAME]` | Save a macro from a text file into slot N. The name comes from the file's `name` line unless `--name` is given; with neither, it is `MacroN`. Asks before replacing a macro unless `--yes` |
| `macro delete N` | Delete macro N (refused while a button of any profile uses it) |
| `macro export N FILE` | Write macro N to a text file; refuses to overwrite FILE unless `--yes` |
| `pair status` | Read-only: the receiver's work mode and radio address |
| `pair exit` | Take the receiver out of pairing mode (the recovery command) |
| `pair` | Pair the mouse with its receiver. Untested on real hardware |
| `backup [FILE]` | Write a backup of the profile (without FILE: to `%LOCALAPPDATA%\rvt\backups`) |
| `restore FILE` | Apply the settings found in a backup (settings only, never button slots, name or checksum); asks first unless `--yes` |
| `dump ADDR LEN` | Read-only hex dump (ADDR in hex, LEN in decimal, at most 4096) |
| `help` | The built-in help |

**Options**

| Option | Meaning |
|---|---|
| `--profile N` | Profile 1 to 8 (default 1), for `get`, `set`, `buttons`, `backup`, `restore` |
| `--pid HEX` | USB product id of the device to use |
| `--link wired\|wireless` | Default: wired when the product id is 0x4000 or above |
| `--dry-run` | Read and validate, print the frames, send no write (`set`, `restore`) |
| `--no-wait` | Do not wait for the mouse to save (not for macros and pairing) |
| `--no-backup` | Do not save a backup before the first write (only where one is made: `set`, `restore`, `profile create --copy-from`, `profile delete`) |
| `-y`, `--yes` | Do not ask for confirmation; `macro export` overwrites an existing file. It never skips the word of `pair` |
| `--name NAME` | The name of a macro, for `macro save` |
| `--copy-from M` | The profile to copy, for `profile create` |
| `-v`, `--verbose` | Print every frame sent and reply received, in hex |
| `-h`, `--help` | Print the built-in help |

**Settings for `set`** (several per call)

| Setting | Values |
|---|---|
| `polling` | 125, 250, 500, 1000, 2000, 4000, 8000 |
| `key-scan` | 1000, 2000, 4000, 8000 |
| `sensor-mode` | office, balanced, firepower, hypercore, competitive, frenzy: for the polling rate in effect after this command, and only the modes the vendor's software offers at that rate |
| `dpi-stage` | Active stage, 1-based, at most the enabled count |
| `dpi-stages` | Enabled count, 1 to 7 |
| `dpi.N` | `V` or `X,Y`: the DPI of stage N (1 to 7) |
| `dpi-list` | `V1,V2,...`: 1 to 7 values, which become stages 1 to k and the enabled count k |
| `lod` | Lift-off distance, 0.7 to 1.7 in steps of 0.1 |
| `motion-sync`, `angle-snap`, `ripple`, `glass` | `on` or `off` |
| `sensor-angle` | -30 to 30 |
| `debounce-press`, `debounce-release` | 0 to 32 (above 16, only even values) |
| `sleep` | 2 to 120 minutes |
| `rf-power` | `adaptive` or `max` |
| `low-battery-light` | `on` or `off` |
| `button.NAME` | The function of a button. NAME is left, middle, right, dpi-up, dpi-down, forward, back, wheel-up, wheel-down or bottom |

DPI values are 50 to 30000 in multiples of 50. Stages and profiles are 1-based on the command line.

**Button functions** (`button.NAME=ACTION`)

| Action | Function |
|---|---|
| `left`, `right`, `middle`, `back`, `forward` | A mouse button |
| `key:NAME` | A keyboard key |
| `combo:MOD+...+KEY[+KEY2]` | A combination, for example `combo:ctrl+c` |
| `keys:K1[+K2[+K3]]` | Up to three keys together |
| `media:NAME` | A media key, for example `media:volume-up` |
| `dpi-up`, `dpi-down`, `dpi-cycle-up`, `dpi-cycle-down` | DPI functions |
| `sniper`, `fire`, `polling-switch`, `profile-next`, `receiver-next` | Sniper mode, rapid fire, polling rate switch, next profile, next receiver |
| `macro:N` | Macro 1 to 12 (it must exist and have at least one event) |
| `wheel-up`, `wheel-down`, `wheel-left`, `wheel-right` | Scrolling, wheel buttons only |
| `disabled` | The button does nothing |
| `default` | The button's own default |

At least one button stays a plain left click, and the two wheel buttons take only wheel functions. Slots of buttons this mouse does not have (slots 7, 8, 11, 12 and 14 of the profile) are never written. `rvt keys` lists the key names.

**Macro file format** (one event per line, `#` starts a comment)

| Line | Meaning |
|---|---|
| `name TEXT` | 1 to 16 UTF-8 bytes |
| `play repeat N`, `play once`, `play toggle`, `play held` | N is 1 to 65533. Toggle: the button starts and stops the macro. Held: it plays while the button is held |
| `down KEY [WAIT]`, `up KEY [WAIT]` | Key press and release, with WAIT ms (0 to 32767) after it |
| `mousedown BUTTON [WAIT]`, `mouseup BUTTON [WAIT]` | Left, right, middle, back, forward |
| `wheel up\|down\|left\|right [WAIT]` | One wheel step |
| `move X Y [WAIT]` | Pointer move, -2048 to 2047 |
| `tap KEY [HOLD [WAIT]]` | Down, wait HOLD (default 20 ms), up, wait WAIT |
| `click BUTTON [HOLD [WAIT]]` | The same for a mouse button |
| `wait MS` | Adds to the wait of the previous event |

`macro show` and `macro export` also print what a macro written by another tool can hold, so that nothing read from the mouse is lost and the text reads back as the same macro: `pointer BUTTONS X Y V H [WAIT]` (a full pointer event), `rawdown CODE [WAIT]` and `rawup CODE [WAIT]` (an event code rvt does not know, kept as read), and a trailing `flag` on `wheel`, `move` and `pointer` (keeps the press bit as read). `rvt help` explains each one. A macro is at most 4080 bytes (about 1350 key events). In toggle mode a wait of 0 becomes 20 ms.

**Behaviour notes**

- **Buttons.** The rules above hold on the ten slots as they would be after the change. `default` writes the explicit default of the button. When a change moves the left click from one button to another (for example `button.left=key:a button.forward=left`, or swapping left and right), the button that becomes the left click is written first, so a write that fails halfway never leaves the profile without a left click. The same holds for `profile create --copy-from`.
- **Macros.** To save, rvt follows the protocol's sequence, waits 4 s, reads the macro back and, if it did not stay, saves again (up to 3 tries). A write that gets no reply also counts as "did not stay" and repeats the whole sequence. If it still fails, the message says the macro may be half written and which commands fix it (`macro save` again, or `macro delete`). A macro used by a button of any profile cannot be deleted, nor replaced by a file without events. The file must be UTF-8 (with or without a byte order mark). A UTF-16 file, which PowerShell 5 writes with `>` or `Out-File`, is refused with a message that says so; use `Set-Content -Encoding utf8`.
- **Profiles.** The firmware resets a profile's settings when its name is erased, so `delete` asks for confirmation and saves a backup first. Profile 1 is never deleted. If a `create --copy-from` or a `delete` stops halfway, the error says what state the profile is in (it exists, it was deleted), which fields were already written, where the backup is and which command finishes or undoes the job.
- **Numbering.** Profiles go from 1 to 8 on the command line (the `--profile` option and all output). The backup file keeps `profile:` from 0 to 7.
- **Pairing.** `rvt pair`, `rvt pair status` and `rvt pair exit` talk only to the receiver, never to the mouse, and run only with exactly one receiver plugged in. `rvt pair status` only reads. `rvt pair` shows the steps and the risk and the current radio address, and goes on only if you type the word `pair`; no option skips this, not even `--yes`. It refuses to start if any Rapoo device is on a USB cable: unplug the mouse's cable first. Once the receiver is in pairing mode (`A0 81`), every way out other than success (a refused or unanswered frame, the wait running out, Ctrl+C, an internal error) sends `A1 84` and checks that the mode reads 0 again. Ctrl+C does not kill the program during this part: it is held back and the cleanup runs first. If the receiver drops off USB (which the analysis of the vendor's protocol says it probably does when it stores the new address), the program waits up to 5 s for a receiver with the same product id, reopens it and goes on; with two identical receivers it reopens neither. The wait is bounded by time and not only by count: 45 s at most (35 s of reads plus 10 s of slack), as step 4 of the printed text says. On any failure the program says what state it stopped in and which command recovers. A radio address that could not be read is reported as "could not be read", never as zeros. `rvt pair exit` always takes the receiver out of pairing mode.

</details>

## Privacy

Privacy is the first requirement of the project. What rvt does not do:

- It does not use the network. Neither executable imports a network library, and the source has no network code.
- It has no login, no account, no telemetry, no ads and no update check.
- It does not start with Windows, install a service or stay in the tray.
- It does not read the clipboard, the list of installed programs or the active window.
- It does not read the keyboard outside its own window. The key picker and macro recording use only the key events that the rvt window receives while it has the focus, and there is no global keyboard hook. If the window loses the focus (Alt+Tab, a click on another window), recording stops at once, and keys still held down do not enter the macro.
- It does not update firmware and does not factory-reset the mouse. Neither exists in the code, and the transport guard refuses them.
- It does not write to the buttons the mouse does not have (slots 7, 8, 11, 12 and 14 of the profile).

**The one thing it looks at outside the mouse.** To warn you that the vendor's app is open (its replies and rvt's can get mixed up), rvt walks the list of processes running on Windows and compares each executable's name with `A HUB.exe`, ignoring case. In the window it does this when it reads the profile, at each status report from the mouse (about every 3 s) and before each write. In the command line it does it once, at start-up, and only for commands that write to the mouse or use the receiver (`set`, `restore`, `profile switch|create|rename|delete`, `macro save|delete`, `pair`, `pair status`, `pair exit`). Only that name is compared; nothing else from the list is kept, shown or sent. The code is in `src\hid_windows.rs` (`vendor_app_running`).

**What it reads from Windows, locally.** For the window only: the language (the `LC_ALL`, `LC_MESSAGES` and `LANG` variables first, then the Windows display language), the time zone offset (to show backup times), whether animations are on, and the light or dark setting (read by the window library). The window also sets the colours of its own title bar through a Windows call. Nothing leaves the computer.

**What it writes.** Only these files: in `%LOCALAPPDATA%\rvt`, the profile backups (`backups\`) and `gui.txt` (language, theme and window size, written when you change one of them or resize the window); and, only when you ask, the macro file that `rvt macro export` writes where you say, or the backup file that `rvt backup FILE` writes where you say. Demo mode writes nothing, except that `--demo --screenshot FILE` saves the image FILE. `rvt-gui.exe --icon FOLDER`, a developer mode that opens no window and touches no device, writes the three icon files (`rvt.ico`, `icon-256.png`, `icon-512.png`) into FOLDER.

**How to check these claims yourself:**

```powershell
cargo tree -p rvt -e normal        # the core has no dependencies
cargo tree -p rvt-gui -e normal    # the window uses eframe/egui, png and raw-window-handle
dumpbin /dependents rvt-gui.exe
```

The output of `dumpbin` (it comes with the Visual Studio C++ tools) should not list `ws2_32`, `winhttp`, `wininet` or `urlmon`. You can also search the source for network code: `src\` and `gui\src\` contain none.

## Build from source

You need:

- Rust 1.95 or newer with the `x86_64-pc-windows-msvc` toolchain. The window crate requires it (eframe and egui 0.37) and uses the 2024 edition; the core crate uses the 2021 edition and has no dependencies.
- The C++ component of Visual Studio ("Desktop development with C++") for the linker.

```powershell
cargo build --release --workspace
cargo test --workspace
```

The executables land in `target\release`: `rvt.exe` and `rvt-gui.exe`. Both carry the app's icon, `assets\rvt.ico`: a build script for each (`build.rs` for the command line, `gui\build.rs` for the window, both using `build\icon_res.rs`) turns it into a resource file and hands that to the linker, with no `rc.exe` and no extra crate. On a target other than Windows MSVC, or if the file is missing, the build only warns and the executables have no icon. `.cargo\config.toml` sets `-C target-feature=+crt-static`, which links the C runtime statically so both run without the Visual C++ redistributable. Release builds use `opt-level = "s"`, LTO and stripping (see `Cargo.toml`).

If the folder path is too long, the linker fails with `LNK1104`. Use a shorter folder or point `CARGO_TARGET_DIR` at one:

```powershell
$env:CARGO_TARGET_DIR = 'C:\t\rvt'
```

**Release binaries.** Maintainers build the binaries for a release with `scripts\release.ps1`, not with a plain `cargo build --release`: the script remaps the machine's paths out of the executables, scans them for leftovers and then copies `rvt.exe`, `rvt-gui.exe`, `LICENSE` and `THIRD-PARTY-NOTICES.txt` to the folder given with `-Out` (default `dist`). The `dist` folder is not in git; the built files are attached to the GitHub release. `scripts\third_party_notices.py` regenerates `THIRD-PARTY-NOTICES.txt` from `cargo metadata` and `cargo tree` (offline, so the crates must already be downloaded): `python scripts/third_party_notices.py . THIRD-PARTY-NOTICES.txt`.

**Screenshots.** The images in `docs\screenshots` come from the window's demo mode (a simulated mouse, no device touched). To regenerate them:

```powershell
cargo build -p rvt-gui
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\screenshots.ps1
```

The script uses `target\debug\rvt-gui.exe` (or `$env:CARGO_TARGET_DIR\debug`, or what the `-Exe` parameter says) and writes to `docs\screenshots` (`-Out` changes the folder). The script first deletes the PNG files in the output folder. It makes the Portuguese set (every page in both themes, plus every state in dark) and the English set used by this README, named `<page>-<theme>-en[-<state>].png`. A single image comes from `rvt-gui.exe --demo --screenshot FILE --page dpi --theme dark --lang en`.

**Icon.** The icon is drawn by the window's own code (`gui\src\app_icon.rs`), the same picture the window shows in its title bar and the taskbar. To regenerate `assets\rvt.ico` (16 to 256 px) and `docs\icon.png` (the image at the top of this README):

```powershell
cargo build -p rvt-gui
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\icon.ps1
```

The script finds `rvt-gui.exe` as the screenshot script does and runs `rvt-gui.exe --icon FOLDER`, which opens no window and touches no device. Rebuild afterwards so the executables carry the new icon. A test fails if the files in the repository no longer match the code.

## How it works and project layout

**How a change is written.** Every change to a profile's settings or buttons goes the same way, in the window and in the command line (macros, switching and renaming profiles, and pairing have their own sequences, described in the behaviour notes of the command reference):

1. The value is validated before anything is written.
2. The current value is read. If it is already equal, nothing is sent.
3. Before the first write, the whole profile is saved to `%LOCALAPPDATA%\rvt\backups`.
4. The value is written and read back. If the read-back does not match, the program stops.
5. The firmware saves by itself about 2 to 3 seconds later and updates the block checksum. The program waits for that checksum to change to confirm that it was saved.

The transport layer has a guard: an explicit list of what may leave the program. It allows memory reads, the information query, writes to the configuration fields and the ten buttons, to the profile name, to the active-profile byte and to the macro bodies and names, and, for the receiver, only `B0` (the information query), `A7` (work mode), the read of the receiver's memory, and the pairing frames `A0 81`, `A1 8F` with four bytes and `A1 84`. Everything else is refused. Factory reset and the firmware interface do not exist in the code.

**Layout.**

- `src/`: the core crate `rvt` and the command line (`rvt.exe`). It has zero dependencies. Only `hid_windows.rs` contains `unsafe` code (the calls into Windows); the rest is pure and testable without hardware. `fake.rs` is the in-memory fake mouse and receiver: the tests use it, and so does the window's demo mode (`--demo`), through the `demo` feature.
- `gui/`: the window crate `rvt-gui` (eframe/egui 0.37, `#![forbid(unsafe_code)]`). The Inter font is embedded from `gui/assets`.
- `assets/rvt.ico`: the icon of both executables, made by `scripts/icon.ps1`.
- `build.rs`, `gui/build.rs` and `build/icon_res.rs`: the build scripts that embed the icon in `rvt.exe` and `rvt-gui.exe` (standard library only).
- `tests/fixtures/`: a profile block read from a VT7 MAX, for the tests.
- `docs/PROTOCOL.md`: the protocol as verified on a VT7 MAX: HID interfaces, commands and replies, the memory map, profiles, macros and pairing, and what rvt does with each. It was written for interoperability, from observed USB traffic, from read-only probes of the device and from reading the vendor's web configurator as text. No vendor code, firmware or assets are included in this repository.
- `docs/screenshots/`: the images, from the demo mode. `docs/icon.png`: the icon at 256 px, for this README.
- `scripts/`: `screenshots.ps1` (the images), `icon.ps1` (the icon), `release.ps1` (the release build) and `third_party_notices.py` (the notices).
- `LICENSE` and `THIRD-PARTY-NOTICES.txt`: the licences.

## Limitations and ideas

The unproven parts and the missing features are listed in [Status](#status). Also:

- It uses the Windows HID API directly, so there is no Linux or macOS build.
- The sideways scroll functions (`wheel-left`, `wheel-right`) are saved the way the vendor's app saves them, but were not tried on a mouse.
- The window needs a mouse to show its settings. Without one it only explains what to do; demo mode lets you look around.
- Ideas: signed releases, tests on more VT models, and tests of writing from the window and of pairing on real hardware, if you can run them safely.

## Credits and licence

The command framing and much of the memory map were first documented by [pedro3z0/rapoo-software-linux](https://github.com/pedro3z0/rapoo-software-linux) (MIT). rvt is an independent implementation in Rust and contains no code from that project; its findings were re-checked on a VT7 MAX, and anything not re-checked is marked "from reference" in [docs/PROTOCOL.md](docs/PROTOCOL.md).

The window embeds the [Inter](https://github.com/rsms/inter) typeface and is built with [egui and eframe](https://github.com/emilk/egui).

rvt is MIT-licensed ([LICENSE](LICENSE)). The embedded Inter font (`gui/assets/Inter-opsz-wght.ttf`) is © 2016 The Inter Project Authors under the SIL Open Font License 1.1 (`gui/assets/Inter-OFL.txt`) and is not covered by the MIT licence. The executables also include the egui default fonts and Rust crates, all under their own open licences (MIT, Apache-2.0, OFL 1.1, Ubuntu Font Licence and others); see [THIRD-PARTY-NOTICES.txt](THIRD-PARTY-NOTICES.txt). The release carries `LICENSE` and `THIRD-PARTY-NOTICES.txt`.

## Disclaimer

rvt is an independent, unofficial project. It is not affiliated with, endorsed by, sponsored by or supported by Rapoo or any of its affiliates. "Rapoo", "VT7 MAX", "A HUB" and other product names are trademarks or registered trademarks of their respective owners and are used here only to identify the hardware and software rvt works with. "Windows" is a trademark of Microsoft Corporation. The protocol notes in `docs/` were written for interoperability from observed USB traffic, read-only probes of the device and a reading of the vendor's web configurator as text; rvt contains no vendor code, firmware or artwork.

rvt writes to your mouse's on-board memory and can change your receiver's pairing. Use it at your own risk: a wrong or interrupted write can leave a setting, profile or pairing in a state you have to restore with the vendor's software or by re-pairing. Make a backup first (`rvt backup` / the Backup page). rvt is provided "as is", without warranty of any kind, as stated in the MIT licence ([LICENSE](LICENSE)); the authors are not liable for any damage to devices, data or anything else.
