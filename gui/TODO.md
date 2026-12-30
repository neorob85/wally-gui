# wally-gui — to do

Status on 23/12/2026: firmware **0.5.0** (HUD screens from the composer, cameras), installed on the tablet.
Before, on 21/12/2026: firmware **0.2.5**. GPU on, screen rotated by 90° with calibrated touch, tabs,
automatic screen power-off.

## Since 0.3.0

- [x] Test on the tablet: look and smoothness with the GPU, screenshots with rotated screen, CPU and RAM.
- [ ] New composer elements: lights (with brightness), shutters, programmable thermostat.
- [x] (0.4.x) RTSP cameras with audio, live or at intervals.
- [x] (0.5.0) Cameras set up with ONVIF.
- [ ] Cameras: test with the real Reolink RLC-840A, judge the audio, portrait view.
- [ ] 64-bit tablets: second build and separate update packages per architecture.

## High priority

- [ ] **Video from Neolink.NET**
  - RTSP stream (substream) shown in a tab or full screen.
  - Hardware decoding with the Exynos MFC codec (`s5p-mfc-dec`, `/dev/video2`), through GStreamer (`v4l2h264dec`) or FFmpeg. Frames passed to the GPU as textures.
  - To check: which stream Neolink.NET offers, resolution and codec of the substream, latency.
- [ ] **Playback of the events** of Neolink.NET (`/api/events/{id}/preview`): list of events and playback of the clip.
- [x] (0.3.0) **Landscape layout**: the screen is now rotated by 90° (1280×800), but the interface was designed for portrait.
  - Fan coils and switches in two columns, more compact tabs.
  - Choose the layout from the width of the window.

## Home Assistant / MQTT

- [ ] **Fan coil modes**: the devices declare neither `modes` nor `fan_modes`, so the Home Assistant defaults are used (auto/off/cool/heat/dry/fan_only and auto/low/medium/high). Check which ones the Aermec units really accept and, if needed, override them from the configuration.
- [ ] **Components not handled yet**: `binary_sensor`, `light`, `cover`, `fan`, `number`, `select`, `text`. There are none on the broker today, but they will come with new devices.
- [ ] **Templates**: `value_template` and `command_template` (Jinja) are ignored. Today no device uses them, apart from the `tag`s. Consider minimal support, for example `{{ value_json.x }}`.
- [ ] **Multiple availability** (`availability: [...]`, `availability_mode`): today only `availability_topic` is read.
- [ ] **Optimistic update** also for switches and modes (today only for the fan coil temperature), rolling back if the device does not confirm.
- [ ] **Area with a typo**: the Sonoff declares `Interraato` instead of `Interrato`, and so an extra tab appears. Fix it on the device, or add to the configuration a map for renaming areas.
- [ ] **Frigate events** (`frigate/reolink/...`): on-screen notice for a detected person or car, with snapshot. The snapshot is already on MQTT: `frigate/reolink/person/snapshot`.
- [ ] **The tablet as a Home Assistant device**: publish with discovery battery, screen state, brightness and firmware version, plus a command to turn the screen on or off.

## Screen and touch

- [ ] **First touch after start-up**: the touch calibration is applied together with the first libinput event, so that first touch may land in the wrong place.
  - Usually it goes unnoticed, because the first touch wakes the screen up.
  - Final solution: set the calibration before any event arrives.
- [x] (0.5.7: with the screen off the panel no longer touches the backlight) **Wake-up from the web panel**: if the brightness is changed from the panel while the screen is off, the backlight comes back on but the app thinks it is still off, and the black veil stays until the screen is touched.
- [x] (0.5.7) **Automatic brightness** with the `cm3323` light sensor (IIO), with a configurable minimum and maximum.
- [ ] **`Could not open /dev/tty0` warning** in the log: harmless, because the service turns the console off. Consider giving the user access to `tty0` or silencing it.

## Performance

- [ ] **GPU**: at rest it uses more CPU (1.85% against 1.50%) and more RAM (55 MB against 11 MB) than software drawing, because FemtoVG redraws the whole screen at every change.
  - Reduce redraws: update the model only when a value visible in the active tab changes.
  - Slow down the clock when the screen is off.
- [ ] **MT-101: only 6 frames per second** with a video in a tile (any camera). The GPU runs at 100 MHz: consider
  a higher frequency in the kernel, checking the voltage.
- [ ] **Measure scrolling and animations** with both renderers (frames per second) to confirm the advantage of the GPU.
- [ ] **Screen off**: do not redraw while the black veil is on.

## Code

- [x] (0.3.0) Remove the compiler warnings: never-read fields `Kind::Switch::state_off` and `Entity::payload_available`.
- [x] (0.3.0) The `desktop` feature (window on the PC with winit) was never tried.
- [x] (0.3.0) The discovery tests run only on the tablet, because Slint without a backend does not build on the PC. Move the parser to a separate crate, testable on the PC.
- [ ] Slint's `unstable-libinput-09` feature may change in the next versions: check it again when updating Slint.
