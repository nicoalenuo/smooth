# How Smooth works

This is the map: what the parts are, which rules hold them together, and the reasons that cannot be read from the code.

## Rules

1. **The taskbar can always be brought back.** Everything that touches it is written so that the program may die on the next line.
2. **Nothing runs when nothing happens.** The program sleeps in `GetMessageW`. There are no frames, no polling for things that can
   announce themselves, and what must be polled (processor load, for example) is polled only while it is on screen.
3. **What moves is moved by the compositor.** The program says where things should end up; Windows' own compositor gets them
   there, on its own thread and at the refresh rate of each screen. A busy program does not make a movement stutter.
4. **What can be decided without Windows is decided in `core`** and has tests.
5. **No guest code in other programs.** No injection, no hooks inside other processes, no changed system files.

## Crates

```
motion   springs; no dependencies            ┐
shapes   colours, palettes, rectangles       ├ MIT or Apache-2.0, usable on their own
compose  glass, text, small moving parts     ┘
core     settings, dates, search, parsers, which button belongs to which window
platform windows, keys, sound, media, network, notifications, taskbar, tray
shell    state, views, input, and the loop that ties them together
```

`compose` knows nothing about the shell, `platform` draws nothing, and `core` has no Windows in it.

## One screen

Each monitor has a pair of windows covering all of it:

- the **showing** window has no redirection bitmap, holds the tree of visuals and lets every click through;
- the **input** window is invisible and has a region cut to the islands and panels, so clicks elsewhere reach whatever is below.

One pair per screen, however many islands there are, is what makes a pill able to grow into a panel without any window being
resized. With *Floating panels* enabled, the same pair draws the panel separately and leaves the islands in place.
Neither window ever takes part in Alt+Tab, Win+Tab or “show desktop”.

Above the painted content come live window pictures from the window manager (`compose/thumbs.rs`).

## Glass

A `Glass` is a backdrop, a tint, a rim, a shadow and content. All of them are tied by expressions to **five numbers in one property
set**: x, y, width, height, corner radius. The springs run on those numbers. The parts cannot drift apart while the shape
changes, because none of them has a size of its own.

Three backdrops: *live* (blurred windows behind, from the host backdrop brush), *wallpaper* (a blurred picture painted once, the
cheapest that still looks like glass) and *solid* (also used when Windows is told to show no transparency).

The live backdrop shows what is behind the *window*, never the glass below in the same window. So a menu, which opens over panels, has a second
blur between backdrop and tint that takes care of those (`Glass::over`).

## Movement

`motion` describes springs by angular frequency and damping, and keeps an exact model of each one that runs. When a movement is
interrupted, the model supplies the position and the velocity at that moment and the next spring starts from there. This avoids asking
the compositor, whose answer would be a frame old.

Measured, because the documentation says otherwise: what the Windows spring animation calls `Period` is `1/ω`, not the time of one
oscillation.

These move on layers of their own, so that they never have to know about each other:

- An island sits in a *carrier* (`compose/play.rs`) that takes it over the edge of the screen and back. All islands set out from the pointer: the delay grows
  with the distance to it, and what is close starts smaller and is damped less, so it swings further. That is why the bar looks fullest where the
  pointer is. A carrier that is called back halfway turns around where it is. Leaving is the same way back: the furthest go first, without the swing,
  and fade only once they have moved. Until they are out of sight they keep what they showed; what changed meanwhile is painted afterwards.
- An app icon is two visuals. The outer one glides along the bar and grows under the pointer, by an expression; the inner one is squashed by a click
  and hops.
- Whatever goes into another piece or comes out of it does so in `compose/join.rs`, and there it always takes two. The guest turns into a drop:
  its near end is inside first, its sides draw in, and its far end hangs out until it is drawn up. The host puts out a round lip for it just
  where the two will meet, before it is there, while the rest of that side stays; it swells a little all around as it takes it in, and settles.
  The lip is one more shape of the host in the goo, and the swelling is four more numbers of its glass, one for each side, so neither gets in the way
  of a change of size. Notifications, circles, screenshots and dropped files all use it. When the pill grows over its circles anyway, as it does for
  any notice, they go to meet it. Under the pointer the pill is a little out of its place, and all of them take part in that. It is also lit,
  and that light fades towards the junction. The blur that makes the neck, and the line around both, are in `compose/goo.rs`.
- The highlight of a button is squeezed, and a round light clipped to the button spreads from the click. It is thrown away afterwards.

To put a moving value somewhere *at once*, start an animation of a millisecond (`glass::put`). Stopping the old one and setting the value looks right
and is wrong now and then: the compositor skips a value it believes to be there already, and does not know where an animation has left it.
For the same reason a spring from a value to the same value is not started at all.

