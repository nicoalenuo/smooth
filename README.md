<p align="center"><img src="docs/images/banner.webp" width="100%" alt="The bar over three wallpapers: its glass takes their colours while the pill shows music, a message and the volume"></p>
<h1 align="center">Smooth</h1>
<p align="center">A shell for Windows 11: a floating bar of glass islands, and one pill that grows into whatever you need.</p>

![Dark theme: quick settings, home panel and Start above the bar](docs/images/dark.jpg)

Smooth takes the place of the taskbar, the Start menu and the quick settings. It is one native program
written in Rust, drawn by the compositor that Windows itself uses. No browser engine, no background service, no account.

> **State: 0.5, early.** It runs, and it is careful with your taskbar, but it is young, so expect
> rough edges.

## What it does

**The bar** has one island per thing: apps, date and weather, the system (processor, memory and disks), network, AI plan limits. Drag islands and apps to reorder them, or drag the islands in the list under *Settings → Bar*. Icons grow under the pointer, windows show live
previews that can be dragged to where the window should go, a program that wants you turns amber. It appears on every
screen, at the bottom or at the top, and always in the middle, whatever is on it. It can hide by itself, always or only
while a window reaches it: touch the edge of the screen and it comes out from under the pointer, spreading to both
sides.

Hover over a player on the bar to play, pause or skip tracks from its window preview. Smooth shows the controls the
player offers to Windows when it can match the app to a single media session.

**It answers to the touch.** Icons give way when pressed and hop when they open something, until its window is there. Buttons
light up from the point of the click, islands rise to meet the pointer. There are three speeds.

**The pill** has the middle of the screen and shows what matters now: the music, who uses the microphone or the camera, a timer, what is being copied or downloaded. The
next two wait in circles beside it, and with more than that the second one says how many, and lists them when it is clicked. Each opens where it is. The wheel over the pill goes from one to the next; over the clock it changes the volume. What has just happened, such as a
device that came or went or a file you put in the stash, takes the pill for a few seconds. What comes out of it or goes back in runs together with it like a drop: whatever opens there or has just happened takes the circles in, and they come out again when it is over. With nothing to tell the pill leaves.

**Beside the clock** is what there is for as long as there is any: a ring for each Bluetooth device that says how full its battery is, how many notifications wait on the PC and on the phone and how much is in the stash, all in one, and the USB drives, which you can eject from there. They can be moved and taken off the bar like its other widgets.

**The music** has a live sound wave and a button to pause it. A click opens every app that has something to play, each with its own buttons.

**The clock** opens the calendar of the month, with the notification-area icons and who uses the microphone or the camera.

**The notifications** beside it, or <kbd>Win</kbd>+<kbd>N</kbd>, open a panel with a tab for each of these:

- those of the PC and those of the phone, one row for each chat with its last three messages until you unfold it;
- stash: your last screenshots, and the files and texts you dropped on the pill, ready to be dragged out again into any program.

The phone is there for as long as it is connected, with its battery and a button that makes it ring. Drag the tabs to arrange them. The tiles of the quick settings move the same way.
Start shows what is pinned in the Start menu of Windows; with *Same pins as Windows* switched off it has pins of its own, which can be moved too.

**Notifications** appear one below the other under the bar, with their buttons and a field to answer. They come out of the pill and go back into it when their time is over, for which it takes in the circles beside it: it keeps them, and they can still be answered there if their program allows it. While the bar is hidden the pill comes out with them.

**A screenshot** flies into the pill and waits there for a few seconds. Drag it straight into a chat or a folder, or point at it for a
closer look and draw on it. If you do nothing, it goes away by itself, and is in the stash if you need it later.

**Start and search** open with the Windows key: apps, settings, files (from the index Windows already keeps), sums
and timers (`timer 10`). They also set the volume and the brightness (`volume 30`, `brightness 50`) and connect headphones by their name. The buttons above the results narrow them down to apps, files or settings. A right click on an app, or the three dots next to it, pins it, runs it as administrator, shows where
its file is, or uninstalls it.

