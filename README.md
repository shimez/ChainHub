<img src="assets/brand/chainhub-1024.png" width="88" alt="Ch">

# ChainHub

![Version: 1.6.1](https://img.shields.io/badge/Version-1.6.1-0969da)
![Platform: Windows 11 x64](https://img.shields.io/badge/Platform-Windows%2011%20x64-0969da)
[![License: MIT](https://img.shields.io/badge/License-MIT-1a7f37)](LICENSE)
![Language: Rust](https://img.shields.io/badge/Language-Rust-a44200)

**One input. A sequence of actions.**

ChainHub is a lightweight, open-source macro tool for the Windows system tray. Use an OSC message, a MIDI event or a keyboard shortcut to run a sequence of actions. Combine OSC and MIDI messages, keystrokes, OBS control via WebSocket and HTTP requests to apps on this PC.

**[Get ChainHub on BOOTH](https://shimez.booth.pm/items/9451683)** — Buy Full Edition or download the free Trial Edition. You can [build either edition for free](#building-from-source).

[日本語](README.ja.md) · [Quick Start](distribution/Quick-Start.md) · [User Guide](docs/user-guide.md) · [Performance (1.5.0)](docs/performance/1.5.0/report.md) · [Changelog](CHANGELOG.md)

An **Action Chain** defines what happens. A **Trigger** determines when it runs. You can start the same sequence from both a MIDI pad and a keyboard shortcut.

![OSC, Keyboard and MIDI inputs trigger an Action Chain with OSC, OBS, Keyboard, HTTP and MIDI outputs. MIDI forwarding runs independently.](docs/assets/flow.svg)

## What's new in 1.6.1

- When the list is empty, use **+ Chain** or **Import** above it to add a chain. The creation and folder buttons line up across Action Chains and Triggers.
- Search by chain or folder name when choosing a target for a trigger or Call Chain.
- In MIDI actions, **Note On → Off** appears immediately after **Note Off**. The editor explains the hold time and what happens if you stop the chain.
- ChainHub connects to GitHub to check for updates when you open the WebUI or select **Check now** in About. A dot on About indicates an available update. Open About to read the release notes and get the new version from BOOTH. ChainHub does not check on a schedule or download or install updates automatically.

## What's new in 1.6.0

- Organize Action Chains and Triggers in separate folders. Use **⋯** or drag a row to move it. Display order does not affect trigger matching or execution order. Applying even a folder-only change can stop running chains.
- Choose **Note On → Off** in a MIDI action and set the hold time in milliseconds. ChainHub attempts to release the note on stop, but the device may still sound.
- Check action counts in the list and Ignore or Restart in the editor.

**Back up your settings first.** Version 1.5.1 cannot load settings saved with folders, custom list order or Note On → Off. [Organizing lists and restoring a backup](docs/user-guide.md#folders)

## Key features

- **Control the sequence** — Pause with Wait, repeat steps with Loop, call another Action Chain with Call Chain and stop other running chains with Stop Other Chains.
- **Use incoming values** — Convert input values to control an action, such as adjusting OBS volume with a MIDI fader.
- **[Control local apps](docs/user-guide.md#11-http-request-and-vlc)** — Choose one of nine VLC controls or configure a custom HTTP Request. Review which triggers and actions can send requests to each profile.
- **[VRChat OSC Address Catalog](docs/user-guide.md#54-vrchat-osc-address-catalog)** — Search 112 entries across 11 categories and select an operation without memorizing addresses.
- **Connect MIDI apps** — Register multiple ports on supported USB devices. Link apps on the same PC with virtual MIDI ports. MIDI Pass Through runs independently of chains. Full forwards all supported messages. Filtered excludes messages that match an enabled MIDI trigger.
- **[Share and reuse chains](docs/user-guide.md#37-share-action-chains)** — Use Import and Export to save a chain and its dependencies in one JSON file for another PC or another user.

## Examples

| Input | Example sequence |
|---|---|
| Tap a MIDI pad | Switch scenes in OBS and send a MIDI program change to a synthesizer. |
| Press a button on an OSC device | Send a shortcut to the active app. |
| Press a hotkey | Send an avatar parameter to VRChat over OSC, wait a moment, then switch scenes in OBS. |
| Move a MIDI fader | Adjust playback volume with the VLC catalog in HTTP Request. |

Available actions depend on your apps and devices. [Keyboard output](docs/user-guide.md#45-keyboard-output) is off by default. Check the triggers and the active window before enabling it.

## WebUI

Open the editor in a browser on the same PC and choose English or Japanese. The examples below show earlier versions. The list controls now appear above the rows.

**Action Chains** — Add and reorder actions. Here, Fade waits 250 ms before sending an OSC message. Click **Add Trigger** at the bottom of the editor to create a trigger that runs this chain.

![Wait, OSC and the Add Trigger button in Fade](docs/assets/1.5.1/chains-en.png)

**Triggers** — Detect an input or set the conditions manually. Here, an integer value of 1 at `/studio/fade` starts Fade.

![OSC condition and target](docs/assets/1.5.0/trigger-en.png)

**Monitor** — Open an incoming `/studio/fade` event and choose **Show Related I/O** to see the OSC message that Fade sent in response. Forwarded MIDI events are labeled **Pass Through**.

![Fade input and its related OSC output](docs/assets/1.5.0/related-en.png)

**Settings** — Configure OSC, MIDI, Keyboard, OBS and HTTP and check their status. This example changes the OSC receive port from the default of 19000 to 9001.

![OSC receive settings](docs/assets/1.5.0/settings-osc-en.png)

## Requirements and ways to get ChainHub

You need Windows 11 (x64) and a compatible [Microsoft Visual C++ Redistributable v14 for x64](https://aka.ms/vc14/vc_redist.x64.exe). Creating or deleting virtual MIDI ports also requires compatible Windows MIDI Services and [Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases).

- **Build it yourself** — This GitHub repository hosts the source code, user guides and technical documentation. Follow the [build instructions](#building-from-source) to build both editions for free.
- **Get a prebuilt copy** — On [BOOTH](https://shimez.booth.pm/items/9451683), you can buy Full Edition or download Trial Edition for free.

Either way, run `chainhub.exe` and double-click the Ch icon in the system tray. You can also right-click it and select **Open WebUI**. Try the 15-second wait in the [Quick Start](distribution/Quick-Start.md) without external devices.

## Full Edition and Trial Edition

Full has no time limit. After 60 minutes, Trial stops accepting new starts from triggers. Running chains and MIDI forwarding continue, and you can still edit, save and share chains. Restarting the app resets the timer. Neither edition requires online activation. The editions share settings for the same Windows user. Exit one before starting the other.

<a name="phase-4の測定結果"></a>

## Performance

ChainHub aims to keep everyday resource use low. The [1.5.0 performance report](docs/performance/1.5.0/report.md) compares CPU use, memory and latency across versions and shows how running Monitor changes the load.

In a ChainHub 1.5.0 development build (Full), idle private bytes and working set were 2.35 MiB and 15.21 MiB with local OSC only, and 10.25 MiB and 33.31 MiB with MIDI input and output connected. The WebUI was closed throughout.

These are median end readings from six 30-second runs on one PC. The median change in CPU time was below detection, which does not imply zero load. Monitoring increases CPU usage, and the browser also uses resources. End monitoring after troubleshooting. Results do not guarantee performance or long-term stability. [Test conditions and historical results](docs/measurements.md)

## Documentation

- [Quick Start](distribution/Quick-Start.md) · [User Guide](docs/user-guide.md)
- [Keyboard output: supported keys](docs/keyboard-keys.md) · [Action Chain JSON formats v1–v4](docs/chain-file.md)
- [Changelog](CHANGELOG.md)

## Building from Source

Install Git, Rust stable (x64 MSVC), Visual Studio C++ Build Tools, the Windows SDK and PowerShell 7.2 or later. Run this command from the repository root with a clean working tree, including no untracked files:

```powershell
./scripts/build-editions.ps1
```

Both Full and Trial Edition builds are generated under `target/editions/`.

## License

ChainHub's original work is licensed under the [MIT License](LICENSE). See the [Third-Party Notices](THIRD-PARTY-NOTICES.md) for license information covering external libraries, icons, catalog data and other third-party resources.