If Windows is set to show no animations, values jump and only short fades remain.

## Painting

A view is a function `fn(&mut Ui)`. It draws itself and, in the same pass, records what it is made of: clickable spots with their action and
accessible name, and things that must move (progress, wave, caret, running text). The record is then used for hit
testing, keyboard focus, hover frames and screen readers. There is no tree of widgets that could disagree with the picture.

A spot can also carry a `Tile`: pressed and pulled, it takes the place of another tile of its kind (`App::drag_tile`). The order lives in the settings, so
all that moves is a list there; the page is painted again and the frame around the tile follows.

Everything that changes has a topic (a bit). A message sets bits, and a surface repaints if it cares about one of them. Long lists are
painted in strips, only near what is visible.

Direct2D draws into composition surfaces. The device is WARP, Windows' software rasteriser: the pictures are small and
rarely change, and on the computer this was written on the driver of a hardware device alone took the program from 31 to 110 MB. The blur, the springs and the blending are done by
the compositor on the graphics card either way. The device can be lost at any time, so everything on it can be rebuilt.

Icons are taken straight from the files they are in. The usual way, `IShellItemImageFactory`, leaves every icon it has touched in a list of the shell's, at
256×256 and for as long as the process lives, which made 48 MB for some 230 apps.

## The loop

```
wait → window procedures write events into a queue → events and messages from
threads change the state and set topics → repaint what cares → publish names
for screen readers → wait
```

A window procedure only writes down what happened. Nothing re-enters the program halfway through a change, which is what makes one
mutable `App` possible without locks.

Four things learned the hard way:

- wait in `GetMessageW` with a timer, not in `MsgWaitForMultipleObjects`: the compositor sends out changes from inside `GetMessageW`;
- `GetMessageW` handles *sent* messages without returning, so an event written down there is followed by a posted one;
- the dispatcher queue controller must live as long as its thread;
- do not touch the compositor in a tick that changes nothing, because every touch makes it draw a frame.

Slow work (files, network, icons, sound, media) lives on other threads and answers with messages.

## Keys

The low-level keyboard hook has a thread to itself and only runs a small state machine (`platform/keys.rs`, tested key by key). If the hook did
not return within the time Windows allows, it would be removed without notice, so nothing else may happen there. The machine also compares
its idea of the held keys with the real one, since key releases disappear behind the lock screen and administrator prompts. And a release always
goes where its press went: if Windows saw Ctrl go down and not come up, it would stay down for every program.

Windows opens its own Start when Win is let go and it saw no other key meanwhile, so a key without a meaning is slipped in. Some games have Windows
refuse such keys, even while they are minimised. That is tried out at the press of Win, and if it is so, Windows does not get to see Win at all: Smooth
then does what the common shortcuts of Windows do.

## Handing on the keyboard

Start needs the keyboard, so its window is the one in front when something is launched from it. Windows lets a program we start take over from there,
but takes that right back at the next key, and the release of Enter is one. A browser that is running already never had it. The new window would then
lie on top without the keyboard. So whoever starts something says so (`App::expect`), and the first window that is new, or that flashes because it may
not come forward, is brought to the front by us. If the keyboard has moved on in the meantime, nothing happens. If no window comes, the keyboard
goes back to where it was before Start.

## What waits in the pill

`core/stash.rs` keeps the list, `shell/clips.rs` does everything with it. Screenshots are saved the way they were taken, each in a folder
of its own, so that the file can have a name that says something wherever it is dragged to. The folder is named after the
picture, so the same one is never there twice. There is room for 60 pictures and 150 other things; what is kept for good does not count.
Whatever is dragged out and let go of where nobody takes it returns to the piece it came from.

Programs hand screenshots over on the clipboard. When it changes, Smooth asks which program did it, and goes on only if that one takes
screenshots, or right after the keys for one. Texts and files are not opened even then. The picture flies from
the pointer to its place in the pill. While the editor of the Snipping Tool is in front, each stroke copies the picture again;
only the last version is worth keeping, so it replaces the one before.

Windows runs a drag in a loop of its own until the button is let go. That loop has a thread for itself (`shell/take.rs`), which borrows the state of the
mouse from ours, or the bar would stand still for as long. Only copying is offered, so no program can take the file out of the list.
The picture on the pointer is ours: Windows draws one only over programs that ask for it, and none on the way there. It leans back from the way it
goes, and a screenshot that nobody took flies back into the pill.

## Taskbar

1. `hide` writes the current state of the taskbar to `taskbar.txt`, then sets it to hide itself and hides its windows. While the file
   exists there is something to put back.
2. The guard process waits for the main one to end, for whatever reason, and puts it back. It is started by an intermediate process that ends at once,
   so it does not belong to the process tree of the main one and “End process tree” does not reach it.
   If Explorer is down at that moment, the guard keeps trying for ten minutes.
