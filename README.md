# Windowsill

Your home's devices beside the Windows clock.

Windowsill is a small Windows tray app and an integration for Home Assistant that belong together.
In Home Assistant you choose which rooms, and which devices in them, a PC may see. From those you put
the ones you use on a popup beside the clock, and arrange them as you like. A room you use often can also
have an icon of its own there.

<p>
  <img src="docs/popup.png" alt="The popup with tiles for lights, music, a thermostat and more" width="300">
  <img src="docs/page.png" alt="The page of a light: a large slider and colors" width="300">
</p>

- A tile's icon turns the device on or off. A click on its name, or a right click anywhere on it, opens a page
  with everything the device can do.
- The pencil is for adding, moving, resizing and removing tiles.
- Drag the popup by its top to put it anywhere: it stays there, above other windows, until you close it, also
  after a restart. Left beside the clock, it closes when you click somewhere else.

It does lights, fans, switches, thermostats, humidifiers, media players, covers, valves, locks, vacuums,
scenes, scripts, buttons, lists, numbers, on/off helpers and sensors. Fifteen icons, each with a color
scheme of its own, are under *Settings > Appearance*.

The PC is a device in Home Assistant too, for automations: whether it is locked, idle or full screen, who is
signed in, whether the monitors are on, its load, free space, battery and volume. Home Assistant can lock it, shut it
down or put it to sleep, turn the monitors on and off, and set the volume. Before a shutdown, restart, sleep,
hibernation or sign-out the PC counts down a minute, and whoever sits there can cancel. Each of these can be
turned off under *Settings > This PC*; hibernating, restarting and signing out are off to begin with.

This is an early version. Notifications come next.

## Set up

1. **Home Assistant** (2026.12 or later): add `https://git.szehner.com/claude/windowsill` to your
   store for custom integrations and install Windowsill from there, or unpack `windowsill-ha.zip` from a
   [release](https://git.szehner.com/claude/windowsill/releases) into `config/custom_components/windowsill`.
   Restart Home Assistant, then add *Windowsill* under *Settings > Devices & services*.
2. **The PC** (Windows 10 1809 or later, 64-bit): run `windowsill-setup-x64.exe` from the same release.
   It installs for your Windows account and needs no administrator.
3. On the Windowsill page in Home Assistant, choose **Add PC**. Enter the code it shows in the app.
4. Choose **Share a room**: an area, the devices to share from it, and which PCs get it.

## What a PC can and cannot do

- Every PC has a key of its own. The code that gets it works once, for ten minutes.
- With its key a PC sees only the rooms shared with it, and can only do to their devices what the panel
  offers. It has no access to anything else in Home Assistant. This is checked in Home Assistant,
  not in the app.
- The PC never tells which app is in front, window titles, what it is playing, or whether the microphone or
  camera is in use. What is turned off under *This PC* is not sent, and the app refuses requests for it.
- Home Assistant keeps only a fingerprint of the key. On the PC it is encrypted for your Windows account.
- To take the key back, remove the PC on the Windowsill page.
- Over `http://` the connection is not encrypted, as with every other use of Home Assistant that way.
  With `https://` and a certificate of your own making, the app remembers the certificate it saw
  when it was paired and accepts no other.
- The app talks to your Home Assistant and, for updates, to git.szehner.com. Updates are signed.

## Build

The app: Rust on Windows, `cargo build --release`. `cargo test --lib` runs the tests that need no Windows.
`vendor/softbuffer` is [softbuffer](https://github.com/rust-windowing/softbuffer) 0.4.8 (MIT or Apache 2.0) with one
fix, so that a window that was moved is still painted in the right place.

The integration: [tests/ha](tests/ha) starts a real, empty Home Assistant and drives it from outside
(`pip install -r tests/ha/requirements.txt`, then `pytest` in that folder; Linux). `python demo.py` there
starts one to try the app with.

`tools/release.ps1` makes a release.

## Licence

MIT, see [LICENSE](LICENSE). Icons: [Material Design Icons](https://pictogrammers.com/library/mdi/) by
Pictogrammers, Apache License 2.0 ([text](assets/mdi-license.txt)).
