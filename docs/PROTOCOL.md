# Rapoo VT configuration protocol, as verified on a VT7 MAX

This describes how a host configures a Rapoo VT-series mouse over USB HID. Every
statement marked **verified** was observed on a VT7 MAX (mouse firmware 1.45) through
its 2.4 GHz receiver (USB `24AE:1416`) on Windows 11, either in a capture of the vendor
application ("A HUB" 1.0.19) or with read-only probes and reversible writes made through
the command line (section 8 lists them). It was written for interoperability, from observed
USB traffic, from read-only probes of the device and from reading the vendor's web
configurator as text. No vendor code, firmware or assets are included in this repository.

The framing and most of the memory map were first published by
[pedro3z0/rapoo-software-linux](https://github.com/pedro3z0/rapoo-software-linux) (MIT).
Items taken from that project and not re-checked here are marked **from reference**.

A HUB and rvt answer on the same HID collection, so a write made while A HUB runs can
have its replies taken by the other program. rvt therefore looks for it: it walks the
running processes (`CreateToolhelp32Snapshot`) and compares each executable name with
`A HUB.exe`, ignoring case. The window does this when it reads the profile, on each status
report (about every 3 s) and before each write. The command line does it once, at start-up,
and only for commands that write to the mouse or use the receiver. Only that name is compared; nothing else from the list is kept, shown or sent (`src/hid_windows.rs`,
`vendor_app_running`).

## 1. HID interfaces

The receiver is a composite device with three HID interfaces. On Windows each top-level
collection is a separate device path.

| Interface | Usage page : usage | Report id | Size (with id) | Purpose |
|---|---|---|---|---|
| 0 | 0x0001 : 0x02 | 0x01 in | 8 | Mouse movement |
| 1 | 0x0001 : 0x06 | 0x02, 0x03 in | 9, 19 | Keyboard (for remapped keys) |
| 1 | 0x000C : 0x01 | 0x05 in | 3 | Consumer control |
| 1 | 0x0001 : 0x80 | 0x04 in | 2 | System control |
| 1 | **0xFF00 : 0x0E** | **0x06 in/out** | **33** | **Command channel** |
| 1 | 0xFF00 : 0x0F | 0x08 feature | 33 | Same reply buffer as the command channel |
| 1 | 0xFF00 : 0x10 | 0x09 feature | 33 | Unused (reads as zero) |
| 1 | 0xFF00 : 0x11 | 0x0B in/out | 32 | Unknown |
| 1 | **0xFF00 : 0x02** | **0x07 in** | **16** | **Periodic status report** |
| 2 | 0xFF00 : 0x01 | none | 513 | Firmware update frames. Never used here. |

All verified.

## 2. Commands and replies

A command is an output report with id `0x06` and a 32-byte payload, zero padded.

The reply is fetched, not pushed: issue `GET_REPORT(Input, id 0x06)` on the command
collection (what the vendor app does on Windows), or `GET_REPORT(Feature, id 0x08)` on
the `0xFF00:0x0F` collection. Both return the same 33-byte buffer. Its first byte is a
status code, not a report id. Verified.

| First reply byte | Meaning |
|---|---|
| `0x01` | Done. Data follows (layout depends on the command). |
| `0x02` | Busy. Ask again. |
| `0x00`, rest all zero | No reply yet. Ask again. An unmapped address stays like this forever. |
| `0x00` followed by the first three command bytes | Rejected (for example a read longer than the limit). |

The vendor app waits about 10 ms after the write and then asks every 5 ms. Over the
2.4 GHz link the first answer is often `0x02`.

Through the receiver, a mouse that cannot be reached is not met with silence. Seen
once, with a mouse that had not been touched for hours (presumably in deep sleep): the
receiver rejected `A3` at once (`00 A5 A3 00 00 00 00 00`), sent no status
report, and still answered its own commands (section 2.6). A mouse switched off or out
of range is expected to behave the same, but that was not tested. The window therefore
treats a rejected read over the 2.4 GHz link as "asleep" and tries again on the next
status report. The first rejection after such a report is forgiven (the link may still
be forming); a second one on the following report, a rejection of the reads that
follow a profile-change report, or one on the cable, stays a rejection.

The first payload byte is the link type for commands that go to the mouse:

| Byte | Link |
|---|---|
| `0xA5` | Through the 2.4 GHz receiver. Verified. |
| `0xFF` | Mouse on its USB cable. From reference. |

### 2.1 Read memory, `A4`

```
out:   [link] A4 [len] [addr, u32 little endian]
reply: 01 00 00 00 [len bytes]
```

Verified. `len` up to 24 works and 28 is rejected. The vendor app never asks for more
than 16.

### 2.2 Write memory, `A5`

```
out:   [link] A5 [len] [addr, u32 little endian] [len bytes]
reply: 01 00 00 00
```

Verified with a one-byte write. The new value is readable at once. About 2 to 3 seconds
later the firmware saves the block and updates its checksum on its own (section 3.1).
The host never writes the checksum.

### 2.3 Mouse information, `A3`

```
out:   [link] A3 [00 or 01]
reply: 01 [version, u16 LE] 00 00 [mouse product id, u16 LE] 0F 02 01
```

Verified: version `0x0091` is 145, shown as 1.45. The product id is `0x4616`, the id the
mouse uses on its cable. The last three bytes are not understood. Both argument values
gave the same answer.

### 2.4 Receiver information, `B0`

```
out:   B0 [00 or 01]            (no link byte: the receiver answers itself)
reply: 01 [version byte] 00 00 00 [receiver product id, u16 LE] [one more byte]
```

Verified: argument `00` gave `0x1E` (30) and `01` gave `0xAF` (175). They look like the
versions of the receiver's two firmware images.

### 2.5 Work mode, `A7`

`[link] A7` replied `01` followed by zeros: normal mode. Verified. Other values belong
to pairing, which this document does not cover.

### 2.6 Commands the receiver answers itself

Frames without a link byte are handled by the receiver and never reach the mouse.

```
out:   A7                        receiver work mode
reply: 01 [mode] ...             0 = normal, 1 = pairing

out:   A3 A4 [len] [addr, u32 LE]   read the receiver's own memory
reply: 01 00 00 00 [len bytes]
```

Verified: `A7` replied mode 0. The receiver's memory at 0x00 holds `24AE`, its
product id `1416` and, at 0x10, its firmware version (175). At 0x20 it holds the
radio address it is paired with, four bytes that differ from device to device (for
example `1A 2B 3C 4D`; the real value is not published here), followed by
`5A 00 00 00`: the same eight bytes the mouse holds at its own 0x20. `B0` (section 2.4) and the pairing
frames of section 7 belong to this group.

### 2.7 Commands deliberately left out

Factory reset (`AD 52 3D`) erases every profile, and everything on interface 2 is
firmware update. Nothing here needs them.

### 2.8 How writes behave

Verified by experiment:

- A write stores exactly the bytes sent, `FF` included. The one exception is a
  profile name whose first byte is `00` (section 5.3).
- The mouse acknowledges at once and saves to permanent memory about 2 to 3 seconds
  later. For the blocks that have a checksum (section 3.1) the checksum changes at that
  moment.
- The vendor's web configurator waits 10 ms before asking for the reply, re-asks after
  100 ms on a busy reply, and tries at most 5 times.

## 3. Memory map

Addresses are absolute. Reads of unmapped addresses (for example `0x0180` to `0x01FF`)
never get a reply.

| Range | Content |
|---|---|
| `0x0000`..`0x00FF` | Identity block: `24AE` vendor id at 0, mouse product id at 4, firmware version at `0x10`, radio addresses. Offset `0x60` (96) is the radio protocol setting (0 = turbo, 2 = initial, from reference). |
| `0x0100`..`0x017F` | Second global block. The vendor app reads 4 bytes at `0x010C`. |
| `0x0600 + 0x400 * n` | Profile `n`, 1024 bytes, `n` = 0..7. |

### 3.1 Block checksum

Each block ends with a `u32` little-endian sum of all the bytes before it in the block:
at `0x00FC`, `0x017C`, and offset 1020 of every profile. Verified on all three.

The firmware maintains it. After a write the checksum is stale for 2 to 3 seconds, then
it changes by exactly the difference of the bytes written. A host can use that to
confirm the setting was saved.

### 3.2 Profile layout

Offsets are relative to the profile base. "Seen" is the value on the test mouse.

| Offset | Size | Field | Encoding | Seen |
|---|---|---|---|---|
| 0 | 4 x 16 | Button slots | Section 3.3 | |
| 640 | 1 | Polling rate | `08`=125, `04`=250, `02`=500, `01`=1000, `84`=2000, `82`=4000, `81`=8000 Hz | `81` |
| 641 | 1 | Key scan rate | 3=1000, 4=2000, 5=4000, 6=8000 Hz | 3 |
| 644 | 1 | Lift-off distance | 1-based index, 1..11. On PAW3950-class sensors index 1 is 0.7 mm and each step adds 0.1 mm (scale from reference). | 1 |
| 645 | 1 | Motion sync | 0 or 1 | 1 |
| 648 | 14 | DPI X per stage | 7 x `u16` LE | 400, 800, 1200, 1600, 3200, 6400, 30000 |
| 662 | 1 | Enabled stages minus 1 | 0..6 | 6 |
| 664 | 1 | Active stage | 0-based | 4 |
| 704 | 1 | Debounce on press | ms, 0..32 | 2 |
| 705 | 1 | Debounce on release | ms, 0..32 | 8 |
| 706 | 1 | Sleep timeout | minutes | 50 |
| 707 | 1 | Corrections | bit 0 angle snapping, bit 1 ripple control | 3 |
| 708 | 1 | Sensor angle | signed, -30..30 degrees | 0 |
| 709 | 1 | Glass mode | 0 or 1 | 0 |
| 712 | 14 | DPI Y per stage | 7 x `u16` LE | same as X |
| 728 | 1 | Radio power | 0 adaptive, 1 maximum | 0 |
| 729 | 1 | Low-battery light | 0 or 1 | 1 |
| 732 | 7 | Sensor mode per polling rate | One byte per rate in the order 125..8000 Hz. 0 office, 1 balanced, 2 firepower, 3 hyper core, 4 competitive, 5 frenzy | 0, 0, 1, 2, 3, 3, 3 |
| 1004 | 16 | Profile name | ASCII, zero terminated, `FF` padded | `CFG1` |
| 1020 | 4 | Checksum | Section 3.1 | `0x00037C47` |

Offsets and encodings are from the reference. The values in the perf block (640 to
645), the DPI lists, the active stage and the sleep timeout were checked against the
status report and against a write.

Which sensor modes the vendor software offers at each polling rate (from reference,
consistent with the vendor app's QML):

| Rate | Modes |
|---|---|
| 125, 250 Hz | office, balanced |
| 500 Hz | office, balanced, firepower |
| 1000 Hz | balanced, firepower, hyper core, competitive, frenzy |
| 2000 Hz | firepower, hyper core, competitive, frenzy |
| 4000, 8000 Hz | hyper core, competitive, frenzy |

Limits the vendor app's own UI applies: debounce 0..32 ms and even only above 16; sleep
2..120 minutes; sensor angle -30..30.

### 3.3 Button slots

Fifteen 4-byte slots at offsets 0, 4, 8 and so on (slot `k` at offset `4 * k`,
`k` = 0..14). The slot number is the "key" number in the vendor's device profile. On
the VT7 MAX the buttons are: 0 left, 1 middle, 2 right, 3 DPI up, 4 DPI down,
5 forward, 6 back, 9 wheel up, 10 wheel down, 13 bottom button. Slots 7, 8, 11, 12 and
14 belong to buttons this mouse does not have and are left alone.

A slot is changed with one ordinary 4-byte write. Verified on slot 13: the write was
acknowledged, read back, saved (the profile checksum moved by the byte difference) and
then restored. The encodings below are from the vendor's web configurator; the ones
marked "seen" are also what the mouse holds from the factory.

The first byte is the kind of function.

| Kind | Bytes | Meaning |
|---|---|---|
| Keyboard key | `00 00 KK 00` | `KK` is a USB keyboard usage (page 7) |
| Key with modifiers | `02 K1 MM K2` | `MM` is the HID modifier byte (bit 0 left Ctrl, 1 left Shift, 2 left Alt, 3 left Win, 4..7 the right-hand ones); `K1`, `K2` are usages, `K2` may be 0 |
| Mouse button | `03 00 MM 00` | mask: `01` left, `02` right, `04` middle, `08` back, `10` forward. Seen. |
| Media key | `04 00 HH LL` | consumer-control usage, high byte first (volume up is `04 00 00 E9`) |
| Macro | `05 00 II 00` | macro number `II`, 0..11 (section 6) |
| Disabled | `07 00 00 00` | Seen as `07 00 08 00` in slots 7 and 8 |
| DPI function | `08 00 NN 00` | 3 cycle up, 4 cycle down, 5 stage up, 6 stage down. 5 and 6 seen. |
| Special function | `09 00 NN 00` | 1 sniper, 2 fire |
| Device function | `0A 00 NN 00` | 0 polling-rate switch (seen, bottom button), 2 next profile, 3 next receiver |
| Vertical wheel | `0B FF DD FF` | on a wheel slot: `DD` 0 keeps the slot's own direction, 1 reverses it |
| Horizontal wheel | `0C FF DD FF` | same rule, for sideways scrolling |
| Up to three keys | `0D K1 K2 K3` | plain keys pressed together, no modifier byte |
| Default | `FF FF FF FF` | the firmware's own default. Seen in the wheel slots. |

The vendor's "restore default" writes the explicit default (for example `03 00 01 00`
for slot 0 and `0B FF 00 FF` for the wheel slots), never `FF FF FF FF`. Its interface
refuses to leave the mouse without any left click, puts wheel functions only on wheel
slots, and refuses a macro on a wheel slot. The firmware does not enforce any of this.

## 4. Status report

The mouse sends input report `0x07` about every 3 seconds on the `0xFF00:0x02`
collection. Bytes include the report id.

| Byte | Field | Seen |
|---|---|---|
| 0 | Report id | `07` |
| 1 | Low nibble: 0 receiver, 2 cable. High nibble: sensor class | `20` |
| 2 | Active DPI stage, 0-based | 4 |
| 3..4 | DPI X, `u16` LE | 3200 |
| 5..6 | DPI Y, `u16` LE | 3200 |
| 7 | Battery state. 1 while running on battery; 0 was also seen once. Public sources disagree on the values. | `01` |
| 8 | Battery percent | 59 |
| 9 | Backlight mode | 0 |
| 10 | Key scan rate index | 3 |
| 11 | Polling rate code | `81` |
| 12 | Active profile | 0 |
| 13..14 | Mouse product id, `u16` LE | `0x4616` |
| 15 | Button and wheel type | 0 |

Bytes 2 to 6, 8, 10, 11 and 13 to 14 agree with the memory contents. Verified.

## 5. Profiles

The mouse has 8 profiles, at `0x0600 + 0x400 * n`. All settings of section 3.2 and the
button slots exist once per profile. Macros (section 6) are shared by all profiles.

### 5.1 Which profile is active

One byte at `0x010C`. Byte 12 of the status report mirrors it.

To switch, write two bytes, both equal to the profile number:

```
out:   [link] A5 02 0C 01 00 00 nn nn
```

Verified: after `01 01` the next status report showed profile 1 with that profile's
DPI and polling rate, and `00 00` brought profile 0 back. The switch is immediate and
needs no other command. The second byte lands at `0x010D`; the vendor always writes it
equal to the first and its separate meaning is unknown. The block checksum at `0x017C`
follows 2 to 3 seconds later.

### 5.2 Names, and which profiles exist

Each profile has a 16-byte name at base + 1004, UTF-8, zero padded. The vendor treats a
profile as existing when the first name byte is neither `00` nor `FF`. On the test
mouse only profile 0 has a name (`CFG1`); profiles 1 to 7 read `00` then `FF` and hold
default settings.

Creating or renaming a profile is one 16-byte write of the name. Nothing is copied: a
new profile starts from whatever its block already holds. Verified.

### 5.3 Deleting a profile

A name write whose first byte is `00` is not an ordinary write. Verified, repeatedly:

- The firmware clears only the first name byte. The other 15 bytes sent are ignored and
  the old tail stays in memory.
- It resets settings of that profile. Seen: debounce became 4 and 16 ms, and the byte at
  offset 730 became `00`. Other fields were already at their defaults, so the full list
  of what is reset is not known.

Because of this, reading the name back after a delete does not return the bytes
written; only the first byte can be checked. Once the first byte is `00`, later name
writes are ordinary again.

The vendor's delete: if the profile is the active one, switch to profile 0 first;
write 16 zero bytes to the name; wait 500 ms; send a write of length 0 to the name
address; write a default to each button slot; then read the name until it is empty.
Its default table for slots 7, 8 and 14 does not match what this mouse holds from the
factory (`07 00 08 00`, `07 00 08 00`, `03 00 01 01`), so those three are better left
untouched.

## 6. Macros

Macros are stored on the mouse, 12 of them, outside the profile blocks.

| What | Address | Size |
|---|---|---|
| Body of macro `n` | `0x10000 + 0x1000 * n` | up to 4096 bytes |
| Name of macro `n` | `0xFD00 + 16 * n` | 16 bytes |

From the factory the bodies read `FF` and each name reads `0A` followed by fifteen
spaces. The vendor treats a name starting with `0A` or `00` as "no macro".

### 6.1 Body

```
offset 0..1   u16 LE   total length in bytes, counting these four header bytes
offset 2..3   u16 LE   how it plays: 1..65533 repeat that many times,
                       65534 toggle on each press, 65535 play while held
offset 4..    events
```

An event is three bytes: a `u16` LE holding `(wait_ms << 1) | pressed`, then a code.
`wait_ms` (0..32767) is the pause after the event. The code is a USB keyboard usage, or
`F0` left, `F1` right, `F2` middle, `F3` back, `F4` forward mouse button. Two longer
events exist: `F7` (6 bytes, a pointer movement with two signed 12-bit values) and `F8`
(10 bytes: button mask, x and y as signed 16-bit, vertical and horizontal wheel as
signed 8-bit; the vendor uses it only for wheel steps).

Example, "press A, wait 50 ms, release", played once: `0A 00 01 00 65 00 04 00 00 04`.

An empty macro is `04 00 01 00`. A length of 0 or above 4096 (the factory `FF FF`)
reads as "no macro".

### 6.2 Saving

The vendor's sequence, which was verified to store a macro that survives:

1. Write the body in chunks of at most 24 bytes, in ascending address order.
2. Send a write of length 0 to the body address plus 1. Wait 200 ms.
3. Write the 16 name bytes.
4. Send a write of length 0 to the name address plus 1. Wait 200 ms.

Deleting is the same sequence with the body `04 00 01 00` and a name of 16 zero bytes.
A button points at a macro with the slot value `05 00 II 00`.

Observations from the test mouse:

- Right after the save, the body reads back with zeros after the written bytes. Once
  the mouse has saved it, the unwritten bytes read as they were before.
- Reading during the seconds after a save does no harm, whether right away, repeatedly,
  or after a pause of 2.6 to 6 seconds.
- Once, on the very first save ever made to this mouse, a read 3.5 s after the save was
  refused (`00` followed by the command bytes), further writes were refused for about
  two seconds, and the macro was gone afterwards. It did not happen again in eleven
  more saves. A host should read the macro back after saving and save again if it is
  not there.

## 7. Pairing with the receiver

From the vendor's web configurator. Only the two read-only frames have been tried on
the test hardware (`A7` and the read of `0x20`, section 2.6).

Everything is sent to the receiver, without a link byte. Nothing is sent to the mouse.

| Step | Frame | Meaning |
|---|---|---|
| 1 | `A0 81` | receiver enters pairing mode |
| 2 | `A1 8F r0 r1 r2 r3` | the new radio address, four random bytes |
| 3 | `A7`, every 100 ms, up to 350 times | wait until the mode reads 0 again |
| 4 | `A3 A4 08 20 00 00 00` | read the receiver's stored address |
| - | `A1 84` | leave pairing mode. Sent when step 3 runs out while the mode is still 1. |

Pairing succeeded when the address read in step 4 equals the four bytes of step 2.

The user's part: with the cable unplugged, switch the mouse off and on, then hold
left, middle and right buttons together for about three seconds while step 3 runs.

The receiver may drop off USB and come back during pairing. The vendor waits up to
5 seconds for it to return with the same product id and carries on.

Not known: whether the old pairing is lost at step 2 or only when a mouse pairs, and
whether the receiver leaves pairing mode by itself. If the flow stops half way the
mouse still works on its cable, and pairing can be run again.

## 8. What rvt does with sections 3.3 to 7

This is how the program applies the facts above. Through the command line, these were
run on the test mouse and then undone: remapping the bottom button, the refusal to
remove the last left click, creating, switching to and deleting a profile, and saving,
binding, unbinding and deleting a macro. Pairing has not been run on hardware, only its
read-only status query. What a remapped button or a macro does when pressed was not
tested either. Where the text goes beyond a verified fact it says so.

- **Buttons.** Only the ten slots of 3.3 are written, with 4-byte writes through the
  ordinary write procedure. The wheel functions follow the vendor codec: slot 9 scrolls
  up and slot 10 down when the flag byte is 0, and the flag is 1 to get the other
  direction (`0B FF 00 FF` / `0B FF 01 FF`). The horizontal half (`0C`) is derived the
  same way and is not verified. "Restore default" writes the explicit defaults of 3.3.
- **Rules**, checked on the ten slots as they would be after the change: one slot stays
  `03 00 01 00`; `0B`/`0C` only on slots 9 and 10; slots 9 and 10 hold only `0B`/`0C` or
  `FF FF FF FF`; a macro slot points at a macro that has a name and a body of more than 4
  bytes.
- **Switching** writes `nn nn` at 0x010C, reads 0x010C back, takes the next status
  report (up to 4 s) as confirmation and waits for the checksum at 0x017C.
- **Deleting a profile** follows 5.3 without slots 7, 8 and 14. The button slots get the
  vendor's defaults, which for slots 9 and 10 are `FF FF FF FF` (what the mouse holds from
  the factory). Only the first name byte is read back. A backup of the profile is saved
  first, because the firmware resets its settings.
- **Creating a profile** writes the name first (the path 5.2 verified); `--copy-from` then
  copies the settings of that profile and its ten button slots with ordinary writes, after
  every rule has been checked on the result.
- **Macros** use the sequence of 6.2. After a save, 4 s later, rvt reads the body and the
  name back; if they differ or a read is refused it waits 2 s and saves again, three
  attempts in all. A deleted macro is checked by its body (`04 00 01 00`) and by the first
  name byte reading 00, as for profile names.
- **Pairing** is exactly section 7. Before it, rvt refuses unless exactly one receiver is
  attached, and it needs the work mode to read 0. A mode that reads 0 at the very first look
  is reported as a success only with a note, because it does not show that the mouse took
  part. Any failure prints the state reached and the command that recovers it (`rvt pair
  exit`, `rvt pair status`, or `rvt pair` again).