3. If both die, the next start (or `smooth --restore`) finds the file.
4. If Explorer restarts, it broadcasts `TaskbarCreated`. The new taskbar is hidden again, and so is one that starts after Smooth.

Whoever asks Explorer for something waits for its answer. That is what the thread `taskbar` is for: the interface only ever leaves a
request there and goes on, even if Explorer never answers. On the way out it waits two seconds, and leaves the rest to the guard.

The bar reserves its strip as an ordinary app bar, so maximised windows end above it. A bar that hides by itself reserves nothing.
A second copy of the program (`--strip`, gone at once) says where the strip is: Windows hands the rectangle over in shared memory, but only
between two processes, and the first `Shell_TrayWnd` it finds is our own.

## Hiding

What a screen shows of the bar is one of four things (`Side` in `shell/overlay.rs`): all of it, only the pill, only a panel in the middle
of the screen, or nothing. A pure function decides, from whether the bar is unwanted there (a full-screen window, the setting, a window that
reaches it), whether the pointer called it back, whether something of it is open, and whether the pill has something to say.

- The islands are one row in the middle of the screen. A pill that comes out alone takes the middle itself, and slides to its place in the row
  if the rest of the bar follows.
- What has just changed on the computer (`shell/hints.rs`) is said by the pill like the volume: another output, the microphone muted, a
  Bluetooth device or a drive, the internet, the next song, Caps Lock. Windows reports all of it; nothing is asked for in a loop. A device
  that runs low is a notification instead.
- Over something full screen, a game or a video, the pill says all of that too. Notifications do what those of Windows do:
  it turns do not disturb on for that by itself, if the user lets it, and then they wait in the list.
- A pill that has nothing to say is not in the row at all. It turns into the stash for what is dragged close to the middle. The place that
  feels it (`Overlay::catcher`) always has the same size, whatever is there: the pill must not lose it by getting narrower.
- With nothing to show, the window is hidden too, so the system can hand the screen to a video or a game directly.
- The input window keeps a thread of two pixels along the edge. 30 ms after it is touched the bar comes out
  from there. It leaves once the pointer is at nothing of it any more. What closes or
  gets smaller under the pointer still counts for two and a half seconds (`App::stand`), so there is time to go on to something else.
- What is full screen has the edge to itself, without the thread. A video has buttons down there, and in many games the pointer wanders about
  unseen while the mouse turns the view.
- The space between an island and the edge belongs to the island. The pointer that called the bar is right there, so it already points at something,
  and the edge is easy to hit.
- To notice windows that come close, Smooth listens to the end of every move, and to changes of place only from the thread of the window in
  front: listened to globally, they are reported for everything that moves, the pointer included. A look every two seconds catches the rest.

## Moving windows

A preview dragged out of the bar becomes a card of its own (`Overlay::haul`). It follows the pointer without a spring, on every
screen it touches, so between two screens each shows its part. The outline is where the window will go; no outline means that
letting go changes nothing: over the bar, over the place the preview came from, or on the same screen for a maximised window.

`wins::landing` works that out from the window as it is now, and `wins::move_to` does it. An ordinary window keeps its size,
corrected for the scale of the other screen, and its invisible edges do not count. A maximised one has to be restored first:
Windows keeps it on its screen otherwise. Everything is posted, never sent, so a program that hangs cannot take the bar with it.

The live picture is moved, not registered again, or it would blink with every step of the mouse.

## Notification-area icons

