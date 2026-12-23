<img src="assets/brand/chainhub-1024.png" width="88" alt="Ch">

# ChainHub

[日本語](README.ja.md) · [Quick Start](distribution/Quick-Start.md) · [User Guide](docs/user-guide.md) · [Changelog](CHANGELOG.md)

**One input. A sequence of actions.**

ChainHub is a lightweight macro tool that runs in the Windows system tray. Use an OSC message, a MIDI event or a keyboard shortcut to send OSC and MIDI messages, press keys and control OBS in sequence. Build Action Chains in a browser on the same PC and share them as JSON files.

**[Get ChainHub on BOOTH](https://shimez.booth.pm/items/9451683)** · Choose the free Trial Edition or the paid Full Edition. Both come ready to run. You can also [build Full Edition from source](#building-from-source) for free.

## What can you do with ChainHub?

| Input | Example sequence |
|---|---|
| Tap a MIDI pad | Switch scenes in OBS and send a MIDI program change. Assign a different macro to each pad. |
| Press a button on an OSC device | Send a shortcut to the active app. Switching windows changes where the keys go. |
| Press a hotkey | Send an avatar parameter to VRChat over OSC, wait a moment, then switch scenes in OBS. |

Set up the relevant apps and devices first. Available OSC addresses depend on the avatar, and some apps ignore simulated keystrokes.

## Key features

![OSC, Keyboard and MIDI inputs trigger an Action Chain with OSC, OBS, Keyboard and MIDI outputs. MIDI forwarding runs independently.](docs/assets/flow.svg)

- **Triggers and Action Chains** — Decide when to start a sequence separately from what it does. Several buttons can run the same sequence.
- **Timing and reuse** — Pause with Wait, repeat steps with Loop and reuse a sequence with Call Chain. You can also convert incoming values.
- **OSC, MIDI and OBS** — Combine OSC messages and MIDI commands with scene changes or volume adjustments over OBS WebSocket.
- **[VRChat OSC Address Catalog](docs/user-guide.md#54-vrchat-osc-address-catalog)** — Search 112 entries across 11 categories and select an operation to set up an OSC action without memorizing addresses.
- **[Keyboard output](docs/user-guide.md#45-keyboard-output)** — Press, hold or release keys and control volume or playback. Output is off by default. Check the triggers and the active window before enabling it.
- **[Action Chain sharing](docs/user-guide.md#37-share-action-chains)** — Export a chain with the chains it calls and reuse it on another PC or in the other edition.
- **MIDI Pass Through** — Forward supported messages independently of chain execution. Full forwards all of them. Filtered excludes messages that match an enabled MIDI trigger.

## Get started

1. On Windows 11 (x64), install the [latest Microsoft Visual C++ Redistributable v14 for x64](https://aka.ms/vc14/vc_redist.x64.exe) if you don't already have a compatible version.
2. Extract the entire ZIP for your edition from [BOOTH](https://shimez.booth.pm/items/9451683) and run `chainhub.exe`. The 1.2.0 executable is unsigned.
3. Right-click ChainHub in the Windows system tray and choose **Open WebUI**. Choose English or Japanese in the browser.
4. Try the 15-second timer in the [Quick Start](distribution/Quick-Start.md). You don't need external devices or keyboard output permission.

Creating or deleting virtual MIDI ports requires compatible Windows MIDI Services and [Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases). Ordinary MIDI input and output work without the Tools package.

**Trial or Full?** After 60 minutes, Trial stops accepting new starts from triggers. Running chains and MIDI forwarding continue, and you can still edit, save and share chains. Restarting resets the timer. Full has no time limit. Neither edition requires online activation. The editions share settings for the same Windows user. Exit one before starting the other.

## Configure a keystroke in your browser

![A Keyboard action set to press F13 for 50 ms](docs/assets/1.2.0/keyboard-en.png)

With **Key Down/Up**, the chain waits for the key to be released before moving to the next step. Choosing JIS or ASCII changes only the labels. Some apps ignore F13, the key in this example. [Learn how to enable output and release keys in an emergency](docs/user-guide.md#45-keyboard-output).

## Share a workflow

![Editing Fade, with Import below the list and Export at the top right](docs/assets/1.1.0/buttons-en.png)

For example, send a teammate your opening sequence along with the lighting cues it calls. **Export** includes unsaved edits in the `.chainhub.json` file. Check names and destinations before sharing.

During **Import**, the recipient reassigns MIDI outputs and reviews OSC destinations, OBS actions and keystrokes. The new copies are independent and unsaved. Triggers and keyboard output permission stay local. [See the illustrated walkthrough](docs/user-guide.md#37-share-action-chains).

## Executable size and memory at idle

The 1.2.0 executable (`chainhub.exe`) is about 5.7 MiB in both Full and Trial editions.

In a Full Edition development build for 1.2.0, private bytes were about 2.43 MiB and the working set was 16.05 MiB with keyboard output enabled. These readings come from the end of a roughly 30-second idle test on one PC with local OSC, no triggers, OBS and MIDI off, and the WebUI closed throughout. They do not predict performance or long-term stability of the distributed build. [Test conditions and historical results](docs/measurements.md)


## Documentation

- [Quick Start](distribution/Quick-Start.md)
- [User Guide](docs/user-guide.md)
- [Keyboard output: supported keys](docs/keyboard-keys.md)
- [Action Chain JSON formats v1 and v2](docs/chain-file.md)
- [Changelog](CHANGELOG.md)

## Building from Source

Required tools:

- Git
- Rust stable (x64 MSVC)
- Visual Studio C++ Build Tools
- Windows SDK
- PowerShell 7.2 or later

Run the following command from the repository root with a clean working tree, including no untracked files:

```powershell
./scripts/build-editions.ps1
```

The Full and Trial Edition builds are generated under `target/editions/`.

## License

ChainHub's original work is licensed under the [MIT License](LICENSE). You can build ChainHub from the source code on GitHub without purchasing Full Edition.

See the [Third-Party Notices](THIRD-PARTY-NOTICES.md) for license information covering external libraries, icons, catalog data, and other third-party resources.

<a name="phase-4の測定結果"></a>

### Phase 4 archive

[Historical Phase 4 measurements](docs/measurements.md#phase-4)
