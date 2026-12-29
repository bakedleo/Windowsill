# Windowsill

Your home's devices beside the Windows clock, and your PC in Home Assistant.

Windowsill is a small Windows tray app and an integration for Home Assistant that belong together.
In Home Assistant you choose which rooms, and which devices in them, a PC may see. From those you put
the ones you use on a popup beside the clock, and arrange them as you like, on as many pages as you want.

<p>
  <img src="docs/popup.png" alt="The popup with tiles for lights, music, a thermostat and more" width="300">
  <img src="docs/cards.png" alt="A page with the cards for this PC: picture, sound and power" width="300">
</p>

- **Popup beside the clock**: lights, fans, blinds, thermostats, locks, speakers, cameras, sensors, scenes and more.
- **Your PC in Home Assistant**: lock, sleep, restart or shut it down, wake it, change its volume, sound devices and picture.
- **Notifications** from Home Assistant, with pictures, buttons and replies.
- **Assistant**: talk or type to the one you have in Home Assistant, also with "Okay Nabu".
- **Automations on the PC**, as a list or with cables in the Patch Bay.
- **Private**: it talks only to your Home Assistant and, for updates, to GitHub. No account, no cloud, no telemetry.

**Contents:** [Install](#install) · [The popup](#the-popup) · [Cameras](#cameras) · [Automations on the PC](#automations-on-the-pc) · [Assistant](#assistant) · [Notifications](#notifications) · [The PC in Home Assistant](#the-pc-in-home-assistant) · [Security and privacy](#security-and-privacy) · [Build](#build)

## Install

<a href="https://slint.dev"><picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/MadeWithSlint-logo-dark.svg">
  <img src="docs/MadeWithSlint-logo-light.svg" alt="Made with Slint" height="60">
</picture></a>

1. **Home Assistant** (2026.12 or later), with [HACS](https://hacs.xyz): open HACS, choose *Custom repositories* in the
   menu at the top right, add `https://github.com/bakedleo/Windowsill` with the type *Integration*, and download
   Windowsill. Without HACS: unpack `windowsill-ha.zip` from a
   [release](https://github.com/bakedleo/Windowsill/releases) into `config/custom_components/windowsill`.
   Restart Home Assistant, then add *Windowsill* under *Settings > Devices & services*.
2. **The PC** (Windows 10 1809 or later, 64-bit): run `windowsill-setup-x64.exe` from the same release.
   It installs for your Windows account and needs no administrator. Windows may warn that it does not know the publisher:
   choose *More info*, then *Run anyway*.
3. On the Windowsill page in Home Assistant, choose **Add PC**. Enter the code it shows in the app.
4. Choose **Share a room**: an area, the devices to share from it, and which PCs get it.

To look around first, start `Windowsill.exe --demo`: it shows a made-up home, connects to nothing, and leaves your
settings and this PC alone.

## The popup

- A click on a tile turns the device on or off, opens or closes it, or plays and pauses. On a tile with a slider,
  click its icon for that, or its name if the icon is hidden.
- A click on a slider sets the level at that spot, and a fan goes to its nearest speed. Dragging moves it from where
  it is.
- A right-click opens a small list with everything else, such as colors, presets, modes and speakers.
- The scroll wheel turns the pages, and the name at the top lists them.
- Before a click unlocks a door, opens a garage door or gate, or shuts the PC down, the popup asks.
- Drag the popup by its top to put it anywhere: it stays there, above other windows, until you close it, also
  after a restart. Left beside the clock, it closes when you click somewhere else.

A large sensor shows the graph of its last day, large weather the days to come, and a large list of scenes a button for
each.

What a speaker plays shows with its cover, from a small tile up to one with buttons for play and the next song. Its
speaker button lists the volumes and the speakers that can play along. A tile of a weather service shows the
temperature and the sky, and a click on it the next hours and days. A tile of a camera shows a recent picture. Click it
for live video in a window of its own, and click it again to close that. The video runs only while you look at it.

A click on the tile of a sensor opens a graph of the last 24 hours, from the history that Home
Assistant keeps. Point at it to see the number at that time.

It does lights, fans, switches, thermostats, humidifiers, media players, covers, valves, locks, vacuums,
scenes, scripts, buttons, lists, numbers, on/off helpers and sensors. Fifteen icons, each with a color
scheme of its own, are under *Settings > Appearance*. A thermostat has one set temperature between − and +, with
Cool, Heat and Off below it.

### Design it

<p><img src="docs/designer.png" alt="Settings, Popup: the devices on the left, the popup in the middle, the chosen tile on the right" width="700"></p>

You design the popup under *Settings > Popup*: drag a device to any spot, drag it off to remove it. Pages can have
names, tiles a name, an icon and a size of your choice, and the grid as many columns and rows as fit the screen. The
name or the icon of a tile can be hidden. *Size* makes the whole popup smaller or larger, for this PC. *Tidy Up* closes
the gaps, and *Add Page* makes a page of a whole room.

A keyboard shortcut of your choice can open the popup. A text box for the assistant can be at its top or bottom: type
into it as soon as the popup is open, and Enter opens the chat with the answer.

*Settings > This PC > Settings File* saves the popup, buttons and the rest to a file, as a backup or for another PC
of the same home. The connection is not in it, nor what Home Assistant may see and do on the PC.

### Styles

Tiles come in eighteen styles: Classic, Fill, Big Number, Rail, Split, Ambient, Ruler, Keys, Cells, Display, Line,
Side Keys, Rider, Switch, Fader, Dots, Ticket and Metro. *Style* under *Popup* is the one all tiles have, and *Style* of a
single tile or card gives it one of its own. The popup's window and the text box for the assistant follow the style
under *Popup*.

<p><img src="docs/styles.png" alt="The same tiles in all eighteen styles" width="900"></p>

### Pages with cards

A page can show cards in place of tiles: choose *Cards* under *This Page*. What is off waits in your hand at the
bottom, what is on lies on the table, and the higher a card lies, the brighter, louder or further open it is. Drag a
card or click it. A fan with a few speeds goes from L to H at the right edge. *Save as Card* keeps the whole table as
one new card, and playing that card brings it all back. Each page of cards can have its own colors for the table, the
hand, the cards and the icons, under *Colors*.

<p><img src="docs/hand.png" alt="A page of cards: lights, blinds and the volume on the table, the rest in the hand" width="600"></p>

### Cards for the PC

The PC itself has three cards. *Picture* has the presets, brightness, contrast, gamma and vibrance of one monitor or
of all together, from NVIDIA or from Windows. *Sound* has the volume, the output and the microphone. *Power* has lock,
screens off, sleep, restart and the rest. Choose what each card shows, or add a single slider, list or button as a
tile of its own.

### Your own buttons

A button of your own runs several commands, one after the other. *New Button* under the list of devices makes
one: each step is a device and what it should do, or a wait of some seconds. Everything shared with the PC
can be used, and the PC's own controls. While it runs, the tile shows how far it is;
right-click it to see each step, or to stop it. If a step fails you are told which one, and the others still run,
unless you choose that it stops there. A button that unlocks or opens something asks first.

## Cameras

The window of a camera stacks up with the notifications, and with the windows of
[Porchlight](https://github.com/bakedleo/Porchlight), which shows UniFi Protect cameras. Drag it
anywhere to take it out of the stack, and next to the stack, or with *Back to Stack*, to put it back. Drag an edge to
resize it, scroll to zoom in and drag to look around, double-click for full screen, right-click for everything else. Its
buttons show while the mouse moves over it. Keys, after a click on it: S snapshot, F full screen, T always on top,
M sound, Up / Down volume, + / - / 0 zoom, Esc, Ctrl+W close. Snapshots go to *Pictures\Windowsill* and to the clipboard.
A window opens without sound, and the volume is remembered for each camera. Up to three cameras can be live at once; a
fourth takes the place of the oldest.

When somebody rings, a small window can show live video of the door, with a button for the light there. Choose the doorbell
and the camera under *Settings > Notifications*. On a PC that has Porchlight, which does the same, it is off unless you
turn it on.

## Automations on the PC

*Settings > Automations* is for what the PC should do by itself. An automation has triggers, such as a program that
starts, a sound device that is plugged in, a time or a home device that changes; conditions, if you want any; and
actions, one after another or at the same time, such as another picture on a monitor, another sound output or a light.
If / Then / Else, Choose, Repeat and the waits are actions too. *Remember* keeps how something is now, and *Put Back*
brings that back later. The app does this itself: only what has to do with home devices needs Home Assistant. Doors
are never unlocked or opened without a click of yours, and no action starts a program.

<p><img src="docs/automation.png" alt="An automation: triggers, conditions and actions as cards that can be moved" width="700"></p>

### Patch Bay

<p><img src="docs/patch-bay.png" alt="The Patch Bay: triggers on the left, actions on the right, a cable for each automation" width="700"></p>

*Patch Bay* at the top right shows the same automations as cables, from what starts them to what they do. *Add When*
and *Add Then* put a card on the board; pull a cable from the socket of one to another to make an automation, or let
go in the empty to choose what goes there. Pull a plug out to move or unplug it. The boxes at the top go onto a cable:
a wait, or a condition, with a check mark while it is true. While a wait goes on, its box counts down. A cable to
several actions has a splitter: a box before it counts for all of them, and one behind it only for the action it is on
the way to. Drag the splitter to where you want it, and also the *OR*, *AND* or *NOR* where triggers meet. The actions
of a cable go at the same time, so a wait on one does not hold up the others. A condition let go on a wait belongs to
that: it waits only if this is true. A wait can stop once its trigger is over, and one that ends while the PC sleeps
goes no further. The play button on a card tries it out, and a spark shows how far the cable was followed.

An automation that starts more than 20 times in a minute, because two of them start each other, is turned off, and
Windowsill says so.

Click a card, a cable or a box on one, and its settings open beside it. A card can have a name of your own there. Each
one you add is a card by itself, and can be dragged up or down to where you want it, so there can be two of the same
kind, such as two pictures for the same monitor.

A second cable from the same When joins the first one with a splitter. Point at a card, and all that does not belong to it
fades; point at a cable to see when it last ran. A red "!" means that something is missing, such as a device that is no
longer shared. The right mouse button offers *Try It*, *Turn Off*, *Duplicate* and *Delete*. Ctrl+Z takes back any change and
Ctrl+Y does it again. Ctrl and the wheel make the board smaller, and Ctrl+0 brings it back.

Two cables that end at the same automation are joined by *OR*, *AND* or *NOR*: click it to change it. *AND* starts when all
of them are true at once, and *NOR* when none of them is any more. A trigger that is only a moment, such as a time, can be
one of an *AND*: it starts then if the others are true. *What Just Happened* lists what ran, and which condition stopped the
ones that did nothing. This list stays on the PC. New automations from the board are in the group *Patch Bay*.

## Assistant

The speech bubble at the top of the popup opens Home Assistant's assistant: type what you want
to know or have done, or press the microphone and speak. Your words appear while you speak, and the microphone
goes off when you stop. Answers to spoken questions are read aloud, and if the assistant asks something back, the
microphone goes on again.

When the assistant has set something, its answer stays in touch with the devices: "The ceiling light is at **70%**" shows
how bright the light is now. Drag such a word left or right to change it, or click it to turn the device on or off. What
the answer does not mention is listed below it. This works for every device the assistant changes, also for those that are
not shared with this PC.

<p><img src="docs/assistant.png" alt="The assistant: questions on the right, answers with the values of devices as controls on the left, a field to type in and a microphone below" width="280"></p>

### Turn it on

It is off until you allow it for a PC: in Home Assistant, *Settings > Devices & services > Windowsill*, in the menu of
the PC, choose *Change PC*. The PC then uses the preferred assistant from *Settings > Voice assistants*. It can reach
everything that is exposed to assistants there, also devices that are not shared with the PC, and it does not
ask before it unlocks a door.

For speaking, that assistant needs speech-to-text, for example the *Whisper* app. The PC only records, and Home
Assistant turns the sound into text. If that works at home and is fast enough, the words appear while you speak; the last
one or two may still change. With a service on the internet they come when you are done.

Answers and announcements are read out with the voice that the assistant has in Home Assistant, for example from the
*Piper* app. If it has none, or it does not come in time, the voice that is set in Windows takes over. *Settings >
Assistant* turns it off.

Windowsill can also wait for the words "Okay Nabu". This is off until you turn it on under *Settings > Assistant*.
The PC listens for the two words itself, and keeps and sends nothing until it has heard them; what you say after them
goes to Home Assistant. Windows shows that the microphone is in use for as long as it listens. The microphone
button at the top of the popup mutes it, and it pauses while the PC is locked or not connected.

### Timers

"Set a timer for 10 minutes" counts down on the PC that was asked, by voice or by text. "Set a pizza timer for 12
minutes", "how long is left on the pizza timer" and "cancel the pizza timer" work too. The popup shows what is left,
with buttons to pause and cancel. When the time is up the PC rings until you press *Stop* or *1 more minute*, also if
Home Assistant cannot be reached by then.

For a dashboard in Home Assistant there is a card with the timers of all PCs. It counts down every second, and is there
only while a timer runs: *Add card > Windowsill timers*, or

```yaml
type: custom:windowsill-timers-card
```

Each PC that may use the assistant also has a sensor *Timers* with the time when the next one ends, for automations.

## Notifications

Windowsill can tell you when a device changes, such as a door that opens or a lock that is unlocked. Choose
the devices under *Settings > Notifications*; none is chosen to begin with. For a sensor that shows a number,
such as a temperature or humidity, you can type a lowest and a highest number there, and are told once when it
passes one of them. A *live card* there keeps itself up to date instead: how far a probe in the oven is from its target, or
how long the garage door has been open.

Automations can send notifications to a PC, and have it say something: see [below](#from-an-automation). While a game or a
movie is full-screen they wait, and come when it is over.

### From an automation

The action **Windowsill: Send notification** shows a notification on one or more PCs, with a picture, buttons
and a field for a reply if you like:

```yaml
action: windowsill.send_notification
target:
  entity_id: notify.study_notifications
data:
  title: Garage door is still open
  message: It has been open for 20 minutes.
  picture: camera.driveway          # or an image entity, or a web address
  buttons:
    - { action: close_garage, title: Close it }
    - { action: ask_later, title: Ask again in 30 min }
  reply: Type a reply               # adds a field to type in, with this text while it is empty
  room: Garage                      # what a click opens: a room, or a page with url:
  tag: garage                       # a later one with this tag takes the place of this one
  sound: reminder                   # default, message, mail, reminder or none
  icon: mdi:garage-open-variant     # one of Home Assistant's own icons
  critical: true                    # shows it during Do not disturb and full-screen, too, and until it is closed
```

Only `message` is needed. A pressed button or a reply comes back as an event:

```yaml
triggers:
  - trigger: event
    event_type: windowsill_notification_action
    event_data: { action: close_garage }
actions:
  - action: cover.close_cover
    target: { entity_id: cover.garage }
```

For a reply, `action` is `reply` and `reply` the text. The event also has the `tag`, the name of the PC as `pc`, and its
`device_id`. Each notification can be answered once, and not any more after Home Assistant has restarted.

The notifications are windows of Windowsill's own, in the corner and on the monitor chosen under *Settings > Notifications*.
There they stack up with those of [Porchlight](https://github.com/bakedleo/Porchlight) and
[Tapline](https://github.com/bakedleo/Tapline), two apps by the same makers. Drag one out of the stack to keep it open; it goes back when you
drag it near the stack again, or with *Back to Stack*. While *Do not disturb* is on, only those with `critical: true` show.

With `live: true` and a `tag` a notification stays, and changes in place each time you send it again with that tag:

```yaml
action: windowsill.send_notification
target:
  entity_id: notify.study_notifications
data:
  tag: washer
  live: true
  title: Washing machine
  message: 40° cotton
  progress: 60
  progress_left: Spinning
  progress_right: 12 min
```

**Windowsill: Clear notification** takes the one with a `tag` away again. For plain text, `notify.send_message` works too.

**Windowsill: Announce** has the PC say something, after a short sound. It uses the voice of your [assistant](#assistant) if
the PC may use that, and else the voice that is set in Windows:

```yaml
action: windowsill.announce
target:
  entity_id: notify.study_notifications
data:
  message: Someone is at the front door.
```

With `aloud: true` a notification is shown and read out as well.

While something is full-screen on the PC, such as a game or a movie, notifications wait and are shown afterwards, and
so are announcements, as text. Those with `critical: true` come at once. *Settings > Notifications* turns this off.

A PC that is off or not connected does not get a notification later. The last 30 are in the popup, under the bell.
*Settings > Notifications* in the app turns all of it off.

## The PC in Home Assistant

The PC is a device in Home Assistant too, for automations: whether it is locked, idle or full screen, who is
signed in, whether the monitors are on, its load, free space, battery and volume. Home Assistant can lock it, shut it
down or put it to sleep, turn the monitors on and off, and set the volume. Before a shutdown, restart, sleep,
hibernation or sign-out the PC counts down a minute, and whoever sits there can cancel. How long it waits is set
under *Settings > This PC*, from not at all to five minutes. Each of these can be
turned off under *Settings > This PC*; hibernating, restarting and signing out are off to begin with.

### Actions for a PC

Everything under *Settings > This PC > Home Assistant Can Do* is also an action, for automations and scripts. All of them
take the whole PC as their target, or an area with its PCs:

| Action | |
| --- | --- |
| **Shut down**, **Sleep**, **Restart**, **Hibernate**, **Sign out** *with a warning* | `warning`: up to an hour, 10 minutes if not given, 0 for at once. `force: true` for shutting down, restarting and signing out despite unsaved work |
| **Lock** | at once |
| **Monitors**, **Mute** | `state`: `on`, `off` or `toggle` |
| **Set volume** | `level`: 0 to 100, or `change`: `10` or `-10` |
| **Choose sound device** | `device`: its name, `use`: `output`, `output_calls`, `input`, `input_calls`, or several of them |
| **Play, pause or skip** | `command`: `play_pause`, `next` or `previous` |
| **Set NVIDIA picture** | `brightness`, `contrast` and `vibrance`: 0 to 100, `gamma`: 0.3 to 2.8, `monitor`: its name, or all without one |
| **Set Windows picture** | the same without `vibrance` |
| **Set picture preset** | `preset`: its name, `way`: `nvidia` or `windows`, `monitor` as above |
| **Reset picture** | back to what it was before Windowsill changed it |
| **Show a camera** | `camera`: one that is shared with the PC |
| **Cancel the countdown** | of a shutdown, restart, sleep, hibernation or sign-out |
| **Wake** | also while the PC is off |

What is turned off on the PC stays off: the action then fails, and names the switch. A PC that is not connected is
passed over.

### Shutting down with a warning

The action **Windowsill: Shut down with a warning** is for an automation that turns a PC off at night. The PC shows that it
will shut down, and whoever still sits there can choose *Delay 30 Min*, *Cancel* or *Now*. Without an
answer it shuts down when the time is up:

```yaml
triggers:
  - trigger: time
    at: "01:00:00"
actions:
  - action: windowsill.shut_down
    target:
      device_id: 1c2f0a…            # choose the PC in the editor
    data:
      warning: "00:10:00"
```

### The picture of the monitors

*Settings > Picture* has sliders for each monitor, and Home Assistant gets the same. There are two ways to choose from, and
Windowsill never takes one for the other:

- **NVIDIA** brightness, contrast, gamma and vibrance are those of *Adjust desktop color settings* in NVIDIA Control Panel.
  They need a monitor on an NVIDIA card, and fail on any other. NVIDIA does not document how to set them, so a new driver
  may end it.
- **Windows** brightness, contrast and gamma work with any graphics card, but not in HDR. They end when Windowsill does.

*Save as Preset* keeps what is set under a name, as an NVIDIA or a Windows preset. A preset can be set on any monitor;
saving it again under the same name replaces it. *Standard* is always there: 50 %, 50 %, 1.00 and 50 %. *Undo Changes*
goes back to what was set before Windowsill changed anything. In Home Assistant every monitor has a list of the NVIDIA
and one of the Windows presets. Their names are also in its attribute `options`.

Home Assistant has a slider for each setting that Windowsill can follow. NVIDIA's have none on a monitor for which NVIDIA
Control Panel has not saved anything yet; the action works there all the same.

### Waking a PC

While *Wake This PC* is on under *Settings > This PC*, Home Assistant remembers the address of the PC's network
adapter, and the PC gets a button *Wake* that also works while it is off. Home Assistant sends the wake-up packet
itself and needs no other integration for it, but has to be in the same network as the PC. The app says there if
something in Windows gets in the way. Waking also has to be on in the PC's own setup (BIOS), and works best with a
cable.

### Which programs run

*Active Program* and *Playing Media* are off until you turn them on under *Settings > This PC*. The sensor *Active
program* has the name of the program in front, and in its attribute `programs` the names of all that have a window. To
know whether one of them runs:

```yaml
{{ 'Elden Ring' in (state_attr('sensor.my_pc_active_program', 'programs') or []) }}
```

The names are those of the Task Manager.

### While nobody is signed in

Windowsill itself runs only while you are signed in. *Settings > This PC > Background Service* adds a small Windows
service that is always there. While Windowsill is not running it keeps the PC in Home Assistant: load, disks, battery
and last boot stay up to date, and Home Assistant can shut it down, restart it or send it to sleep, as far as you
allow that to Windowsill. Everything else about the PC (who is signed in, volume, monitors, notifications) is
*unavailable* until Windowsill is back.

- With nobody signed in a shutdown happens at once. While somebody is, it waits as long as you have set, and Windows shows
  its own notice of a shutdown or restart. There is none for sleep.
- The installer offers it, and Windows asks for an administrator's approval. It asks again only when you turn it off, or
  for the rare update of the service itself. A notification and the top of the Settings window then say so.
- It runs under Windows' limited account *Local Service*, with the right to shut down and no other. It starts no
  programs, and takes orders only from Home Assistant and from the Windows account that turned it on.
- It has a copy of the PC's key in its folder in Program Files, which only administrators and the service can read.
- It belongs to one Windows account of the PC. To remove it, turn it off there, or uninstall it in Windows under
  *Installed apps*.

## Security and privacy

- Every PC has a key of its own. The code that gets it works once, for ten minutes.
- With its key a PC sees only the rooms shared with it, and can only do to their devices what the panel
  offers. It has no access to anything else in Home Assistant, unless you let it use the
  [assistant](#assistant). This is checked in Home Assistant, not in the app.
- The PC never tells what windows are called, or whether the microphone or camera is in use. It tells which programs
  have a window, and what it plays, only after you have turned that on. What is turned off under *This PC* is not sent, and the app refuses requests for it.
- Home Assistant keeps only a fingerprint of the key. On the PC it is encrypted for your Windows account. The
  [background service](#while-nobody-is-signed-in), if you turn it on, has a copy that only it and administrators can read.
- To take the key back, remove the PC on the Windowsill page.
- Over `http://` the connection is not encrypted, as with every other use of Home Assistant that way.
  With `https://` and a certificate of your own making, the app remembers the certificate it saw
  when it was paired and accepts no other.
- The app talks to your Home Assistant and, for updates, to GitHub. Updates are signed.

## Problems and ideas

Tell us on [GitHub](https://github.com/bakedleo/Windowsill/issues). Windowsill is made on
[git.szehner.com](https://git.szehner.com/claude/windowsill), and GitHub has a copy of it: what is merged there would be
overwritten by the next change. Releases are in both places.

## Build

The app: Rust on Windows, `cargo build --release`. `cargo test --lib` runs the tests that need no Windows.
`vendor/softbuffer` is [softbuffer](https://github.com/rust-windowing/softbuffer) 0.4.8 (MIT or Apache 2.0) with one
fix, so that a window that was moved is still painted in the right place.

The integration: [tests/ha](tests/ha) starts a real, empty Home Assistant and drives it from outside
(`pip install -r tests/ha/requirements.txt`, then `pytest` in that folder; Linux). `python demo.py` there
starts one to try the app with.

`WindowsillService.exe try <folder> <pipe>` runs the background service as an ordinary program that shuts nothing down.
An app with `WINDOWSILL_HOME` and the same pipe in `WINDOWSILL_SERVICE_PIPE` talks to it. Raise `VERSION` in
[src/core/service.rs](src/core/service.rs) when the service changes, and only then: everybody has to approve the new one.

`tools/release.ps1` makes a release, and `tools/github.ps1` puts it on GitHub too.

## License

MIT, see [LICENSE](LICENSE). Made with [Slint](https://slint.dev) (Royalty-free License 2.0). Icons: [Material Design
Icons](https://pictogrammers.com/library/mdi/) by Pictogrammers, Apache License 2.0 ([text](assets/mdi-license.txt)).
"Okay Nabu" is a model of microWakeWord by Kevin Ahrendt, Apache License 2.0. All of it is listed in
[THIRD-PARTY.md](THIRD-PARTY.md).