Programs send their icons to the window of class `Shell_TrayWnd`. Smooth has one of the same name in front of Explorer's, reads each request, and
passes it on unchanged, so Explorer stays up to date and takes over without a gap when Smooth ends. The layout of those requests is
not documented by Microsoft; the notes of the [ManagedShell](https://github.com/cairoshell/ManagedShell) project (Apache-2.0) were the source.
The parser accepts any bytes without panicking.

Programs also ask where their icon is, to open something next to it. For the icon clicked last Smooth answers with the place it has here; everything
else is left to Explorer.

When it starts, Smooth asks all programs to send their icons again. NVIDIA's cannot hear that. If Explorer has it and Smooth does not, in the
first minute it is put together from the picture in `HKCU\Control Panel\NotifyIconSettings` and the message its window is known to expect.

## Limits and faces

Plan limits are read, never asked for. `core/usage.rs` turns each source into the same accounts: the files T3 Code refreshes in
`~/.t3/caches` (only the limits; the rest of those files is left alone) and what Claude Code hands to its status
line. The same account from two sources is one account, with the newer numbers. An
account T3 Code has not refreshed for a day longer than the others is a leftover and is not shown. Numbers, bars and rings say what is left, unless the settings ask for what is used.

What takes a while comes from four places and is one list (`State::works`): the progress programs show on their taskbar buttons, the
windows in which Explorer copies, what Steam downloads, and what programs tell with `smooth --activity`. That last one hands a few words to the running copy in a `WM_COPYDATA` and
ends; without a running copy nothing happens. The window it belongs to is found through the programs that started it. An activity ends when it says
so, and what Claude Code told also when that process is gone, which is looked at once a minute while there is something to look at. The hooks of
Claude Code are asynchronous, so it never waits for them.

Steam has no interface for its downloads. `smooth_platform::downloads` reads its log, which says when one begins and ends. It is looked at every few seconds while
something is being downloaded, twice a minute while Steam is open, and not at all while it is closed: then the folders it writes to wake us up.

The end of a copy or the like is told as well. Neither Explorer nor other programs say whether it was called off, but then they stop somewhere on the way, while what is
done gets to the end first (`Progress::done`). A browser gives a file its real name when it has all of it, so the *Downloads* folder tells of downloads, with the name.

Notifications of the phone come over Bluetooth from an app there, [smooth-phone](https://github.com/nicoalenuo/smooth-phone).
The phone waits and the PC calls, as waiting costs no battery. `smooth_core::phone` keeps both lists the same, also after
a while apart. A call is one of them, with a number of its own (`CALL`), that stays until the phone says that it is over.
While the phone is there, its notifications have a tab of their own, beside those of the PC. None is in both.

A drive counts as one that can be unplugged by the way it is connected (`smooth_platform::drives`), as large ones say of themselves that they are built in. Ejecting it is
asked of the device on the port, which needs no rights.

Whatever joins the pill is told there once (`smooth_core::arrivals`): one after the other, never over something else that is being told, and not what was there at the
start. Players are not among them: a song is told when it begins, and pages play videos all the time. Windows that show progress, the microphone and the camera come and go by themselves, so they have to stay for a second, and be gone for ten before they are told again.

Windows gives other programs the words of a notification but not its picture. That is in the original text, which Windows keeps in
`wpndatabase.db`; it is opened read-only, with the SQLite that comes with Windows, and only when there is a new notification. If that ever stops working, the icon of the app
is shown instead.

The same text can say where a click leads. An address that anybody can open is opened; what only the sender understands is not guessed at, and the app
comes forward instead. A message never puts a window away, as a click on the icon does.

## Uninstalling

Windows has a list of apps and a list of uninstallers, and nothing that ties one to the other. `core/removal.rs` does, by the name without its
version, the program the entry shows as its icon, and the folder. A folder that holds several entries proves nothing, and two entries that fit equally
well are none. Then, and for everything without an entry, the menu leads to *Installed apps* in the settings of Windows.

Packages are removed by Windows directly, and the rest by their own uninstaller. Quite a few of those ask nothing, so Smooth does, and
names what the entry says: “Git”, not the “Git Bash” that was clicked. As uninstallers copy themselves elsewhere and end at once, the end of the
process means nothing. An app counts as gone when its entry is, and only then do its pins go.

## Files

In `%LOCALAPPDATA%\Smooth`:

| | |
|---|---|
| `config.toml` | settings; a wrong value falls back alone, an unreadable file is kept as `config.broken.toml` |
| `stash.json` | your data |
| `stash` | the screenshots |
| `taskbar.txt` | there only while the taskbar is hidden |
| `claude.json` | the last plan limits Claude Code reported |
| `crash.txt` | the last panic, if there was one; it is not sent anywhere |

Every file is written next to the old one and then swapped in, so a power cut leaves either the old or the new version.

## Trying things

- `smooth --render <view> out.png [light] [es] [scale=1.5] [wall=picture.jpg]` paints one view with made-up data and no window: `bar`, `home`,
  `notes`, `music`, `start`, `search`, `shot`, `quick`, `wifi`, `sound`, `weather`, `settings-look`, `widget-ai`, `pill-timer`…
- `smooth --render all <folder>` paints every view, and `smooth --render changes <old> <new> <out>` names those that differ between two such folders and puts them side by side. GitHub does both after every push.
- `smooth --render layers <folder> <view>…` takes views apart: the content without the glass, icons on their own, and `layers.json` with where it all goes.
  Views can have a value there, such as `pill-volume:0.4` or `search:timer 10`. Pictures and the film are put together from these.
- `cargo run -p smooth-platform --example probe -- <part>` prints what the platform layer sees.

## Left out on purpose

- An assistant to chat with: not before 1.0. It needs keys, a renderer for answers, and a good reason to be in a shell.
- Replacing Win+Tab and virtual desktops: Windows has no public interface for them.