**AI plan limits** of all your accounts are one small mark on the bar, a ring for each that empties as the plan is used,
quiet until little is left. A click shows how much of every limit is left, when it starts over, and whether it will last at
this pace. The numbers come from what other programs keep on your computer: [T3 Code](https://github.com/pingdotgg/t3code)
(every account you use in it) and Claude Code.

**Quick settings** hold Wi-Fi, Bluetooth, airplane mode, projecting and casting, a switch that mutes every microphone, timers, sound output and input, a volume for every app (the wheel over its icon on the bar changes it too),
brightness (external monitors too), power mode, and the icons other programs keep in the notification area.

![Light theme: weather, home panel and Start](docs/images/light.jpg)

Colours follow the wallpaper. It is dark or light, English or Spanish, as Windows is. There is keyboard control everywhere, names
and values for screen readers, and no movement when Windows is told to show no animations.

| Keys | |
|---|---|
| <kbd>Win</kbd> or <kbd>Ctrl</kbd>+<kbd>Esc</kbd> | Start and search |
| <kbd>Win</kbd>+<kbd>1</kbd>…<kbd>9</kbd> | that app on the bar; with <kbd>Shift</kbd> a new window |
| <kbd>Win</kbd>+<kbd>A</kbd> | quick settings |
| <kbd>Win</kbd>+<kbd>N</kbd> | notifications |
| <kbd>Win</kbd>+<kbd>Ctrl</kbd>+<kbd>V</kbd> | volume of each app, and where the sound goes |
| <kbd>Win</kbd>+<kbd>B</kbd> | focus the first notification-area icon in quick settings. Use the arrows to choose one and <kbd>Shift</kbd>+<kbd>F10</kbd> or the Menu key to open its menu |
| click on an app | open it, bring it forward or put it away; with several windows, small pictures of them to choose from |
| middle click on an app | new window |
| middle click on whatever has a cross, or <kbd>Delete</kbd> once the keyboard is on it | the same as its cross: notifications, the stash, timers, windows |
| wheel over a slider for the sound or the brightness | a little more or less |
| drag a window's preview | move the window there, also to another screen; <kbd>Esc</kbd> puts it back |
| right click | menu of what is under the pointer, or of the panel it is on: its settings in Windows and what can be done with it; <kbd>Shift</kbd>+right click on a notification-area icon to pin it, unpin it or end its program |

Each of these can be handed back to Windows in the settings.
If the bar is at the top, panels open below it. Turn the switch off to let the islands expand again.

To show the bar on the main monitor alone, turn off *Settings → Bar → On every screen*. With a bar on every screen, *Open apps* below it chooses
whether each shows all open apps or only those with a window on that screen.

A button that shows the desktop can be turned on in the list under *Settings → Bar*. It is a narrow button after the clock that
shows when it is pointed at, like that of Windows; another click brings the windows back.

To keep a notification-area icon on the bar, use *Settings → Bar → In the background*. Pinned icons appear together while their apps are running.
Drag the group to move it. When space runs out, select the count to see the rest in the panel of the clock.
Turn on *Settings → Bar → In the background → All of them on the bar* to have them all there, new ones too. They then leave the panel of the clock.

## Your taskbar always comes back

Replacing a part of the system is only acceptable if it can never leave you without one.

- What the taskbar was like is written down **before** it is hidden.
- A second, tiny process waits for the first. When Smooth quits, crashes or is killed, even together with its process tree, that one
  puts the taskbar back. After a crash it also starts Smooth again, unless it had been running for less than a minute.
- No system file is touched, nothing is injected into other programs, no administrator rights are needed.
- If all else fails: `smooth --restore`.

## Getting it

Download `smooth.exe` from the [latest release](https://github.com/fursonek/smooth/releases/latest). It is one file:

```
smooth.exe              the real thing
smooth.exe --install    copies it to your programs, with a shortcut
```

The file is not signed, so Windows may warn about it the first time. To build it yourself, get [Rust](https://rustup.rs) and the
Visual Studio C++ build tools, and run `cargo build --release`; the program is then in `target\release`.

`--quit` ends it, and `--uninstall` (or *Installed apps* in Windows) removes it. Settings and the rest live in
`%LOCALAPPDATA%\Smooth`; `config.toml` can be edited by hand.

Needs Windows 11 on x64. So far it has run on one build of Windows, 26300.

## What it costs

Release build, Ryzen 7 9800X3D, Radeon RX 7900 XTX, Windows 11 build 26300, December 2026:

| | |
|---|---|
| Program file | 3.6 MB, nothing beside it |
| From starting it to seeing the bar | 120–150 ms |
| Private memory, one 1080p screen | 25 MB; 36 MB after Start has shown its apps |
| Private memory, three screens | 37 MB |
| Processor while nothing is touched | 0.4–0.9 % of one core (of sixteen), with processor, memory and disk on the bar |
| The guard process | under 1 MB |

The interface sleeps between events, and the compositor moves things at the refresh rate of each screen without it. Processor
time at rest comes from reading the load for the islands every two seconds, and from the sound wave while music plays.

## Privacy

There is no telemetry and no account. Smooth talks to the network only once you switch it on:

| | |
|---|---|
| Weather | what you type to find your town, then its coordinates, to [Open-Meteo](https://open-meteo.com) |

Screenshots wait in a folder on your computer and nothing
else, unless you switch that off under *Notifications*. What you copy is not kept. AI plan limits come from files T3 Code keeps on your computer and from the
status line of Claude Code, which you can connect in the settings; Smooth never signs in anywhere for them. The pictures of
people in notifications come from the list of notifications Windows keeps.

## Showing what a script does

Any program can put something that takes a while on the bar, next to copies and downloads:

```
smooth --activity "Backup"                       it goes on, nobody knows for how long
smooth --activity "Backup" 40                    this many per cent
smooth --activity "Backup" asks                  it needs you
smooth --activity "Backup" done "3 files"        the pill says so (or: failed)
smooth --activity "Backup" end                   gone without a word
```

What has the same name is one activity. A click on it leads to the window it was started from. *Settings → AI limits → Claude Code → Connect* uses the same for every session of Claude Code on this computer: it shows which are at work,
and says when one needs you or is done. Of what Claude Code hands over, only the name of the folder is shown, and nothing is kept.

## Downloads

When a browser has finished a download, the pill shows the file for a few seconds: click it to open it, or drag it from there into a chat or a folder. This works for what goes to the *Downloads* folder of Windows. Copies in Explorer,
and programs that show their progress on their taskbar button, say when they are done too, or that they have failed.

The game Steam is downloading is on the bar next to copies, and the pill says when it is done. How far it is Steam tells nobody. Shaders and what comes from the Workshop are not shown.

## Known limits

- Virtual desktops, Alt+Tab and Win+Tab stay with Windows.
- Casting has no public interface, so that tile opens the page Windows has for it.
- While a program that runs as administrator is in front, Windows keeps its keys from normal programs, so the Windows key
  behaves as usual there.
- Some parts have only been tested with made-up data, because the computer they were written on does not have the hardware:
  battery, laptop brightness, joining a Wi-Fi network.
- Not tried at all: touch screens, input method editors, games in exclusive full screen, ARM64.

## The code

| | |
|---|---|
| [`crates/motion`](crates/motion) | springs that can be interrupted at any moment |
| [`crates/shapes`](crates/shapes) | colours, palettes from a wallpaper, rectangles |
| [`crates/compose`](crates/compose) | glass, shadows, text and springs on the Windows compositor |
| [`crates/core`](crates/core) | everything decided without asking Windows; fully unit-tested |
| [`crates/platform`](crates/platform) | windows, sound, media, notifications, network, taskbar |
| [`crates/shell`](crates/shell) | the program |

[docs/DESIGN.md](docs/DESIGN.md) explains how it works and why. [CONTRIBUTING.md](CONTRIBUTING.md) says how to change it.
The film and the banner above are code too: see [`film`](film).

## Licence

The program is free software under the [GNU GPL, version 3](LICENSE). `motion`, `shapes` and `compose` can be used in anything, under
MIT or Apache 2.0. Weather data by [Open-Meteo](https://open-meteo.com), CC BY 4.0.

Smooth is an independent project, not affiliated with or endorsed by Microsoft. Windows is a trademark of Microsoft.
