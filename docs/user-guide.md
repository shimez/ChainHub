# ChainHub — User Guide

[日本語](user-guide.ja.md) · [Overview](../README.md) · [Quick Start](../distribution/Quick-Start.md)

ChainHub is a Windows system tray application that executes a sequence of actions in response to OSC, MIDI, or keyboard input.

If you are new to ChainHub, start with the [Quick Start](../distribution/Quick-Start.md). This guide explains how to configure and use each feature and what to check if something goes wrong.

## Contents

1. [System Requirements and Setup](#1-system-requirements-and-setup)
2. [Basic Operation](#2-basic-operation)
3. [Action Chains](#3-action-chains)
   - [Share Action Chains](#37-share-action-chains)
4. [Keyboard](#4-keyboard)
   - [Keyboard output and recovery](#45-keyboard-output)
5. [OSC](#5-osc)
6. [MIDI](#6-midi)
7. [Virtual MIDI Ports (Loopback)](#7-virtual-midi-ports-loopback)
8. [OBS WebSocket](#8-obs-websocket)
9. [Value Settings and Examples](#9-value-settings-and-examples)
10. [Configuration Management and Troubleshooting](#10-configuration-management-and-troubleshooting)
11. [HTTP Request and VLC](#11-http-request-and-vlc)

## 1. System Requirements and Setup

### 1.1 System Requirements

- Windows 11 (64-bit, x64)
- Microsoft Visual C++ Redistributable v14 (latest version, x64)

See the [project overview](../README.md) to build ChainHub yourself or get a prebuilt copy. The prebuilt 1.6.1 executable is unsigned. Verify where it came from before running it. Some illustrations show earlier versions.

Before launching ChainHub, download and install the required runtime:

**[vc_redist.x64.exe (Official Microsoft Download)](https://aka.ms/vc14/vc_redist.x64.exe)**

You do not need to install the x86 or ARM64 versions in addition. If a compatible version is already installed, you can skip this step. If the runtime is missing or outdated, ChainHub may fail to start before its system tray icon appears.

Installing the runtime may require administrator privileges, but ChainHub itself runs with standard user permissions. You don't need development tools to run the executable. ChainHub neither bundles nor automatically installs the runtime.

Reference: [Official Microsoft runtime information](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist)

### 1.2 Optional Tools

[Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases) are required when creating or deleting virtual MIDI ports (Loopback) managed by ChainHub. You do not need to install them specifically for ChainHub if you only use physical MIDI devices or existing MIDI ports.

Virtual port management requires compatible Windows MIDI Services and tools to be available. See section 7 for details.

### 1.3 Starting and Exiting ChainHub

1. Locate `chainhub.exe` in the build output for your edition or extract the entire prebuilt ZIP. If you plan to start ChainHub at sign-in, choose a folder you intend to keep using.
2. Run `chainhub.exe`.
3. Double-click the Ch icon in the Windows system tray, or right-click it and select **Open WebUI**.

The configuration interface opens in a browser on the same PC. If you cannot find the icon, check the hidden icons in the system tray.

Closing your browser does not quit ChainHub. It continues to run in the background, monitor triggers, and execute Action Chains. To quit, select **Exit** from the system tray menu.

![Open WebUI selected in the system tray menu](assets/1.0.0/Q01.png)

*Opening the editor from the tray*

### 1.4 Full Edition and Trial Edition

| Feature | Full Edition | Trial Edition |
|---|---|---|
| Available features | All features | All features |
| Starting new Action Chains | No time limit | First 60 minutes after launch |
| Online activation | Not required | Not required |

After 60 minutes, the Trial Edition restricts new Action Chain starts from OSC, MIDI, and Keyboard triggers. Actions that are already running continue, and MIDI Pass Through, configuration editing and saving, diagnostics, and stop controls remain available. After the time limit expires, an input that would normally restart a running chain will not stop that chain.

You can check the remaining time in the WebUI. Time spent in sleep or hibernation counts toward the time limit. Exiting and restarting ChainHub resets the timer.

Both editions share the same configuration, language and key label preferences for the same Windows user. Do not run both editions at the same time. Exit the currently running edition before switching.

## 2. Basic Operation

### 2.1 WebUI Layout

| Tab | Purpose |
|---|---|
| Action Chains | Define what to execute |
| Triggers | Define which inputs start the actions |
| Monitor | Trace inputs and outputs |
| Settings | Configure destinations, devices, and connection settings |

An Action Chain is a sequence of operations. A trigger defines the condition that starts that sequence. Multiple triggers can start the same Action Chain.

Settings contains the following categories.

| Category | Contents |
|---|---|
| General | Startup and other basic settings |
| OSC | OSC reception and destinations |
| OBS | OBS WebSocket connection settings |
| HTTP | Profiles, credentials, permission and connection tests |
| MIDI | Input and output devices, forwarding, and virtual MIDI ports |
| Keyboard | Keyboard output permission, held keys and emergency release |
| Diagnostics | Logs and detailed diagnostic information |

Your edits are retained when switching between categories or tabs.

#### Checking for updates in About

ChainHub connects to GitHub at `raw.githubusercontent.com` to check the latest public version when you open the WebUI or select **Check now** in About. Starting ChainHub alone does not trigger a check. You can keep editing during the check.

A dot appears on About only when an update is available. Open About to read the [release notes](https://github.com/shimez/ChainHub/blob/main/CHANGELOG.md) and get the new version from [BOOTH](https://shimez.booth.pm/items/9451683). ChainHub does not check on a schedule or download or install updates automatically.

If you see **Check failed**, check your connection and try again. **Previous result** refers to the time shown. If your installed version is newer, you do not need to downgrade.

### 2.2 Switching Languages

Select Japanese (日本語) or English using the globe icon in the upper-right corner of the WebUI. If no preference has been set, ChainHub uses the browser's preferred language: Japanese when it is Japanese, and English otherwise.

Switching languages does not discard unsaved edits or stop running chains. Your preference is retained for future sessions. User-defined names, OSC addresses, and original text received from external sources are not translated.

The system tray menu uses English labels.

![Language menu opened with the globe button](assets/1.0.0/Q02-en.png)

*Choosing the display language*

### 2.3 Creating an Action Chain and a Trigger

If you have no chains yet, use **+ Chain** or **Import** above the Action Chains list. You need at least one chain to create a trigger, even if you already have folders.

1. Select **Action Chains → + Chain** to create the sequence you want to run.
2. Click **Add Action** to add the required actions in order.
3. Click **Add Trigger** next to **Linked Triggers** at the bottom of the editor to configure the input type and conditions.
4. Check the condition, enabled state and target.
5. Click **Save and apply** to apply your configuration.
![Add Action](assets/1.5.0/action-en.png)

See the [Quick Start](../distribution/Quick-Start.md) for a chain that waits 15 seconds without using external devices and a VRChat jump example.

In **Triggers → + Trigger**, choose **Manual Setup** or detection. Select the input type and optional MIDI port first. The default covers OSC and MIDI. Click **Start Detection**, perform the action and choose from up to 16 candidates. **Detect Again** clears the candidates and retains the scope. Exit first to change the scope.

![Detection scope and manual setup](assets/1.5.0/add-en.png)

Detection pauses new starts from all triggers. Running chains and MIDI passthrough continue. OSC messages may be discarded during resynchronization. Check that normal input has resumed before sending again. Adding a trigger alone does not save, apply or run it.

The chain editor opens the same dialog. You can target a chain you haven't saved yet. Cancel before adding the trigger to return to the editor with your changes intact.

Both methods create an enabled trigger named **New Trigger** targeting the selected chain. Check the condition and target before **Save and apply**.

<a id="chain-target"></a>

#### Choosing a target for a trigger or Call Chain

Open the target list and click a chain. You can filter by typing part of a name. A matching folder shows all its chains. Use the numbers next to identical names to tell them apart. This also works for Call Chain inside a loop.

Use ↑/↓ and Enter to select. In the search box, Enter selects the first available match. Pressing Enter to confirm text in an IME does not select a chain.

Press Esc or Tab, or click outside the list to cancel. Clearing the search keeps the current target. To change it, choose another chain directly, then click **Save and apply**.

#### Follow an input to its outputs in Monitor

1. Open **Monitor** (formerly Input Monitor). Opening the tab does not start capture. Under **Capture**, choose both directions, inputs only or outputs only, then click **Start**. Triggers, running chains and MIDI forwarding continue as usual.
2. The timeline shows OSC, MIDI and keyboard inputs and OSC, MIDI, keyboard, OBS and HTTP outputs, newest first. Unmatched inputs appear too. Look for the chain name on action outputs and **Pass Through** on forwarded MIDI events.
3. Use **Show** to narrow the direction and combine filters for type, chain and MIDI input. Filters do not change capture. Events outside the capture scope cannot be recovered later.
4. Open an event and choose **Show Related I/O**. Even if the same OSC message arrived twice, you can see the selected occurrence and the outputs it caused. Click **Related I/O ×** to clear the filter. A successful send or a response from another app does not guarantee that the intended operation took effect.

![Timeline of OSC inputs and chain output](assets/1.5.0/monitor-en.png)

![One input and its related output](assets/1.5.0/related-en.png)

**Keyboard and copying:** Keyboard capture is off by default. Selecting **Include Keyboard** before starting also captures keys pressed in other apps. Avoid typing passwords or other sensitive information. OSC strings appear as received. Choose **Copy Displayed Events**, review the text and press Ctrl+C. This includes matching events beyond the visible area, including keyboard inputs and output summaries if enabled. Expired events are excluded. Ending monitoring does not erase copies made elsewhere.

**Pause** stops new capture. **Resume** continues it. **Clear** removes history and counters without changing the pause state. History holds up to 100 events and 100 KiB across both directions. Each event expires after 60 seconds. Overwritten or missing history alone does not establish that a message was lost in transit.

Monitoring increases CPU usage. Click **End** when done. Monitoring stops after at most 10 minutes, including keyboard capture. Pausing, resuming or clearing does not extend this limit. Ending monitoring or leaving the tab clears history. Trigger detection cannot run at the same time. It listens only for inputs and pauses new trigger starts for up to 60 seconds.

### 2.4 Saving and Applying Changes

**Save and apply** at the bottom of the page applies changes across all tabs, not just the current tab. Applying a configuration stops running Action Chains and disconnects affected manually connected devices. Reconnect them as necessary.

Confirm that **Saved and applied** is displayed before testing your configuration. The saved configuration and the configuration currently in use may differ. See section 10 for the meaning of each status and how to resolve problems.

## 3. Action Chains

<a id="folders"></a>

### Organize your lists

The list counts each top-level action once, including a Loop with several actions inside it. Check **Ignore** or **Restart** in the editor.

1. In **Action Chains** or **Triggers**, choose **+ Folder** above the list. Each list has its own folders, one level deep. Use a unique name of 1–64 characters after trimming spaces.
2. Open **⋯** beside a folder to add a Chain or Trigger directly, rename the folder or delete it. Deleting a folder moves its contents to the end of **Unfiled** in order. Items in a folder are indented.
3. Open **⋯ → Move to folder** beside an item to choose a folder or **Unfiled**. Use **Move up** or **Move down** to reorder rows. Click outside the menu or press Esc to close it.
4. To drag an item, use its left handle. Drop at the solid line to insert it, or on a highlighted folder heading to append it. When dragging a **folder**, point at an expanded heading to insert before it or at its last child to insert after it. For an empty or collapsed folder, use the upper or lower half of the heading.

Collapsing a folder keeps the selection and unsaved edits in the editor. ChainHub saves the open or closed state separately for this Windows user. Organizing items does not change enabled states, trigger matching order, call targets or execution order. **Save and apply** commits membership and order. Even a folder-only change can stop running chains. Finish important runs first.

#### Returning to 1.5.1

1. Before saving new features, exit ChainHub and privately copy the entire `%LOCALAPPDATA%\ChainHub` folder. Record the file names and checksums. A shared chain file cannot restore all settings.
2. Configuration schema version 1 is unchanged, but 1.5.1 cannot load settings with Note On → Off, folders (even empty ones) or a custom unfiled order. Back up the newer settings separately. Do not overwrite a rejected file or remove fields by hand.
3. With both versions closed, restore the previous backup under the same Windows account. Verify the files, open 1.5.1 and check destinations and permissions. Later edits remain in the newer copy only.

### 3.1 Action Types

| Action | Function |
|---|---|
| OSC | Send OSC messages |
| MIDI | Send MIDI messages |
| OBS | Control OBS through OBS WebSocket |
| HTTP Request | Send a request to an app on this PC |
| Wait | Wait for a specified duration |
| Loop | Repeat the enclosed actions a specified number of times |
| Call Chain | Call another Action Chain |
| Keyboard | Send a key combination, control media or release keys |
| Stop Other Chains | Stop other sequences and release all keys held by ChainHub |

Actions are executed from top to bottom. Drag actions or use the arrows to reorder them, and duplicate similar actions to reuse their settings. Before deleting a chain, change or remove all triggers and Call Chain actions that reference it, including disabled triggers.

### 3.2 Wait

The wait time ranges from 1 to 3,600,000 ms (up to one hour). When you enter a valid fixed value, the WebUI also displays its duration in seconds, minutes, or hours.

| Input | Converted duration |
|---:|---|
| 500 ms | 0.5 s |
| 1500 ms | 1.5 s |
| 60000 ms | 1 min |
| 61005 ms | 1 min 1.005 s |
| 3600000 ms | 1 h |

Only the current sequence waits. Other Action Chains can continue running.

The converted duration may not be displayed for an out-of-range value or a duration determined at runtime, such as one taken from an input argument.

![Wait displays 15000 ms as 15 seconds](assets/1.0.0/Q03-en.png)

*A 15-second wait*

### 3.3 Loop

Loop groups actions together and repeats them the specified number of times.

```text
Loop (3 times)
 ├ OSC
 └ Wait 500 ms
Next action
```

In this example, the OSC message is sent and the 500 ms wait is performed three times before execution continues with the next action outside the loop.

The repeat count ranges from 1 to 10,000. Loops can be nested up to eight levels within each chain. Click **Add Action inside Loop** to add an action to the repeated sequence.

### 3.4 Call Chain

Call Chain calls another Action Chain. Use it to reuse a sequence across multiple chains.

You can search by chain or folder name when [choosing the target](#chain-target).

```text
Chain A
 ├ OSC
 ├ Call Chain B
 │   └ OBS
 └ Wait
```

When Chain B finishes, execution returns to the next action in Chain A.

Calls can be nested up to 16 levels. Circular calls are not allowed, such as Chain A calling Chain B, which in turn calls Chain A again.

### 3.5 When a Running Chain Is Triggered Again

| Setting | Behavior |
|---|---|
| Ignore (keep running) | Ignore the new input and continue the current sequence |
| Restart (start over) | Stop the current sequence and start again with the new input |

Ignore also retains the original input values. Restart ends the entire current sequence, including any called chains, before starting again.

This setting applies to the chain started directly by a trigger. The retrigger setting of a chain called through Call Chain is not used. Sequences started by separate triggers may run concurrently, and their relative order is not guaranteed.

### 3.6 Stop Other Chains

**Stop Other Chains** stops other running chains. ChainHub releases all keys it holds, including those held by the current chain. Once release and keyboard synchronization succeed, the current chain continues.

Inside a called chain, the caller also continues.

**Stop All Chains** in the system tray stops every chain and releases all keys held by ChainHub.

Stopping a chain does not undo OSC or MIDI messages that have already been sent or OBS operations that have already been performed.

### 3.7 Share Action Chains

Export an Action Chain to a `.chainhub.json` file to keep a copy, reuse it on another PC or share it with someone else. Import a file you receive and adapt it to your setup.

**Export.** Select the starting chain in **Action Chains**. Choose the up arrow (**Export**) just left of the trash icon. **Import** is above the list. Imported chains and their dependencies go to the end of **Unfiled**. Folder membership, display order and collapsed state are not shared.

Check the root and total count, then choose **Export** to download. This includes unsaved edits. ChainHub follows every Call Chain, including calls inside Loops. A shared target appears once, with all calls preserved. Chains that call the selected chain are excluded.

![Export confirmation for Fade with two Actions](assets/1.1.0/export-en.png)

**Before sharing**, check the file for names, MIDI output labels, OSC addresses, explicit IP addresses and ports, OBS targets and argument values. Text you entered can contain private information. Triggers, device registrations, connection settings, credentials and keyboard output permission are excluded. Keep a separate [backup of your full configuration](#105-updating-backing-up-and-restoring).

**Import.** Select **Import** and open one file. Check the proposed names. If `Fade` already exists, the new copy may be called `Fade (2)`. Importing again creates another independent group. Calls point to the new copies.

![A single chain will be added as Fade (2)](assets/1.1.0/simple-en.png)

In [this example](examples/show.chainhub.json), `Opening` calls `Lights` at two sites: once before the loop and once per iteration. With two iterations, `Lights` runs three times if the sequence completes. Only two definitions are added: `Opening` and `Lights`. Expand **Actions** to review each step.

![Opening and its dependency Lights before assignment](assets/1.1.0/show-en.png)

- **MIDI:** Default outputs follow your default. For each named output, select a registered output or the default. One choice covers all uses of that output. Names are never matched automatically. If a required output is missing, cancel, set it up in **Settings → MIDI**, then retry. A disconnected device may be selectable but cannot send until connected.
- **OSC:** The default uses your settings. **Destination Override** keeps the sender’s IP and port. Check each destination before ticking the confirmation box. Cancel if you do not recognize a destination.
- **OBS and input:** Verify scene names, item IDs and operations such as starting a stream. The file cannot confirm the target exists. Check that your Trigger supplies the required argument positions and types, including those used by called chains. Keyboard Triggers supply no arguments.
- **HTTP:** Check paths, headers, bodies and trigger sources. Assign a local profile and supply excluded text and files. Import clears permission for the affected profile. Review the actions before granting it again.
- **Keyboard:** Review the keys, long holds, Release All and possible triggers. Check both the applied and edited permissions, then tick the acknowledgment box. Adding a chain leaves permission unchanged. If output is already on, review what could run after you save.

![Stage MIDI assigned to Lights and the OSC destination confirmed; MIDI is disabled in this example](assets/1.1.0/assign-en.png)

**Finish.** Choose **Add** to select the new root. Nothing has been saved or started. Review the Actions, add a Trigger if needed, then choose **Save and apply**. This saves all pending edits across tabs. Cancel before adding to leave your edits intact.

**Compatibility.** Both editions read the same files. Switching editions under the same Windows account requires no import. After the Trial time limit you can still edit and share chains, but new starts from triggers remain restricted.

ChainHub chooses the lowest required format across the root, loops and called chains. **Note On → Off** requires v4 (1.6.0 or later). Otherwise, HTTP Request or OBS with Stop chain on failure off requires v3 (1.3.0 or later), Keyboard actions require v2 (1.2.0 or later), and the rest use v1. See [JSON formats and examples](chain-file.md).

**If the file is rejected**, no chains are added. Use a ChainHub export, not `config.json`. For a broken reference, unsupported version or incomplete download, ask for a fresh export. For files over 512 KiB, export a smaller starting chain. Shorten names if numbering makes them too long. If communication fails, check that ChainHub is running and retry.

If Export or a change to key labels has no effect just after leaving Settings, wait for the status check in Settings → MIDI to finish and try again.

## 4. Keyboard

### 4.1 Registering a Hotkey

1. Select the target in **Action Chains**, then open **Triggers → + Trigger**.
2. Check **Include keyboard (up to 60 seconds)** and click **Start Detection**. Input to other apps can be observed. Avoid typing sensitive information.
3. Wait for detection to start, press and release Ctrl + Shift + F8, select the combination and click **Use This Input**.
4. Once normal input resumes, check the key, modifiers, enabled state and target. To enter the combination yourself, choose **Add Trigger → Manual Setup**, switch the type to Keyboard, select the keys and enable the trigger.

Click **Save and apply**. Keyboard output permission is separate. Duplicating a Keyboard trigger or switching to Keyboard disables the new condition. Normal monitoring requires an enabled Keyboard trigger. The capture feature below edits a hotkey in the existing editor separately from Add Trigger detection.

### 4.2 Capturing a Hotkey

1. Click **Capture hotkey**.
2. Click **Start listening for a key**. Within the capture window (up to 30 seconds), hold the modifiers first, then press the main key.
3. Release the main key and check the captured combination.
4. Click **Confirm**.
5. Check whether the trigger is enabled, then save and apply your changes.

Release held keys before capture. Capture temporarily suspends Keyboard triggers and blocks keyboard output. Other triggers and normal typing remain available. Cancel or move focus away to interrupt capture. You can also select keys manually.

### 4.3 Hotkey Matching and Supported Keys

A hotkey starts its chain when the main key and required modifier keys match exactly. Left and right Ctrl, Alt, and Shift are treated the same. Press the modifiers first, then press the main key.

Holding down the main key or changing modifiers while it is held does not start the chain again. Release and press the main key again to trigger another start. The same key combination cannot be assigned to multiple enabled Keyboard triggers.

| Supported keys | Examples |
|---|---|
| Letters and digits | A–Z, top-row 0–9 |
| Function keys | F1–F11, F13–F24 |
| Numeric keypad | Digits, arithmetic operators, decimal point |
| Basic keys | Space, Tab, Enter, Backspace, Esc |
| Navigation and editing keys | Arrow keys, Home, End, Page Up, Page Down, Insert, Delete |

Windows key combinations, modifier-only combinations, F12, IME function keys, keyboard-layout-dependent symbols, lock keys, media keys, power keys, and OS-reserved operations are not supported. Pay attention to NumLock when using the numeric keypad.

Keyboard triggers do not provide input arguments. Referencing OSC or MIDI input arguments in a chain started by a hotkey results in an error.

### 4.4 Using Hotkeys with Other Applications

On the normal Windows desktop, hotkeys work even when another application is in the foreground. ChainHub does not suppress normal key input, so the foreground application also receives those keystrokes.

A hotkey may match while you are entering a password. Avoid single letter keys, frequently used shortcuts, and combinations such as Ctrl + Alt that may conflict with AltGr. Choose a combination you do not normally use.

Hotkeys may not work in certain situations because of OS or application shortcut handling, differences in privileges, the lock screen, secure desktops, or recovery from Modern Standby. If a hotkey does not respond, release all keys and check the detailed Keyboard diagnostics in Diagnostics. If needed, disable the trigger and apply the configuration, then enable it again and apply, or restart ChainHub.

ChainHub does not record normal input or send unmatched keystrokes externally. Key information is not passed to Action Chains as input arguments.

### 4.5 Keyboard output

Add **Keyboard** to a chain. For a single press, try **Key Down/Up** with a key the target app recognizes. Windows sends input to the active app at the time of each event. A focus change can redirect input. ChainHub's own keystrokes do not start Keyboard triggers.

![A 50 ms F13 press](assets/1.2.0/keyboard-en.png)

| Operation | What happens |
|---|---|
| Key Down/Up | Press and release. The next action waits for release. Set 0–86,400,000 ms; 0 adds no delay. A warning appears at 60,000 ms or more. |
| Key Down | Hold the key and modifiers, even after the chain finishes. ChainHub does not generate auto-repeat. |
| Key Up | Specify only the main key to release it, including one held by another chain. |
| Consumer Control | Volume up/down, speaker mute, play/pause, next, previous or stop. Windows and the media session determine the target. |
| Release All | Release all keys held by ChainHub. Chains can press keys again. |

**Permission.** Under **Settings → Keyboard**, select **Allow keyboard output**, then **Save and apply**. Check the permission box in the dialog and choose **Save and apply** again. Output starts off. While off, you can edit, share and release keys, but attempting to send keys stops that run.

Permission survives restarts. When saved and applied settings both allow output, only the usual save confirmation appears. Reapplying saved permission while output is off requires consent. Check triggers and called chains. With OSC **All Interfaces**, network messages can trigger shortcuts. Prefer **Local Only**.

![First save with keyboard output enabled](assets/1.2.0/permission-en.png)

This example starts with settings compatible with older versions. The backup notice appears only when crossing that compatibility boundary.

**Keys and layout.** See [supported keys](keyboard-keys.md). Choose **Key labels** in the key action editor. English defaults to ASCII and Japanese to JIS. A manual choice overrides language changes across actions, restarts and browsers for this Windows user. Reload other tabs to see it. The labels do not change the sent key, Windows layout, IME or Num Lock. F13–F24, media commands and simulated input may be ignored, especially by elevated apps. Ctrl+Alt+Delete, Win+L and Win+U are blocked.

Key Down on a main key held by an earlier Key Down updates its modifiers and owner without sending another press. Key Down/Up on a held key warns and skips that action. A seventh simultaneous main key causes an error. While a timed press is in progress, Key Down and Key Up on that key are also skipped.

**Recovery.** Up to six main keys can be held across chains, including temporary presses. A shared modifier stays down until its last key is released and can affect other typing. Avoid pressing the same physical keys. Use **Emergency key release** under Settings → Keyboard without saving, or **Release All Keys** in the tray. To stop further actions, use **Stop All Chains**. If release is unconfirmed, release physical keys, check the status and retry. Forced termination cannot guarantee release. At Trial expiry, holds from completed chains are released; running chains continue and release remaining keys when they finish.

**Sharing and rollback.** Files with Keyboard actions use v2, v3 or v4. Import leaves keyboard output permission unchanged. Check the actions before adding triggers, especially if output is already on.

Version 1.1.1 and earlier cannot load settings with output enabled or any Keyboard action. Before the first such save, ChainHub backs up the previous configuration. Exit ChainHub, keep a separate copy of `%LOCALAPPDATA%\ChainHub`, then copy the appropriate `config.pre-keyboard.<revision>.bak` to `config.json` in that folder before starting the older version. Later edits will be absent. Older versions may reject `ui-preferences.json` with a layout choice. Set it aside and select the language again.

### 4.6 Send a shortcut from a MIDI pad

Configure a Note On trigger with the pad’s input port, channel and note number. Point it at a chain with a Key Down/Up action, using a shortcut you can safely test in the active app. Review [permission and recovery](#45-keyboard-output) before trying it.

## 5. OSC

### 5.1 Configuring OSC Reception

Go to **Settings → OSC → OSC Receive**.

| Setting | Default |
|---|---|
| Receive mode | Local Only |
| Receive port | UDP 19000 |

To receive OSC from devices other than the local PC, select **All Interfaces**. Since this allows external devices to start ChainHub operations, use this mode only on a trusted network.

Set the sending device or application's OSC destination to the IP address of the PC running ChainHub and the configured receive port. Use individual OSC messages, not OSC bundles.

### 5.2 OSC Trigger

Select OSC before detection, then send Int32 1 to `/studio/fade` after detection starts. **Use This Input** sets Exact Match with the address and every argument in order, including types and values. Switch to Address Only to ignore arguments.

![Detected OSC candidate](assets/1.5.0/detect-en.png)

![Draft and target](assets/1.5.0/trigger-en.png)

Select **OSC** as the trigger type and specify the OSC address and match mode.

| Match mode | Matching condition |
|---|---|
| Address Only | OSC address only |
| Exact Match | Address and argument count, order, types, and values |

For an Exact Match trigger that expects no arguments, remove any unnecessary default arguments. Arguments received using Address Only can also be used by the target chain.

### 5.3 OSC Action

1. Configure the destination under **Settings → OSC → OSC Destination**.
2. Add an **OSC** action to an Action Chain.
3. Specify the OSC address and any required arguments.

The default destination is `127.0.0.1:9000`.

| Argument type | Value |
|---|---|
| Int32 | Integer |
| Float32 | Floating-point number |
| Bool | true / false |
| String | Text |

An OSC action can have zero or more arguments, and you can reorder them. To use a different destination for a particular action, select **Destination Override (this Action only)** and specify the IPv4 address and port.

Avoid accidentally sending messages back to ChainHub's own OSC receive endpoint. With UDP, successful sending does not guarantee successful reception or processing by the receiving application.

### 5.4 VRChat OSC Address Catalog

OSC actions include a catalog of VRChat OSC addresses. You can search by function name or address without needing to remember the address yourself.

1. Click **Select from list** in the OSC action.
2. Enter a term such as `Jump` in the search field.
3. Click the desired suggestion. If prompted, review the argument settings and choose how to apply the suggestion.
4. Check the address and argument settings.

The catalog supports Japanese and English and contains 112 entries across 11 categories. Available operations also depend on VRChat settings, the world, and the client's current state. This does not guarantee that every entry has been verified in the actual application.

See the Quick Start for the VRChat jump example.

![Search results for Jump and the suggested argument in Select from list](assets/1.0.0/Q07-en.png)

*Finding a VRChat OSC address*

## 6. MIDI

### 6.1 Registering MIDI Devices

Connect USB MIDI devices to your PC and pair Bluetooth LE MIDI devices in Windows before configuring them in ChainHub.

1. Open **Settings → MIDI**.
2. Click **Add input** or **Add output**.
3. Find available ports if necessary and select the desired port.
4. Click **Add**.
5. Configure the registration and **Default MIDI output** as needed.
6. Check **Enable MIDI**, then save and apply your changes.
7. Click **Refresh connection status** and check that the device is connected.

You can register up to 16 MIDI inputs and 16 MIDI outputs. Registering a device and connecting to it are separate operations. Changes to registrations and the default output take effect when you save and apply them.

In a MIDI action, you can use the default output or select a registered output device individually.

![Selecting the main DMK25Pro input](assets/1.3.0/midi-en.png)

**Multiple ports.** On a DMK25Pro, register `DONNER DMK25Pro` for the fader and `MIDIIN2 (DONNER DMK25Pro)` for DAW controls. Select the input per trigger and configure Pass Through per input. Check the extra details for identical names. List order and group numbers alone cannot identify a device.

### 6.2 Automatic and Manual Connection

Automatic connection is used when a connected device can be uniquely identified as the same device that was registered previously. If a Bluetooth device's identifying information changes, for example, automatic reconnection may not be possible.

On supported USB devices, ChainHub reconnects only to the original port when it can verify its identity. Older registrations are not upgraded automatically. Reselect the port if identification changes. Manual and new multiport registrations cannot coexist in the same direction. A trigger using a manual input or one awaiting reselection prevents saving HTTP permission for that route.

For manually connected devices, search for and select the port again after restarting ChainHub or disconnecting the device. Selecting the port again through **Edit registration** retains existing references from triggers and actions.

Follow the same steps if prompted to select a port again on first use. Registrations that are not selected again can be saved in a dormant state. During the initial migration, the original configuration is backed up as `config.pre-4.1.*.bak`.

### 6.3 MIDI Trigger

Choose a registered MIDI input before starting detection, then move a fader. Select the Control Change event and check the input, channel and controller number. The variable value is set to Any.

Select **MIDI** as the trigger type, then specify the input device and message type. Set the matching condition for each field as follows.

| Condition | Behavior |
|---|---|
| Any | Any value |
| Exact | Matches the specified value |
| Range | Within the specified range, including both endpoints |

The Action Chain starts when all conditions match. If one MIDI input matches multiple conditions for the same chain start, only one start request is made.

### 6.4 Supported MIDI Messages

Input arguments have the Int32 type. The first argument for every message is the channel (1–16).

| Message | Argument #2 | Argument #3 |
|---|---|---|
| Note On | Note | Velocity |
| Note Off | Note | Release Velocity |
| Polyphonic Key Pressure | Note | Pressure |
| Control Change | Controller | Value |
| Program Change | Program | — |
| Channel Pressure | Pressure | — |
| Pitch Bend | -8192 to 8191 | — |

Except for Pitch Bend, the second and third arguments range from 0 to 127. In MIDI actions, the send-only option **Note On → Off** appears immediately after **Note Off**. The editor explains the hold time. Expand the notes to see what happens if you stop the chain.

A Note On with velocity 0 is matched as a Note Off by triggers. Pass Through, however, retains the received message format, and an explicitly configured Note On action sends the specified format.

#### Hold a MIDI note

In a MIDI action, choose **Message → Note On → Off** and select the default or a specific output. Try Channel 1, Note 60, Velocity 90 and **Hold Time** 500 ms. Channel (1–16), Note (0–127) and On Velocity (1–127) accept fixed or mapped values. Type a fixed whole number from 0 to 86,400,000 ms for Hold Time. The default of 0 adds no wait. Off Velocity is always 0.

Timing starts when the local Note On send succeeds. ChainHub sends Note Off on the same channel and note. Queuing can extend the interval. Other chains and forwarding continue during the hold and can interfere if they use the same note and channel. The next action waits for a successful Note Off. A failed or unknown send result stops the entire calling sequence.

**Ignore** keeps the original hold. **Restart** or a stop command cuts the affected hold short. After a confirmed Note On, ChainHub attempts release while the original output connection is valid. Reapplying settings, switching configurations or exiting leaves only a limited time to do so. ChainHub never carries the release over to a new connection. Local success cannot guarantee reception, sound or silence. Trial limits new runs after 60 minutes; accepted holds and releases, forwarding and editing continue.

### 6.5 MIDI Pass Through

MIDI Pass Through forwards MIDI messages received from an input device to a selected output device. It operates independently of Action Chain execution.

| Setting | Behavior |
|---|---|
| Off | Do not forward messages |
| Full Pass Through | Forward supported MIDI messages in their original format |
| Filtered Pass Through | Forward messages except those matching an enabled MIDI trigger |

For example, register CC 7 on channel 1 as a trigger for OBS volume control and select Filtered Pass Through. CC 7 is not forwarded, while messages that do not match the trigger, such as CC 8, can be forwarded to another application.

Filtered Pass Through continues to suppress matching messages even when a chain is not restarted because of Ignore, its execution fails, or the Trial time limit has expired. Disabling the trigger removes the suppression associated with that trigger.

MIDI actions and Pass Through share the send queue for the same output. Configure your connections to avoid MIDI messages looping back to ChainHub directly or through other applications. Detectable loops are rejected, but loops through external applications cannot always be detected. SysEx forwarding is not supported.

## 7. Virtual MIDI Ports (Loopback)

### 7.1 What Are Virtual MIDI Ports?

Virtual MIDI ports connect ChainHub with another application on the same PC via MIDI. If you only use physical MIDI devices, you do not need to create them.

```text
ChainHub                       External application
ChainHubInternal output   →    ChainHubExternal input
```

### 7.2 Creating Virtual Ports

Create virtual MIDI ports when you want ChainHub to send MIDI messages to music production software (a DAW) or another MIDI-capable application on the same PC. They let actions and MIDI Pass Through deliver MIDI messages to other applications without using physical MIDI hardware. If you only use physical MIDI devices or existing MIDI ports, you do not need to create new ones.

Virtual port management requires compatible Windows MIDI Services Tools. Follow the installation instructions on the [official distribution page](https://github.com/microsoft/MIDI/releases). You do not need these tools for ordinary MIDI input and output.

Before proceeding, make sure other MIDI applications are not using the relevant ports and close any other WebUI editing sessions. Other tools must not manage the same ports at the same time.

1. Open **Settings → MIDI** and find **Virtual MIDI ports (Loopback)** near the bottom of the page.
2. Click **Check again** if necessary.
3. Click **Create virtual ports**.
4. Verify that the ports have been created.
5. Check the ChainHubInternal output registration, make sure MIDI is enabled, then save and apply your changes.

This creates the ChainHubInternal and ChainHubExternal pair. When possible, ChainHub adds ChainHubInternal as an output and proposes it as the default if none is set. Existing registrations and the default output are not unnecessarily replaced. No input is added automatically. If needed, click **Set up Internal output**.

To receive messages from ChainHub in another application, select ChainHubExternal as the MIDI input in that application.

### 7.3 Creating Ports vs. Saving Configuration

Creating or deleting virtual ports, or removing only the management record, takes effect immediately in Windows or in ChainHub's management information. Changes to output registrations and the default output take effect when you save and apply them.

Discarding unsaved WebUI edits does not undo a created port pair or its management records.

### 7.4 Behavior After Restarting

Virtual ports remain after exiting ChainHub, but they are not guaranteed to persist across a Windows restart.

ChainHub reuses the pair that it created and manages during normal startup. If the ports are missing, ChainHub checks its previous management information and the current Windows state, and recreates the pair only when it can determine that it is safe to do so.

ChainHub does not take ownership of a different port or update references merely because its name matches. Ports created externally can be registered as ordinary MIDI devices, but copying a configuration file alone does not bring them under ChainHub's management.

Recreation is attempted at most once during normal startup. ChainHub does not create ports during configuration application or periodic retries. Ports whose management has been removed are not automatically recreated.

If Windows is still restoring devices, only one endpoint is found, or the current state cannot be verified, ChainHub defers the operation. Wait for Windows to finish restoring devices, then check again. A virtual port management failure does not prevent ordinary MIDI functions from being used.

### 7.5 Deleting Ports or Removing Management

Follow these steps to delete the `ChainHubInternal` and `ChainHubExternal` pair created by ChainHub. Removing the device registrations in ChainHub leaves the virtual ports in Windows until step 4.

1. **Update actions and triggers that use either port**
   - In **Action Chains**, delete each action that specifies either port under **MIDI output**, or select a different output device.
   - In **Triggers**, delete each trigger that specifies either port under **MIDI input device**, or select a different input device.
   - In **Settings → MIDI**, if **Default MIDI output** points to either port, select another output. If no actions use the default output, you can select **Not configured**. If **Forward to** in Pass Through points to either port, change the destination or set Pass Through to **Off**.
   - Click **Save and apply** after making changes.

2. **Remove the MIDI input and output registrations**

   In **Settings → MIDI**, check both **Input** and **Output**. For each entry that uses either port, open **Edit registration** and click **Remove registration**. Once you have removed all registrations for the pair, click **Save and apply** again.

3. **Close other apps using the ports**

   Close any apps using either port, such as VRChat, or disconnect them from the ports. Confirm that the ports have been released and close any other ChainHub configuration screens.

4. **Delete the virtual ports**

   Near the bottom of **Settings → MIDI**, click **Delete virtual ports…** under **Virtual MIDI ports (Loopback)**. If the button is missing, click **Check again** on the right of that section and wait for the status to update. Once the button appears, click it. In the confirmation dialog, check the port pair and the impact on other apps and users, then confirm deletion.

If the ports are already missing and ChainHub retains only their management information, select **Remove management record** once the required safety checks are satisfied. This operation does not delete any Windows ports.

If ports are in use, quarantined, or their ownership is uncertain, defer the operation and use **Check again** to review their state. Do not edit `loopback-management.json` directly. If the outcome is unknown, use **Check again** instead of repeating the operation.

## 8. OBS WebSocket

### 8.1 Connecting to OBS

Enable the WebSocket v5 (RPC 1) server in OBS.

1. Open **Settings → OBS** in ChainHub.
2. Check **Enable OBS**.
3. Enter the IPv4 address and port. For OBS on the same PC, the usual destination is `127.0.0.1:4455`.
4. If a password is required, enter it using **Set / Change**.
5. Click **Test connection with these settings**.
6. Save and apply your changes, then confirm that **Connected** is displayed.

A connection test does not save your configuration. The connection uses `ws://`, so use it on the same PC or a trusted LAN.

Passwords are protected using the Windows user-specific Data Protection API (DPAPI). You can keep, change, or remove the password. If previously saved credentials cannot be used, enter them again.

### 8.2 OBS Action

Add an **OBS** action to an Action Chain, then select the operation and target. Use **Fetch list** to get suggestions, or enter the target's exact name or required item ID when necessary. See [section 11](#11-http-request-and-vlc) for failure handling.

| Category | Operations |
|---|---|
| Program Scene | Switch program scene |
| Scene Item | Show, hide, or toggle items in scenes or groups |
| Audio | Mute, unmute, toggle mute, absolute or relative volume |
| Media | Restart, Stop, Pause, Play, Next, Previous |
| Streaming | Start or stop streaming |
| Recording | Start, stop, pause, or resume recording |
| Virtual Camera | Start, stop, or toggle the virtual camera |
| Replay Buffer | Start, stop, toggle, or save a replay |

Available targets and required OBS states vary by operation. Suggestions may include inputs that do not have audio.

Before repeating a Toggle operation or an operation whose outcome is unknown, check the actual state in OBS. Before using operations such as starting a stream or recording, make sure the intended target and state are correct.

## 9. Value Settings and Examples

### 9.1 Fixed Values and Input Arguments

You can enter a fixed value for an action field. In supported fields, click **(x)** and select **Input Argument**.

Input arguments let you reuse values received by a trigger in your actions. Argument numbering starts at 1. The original trigger's arguments are also available in chains called through Call Chain.

In supported fields within a Loop, select **Loop Index** to use the current iteration number, starting at 1. In nested loops, the innermost loop's index is used. The index is not passed to chains called through Call Chain.

Missing arguments, incompatible types, or invalid values may stop subsequent actions from running. Keyboard triggers do not provide input arguments.

### 9.2 Value Conversion

| Conversion | Purpose |
|---|---|
| Cast | Convert between supported data types |
| Linear | Map a numeric range to a different range |
| Bool | Determine true or false based on a nonzero value or a configured threshold |

Without a conversion, the input type must match the destination type.

For Linear conversion, when an input is outside the specified range, select Error to reject it or Clamp to limit it to the nearest endpoint. With Error, the Action does not run and the entire Chain execution ends, including any calling Chains.

Enter a test value in **Sample input** and check the preview. Click **Confirm**, then save and apply your changes.

### 9.3 Example: Control OBS Volume with a MIDI Fader

Convert CC 7 values (0–127) from a MIDI controller fader to an OBS volume range of -60 to 0 dB. This example uses an audio input named `Mic`. Change the name to match your own OBS configuration.

**MIDI Trigger**

| Field | Setting |
|---|---|
| Message | Control Change |
| Channel | 1 |
| Controller | 7 |
| Value | Any |

**OBS Action**

| Field | Setting |
|---|---|
| Operation | Volume · Absolute |
| Target | Mic |
| Value source | Input Argument #3 |
| Value conversion | Linear |
| Input range | Int32 0–127 |
| Output range | Float32 -60 to 0 dB |
| Out-of-range behavior | Clamp |

Enter 0 and 127 as sample inputs and verify that they convert to -60 dB and 0 dB, respectively. Enable the trigger, then save and apply your changes. With your monitoring volume at a safe level, move the fader and check the volume in OBS.

![Linear conversion of argument 3 from 0–127 to −60–0 dB with Clamp](assets/1.0.0/G04-en.png)

*Mapping a MIDI fader to OBS volume*

### 9.4 Example: Switch OBS Scenes with OSC

1. Create a scene named `Main` in OBS.
2. Add an OBS action to a chain, select **Switch program scene**, and specify Main.
3. Create an OSC trigger with the address `/show/main`, the Exact Match mode, and no arguments.
4. Select the target chain, enable the trigger, and save and apply your changes.
5. Send `/show/main` from an OSC sending application to ChainHub's receive port (19000 by default).

Verify that the Program scene has changed in OBS.

### 9.5 Example: Send MIDI from an OSC Input

Configure an OSC trigger with the address `/cue` (Exact Match, no arguments). Configure a MIDI action with Program Change, Channel 1, and Program 2. Select the MIDI output you intend to use, enable the trigger, then save and apply your changes.

When `/cue` is received from the sending application, a Program Change message is sent to the specified MIDI output. Verify the result on the receiving device or application.

### 9.6 Example: Integrate VRChat with OBS

You can combine the VRChat jump example from the Quick Start with an OBS scene change or other actions in the same Action Chain. Use **Select from list** to simplify the configuration of VRChat OSC actions.

First verify the connection and settings for each application, then arrange the appropriate actions in the required order.

![VRChat Jump: Int32 1, a 500 ms wait, then Int32 0](assets/1.0.0/Q08-en.png)

*Pressing and releasing Jump*

## 10. Configuration Management and Troubleshooting

### 10.1 Save and Apply Status

| Display | Meaning and next steps |
|---|---|
| No changes | There are no changes to save |
| Unsaved changes | Use Save and apply to apply your changes |
| Saving and applying | Wait for the operation to finish |
| Applying | The saved configuration is being applied |
| Saved and applied | Saving and applying both completed |
| Applied | The configuration has been successfully applied |
| Saved, not applied | The configuration is saved but is not in use |
| Saved, not applied · Could not apply the configuration | Saving succeeded but applying failed |
| Save failed · Not applied | Saving failed and the new configuration was not applied |
| Could not apply the configuration · Not applied | The configuration could not be applied |
| Save and apply outcome unknown | Check the current configuration and status before trying again |
| Apply outcome unknown | The outcome of reapplying the saved configuration is unknown |
| Configuration conflict | The changes conflict with another configuration update |

Check the save and apply outcomes separately. Even when saving succeeds, applying can fail because of a port conflict or another issue. Resolve the cause, then use **Reapply saved configuration** or **Reload Configuration** in the system tray menu.

To enable saved keyboard output that is currently off, use **Reapply saved configuration** in the WebUI and confirm permission.

If the outcome is unknown, do not repeat the operation. Once communication recovers, select **Check current status**.

If the check fails, verify the connection and check the status again. You cannot save and apply changes or reapply the saved configuration until you successfully fetch the configuration.

Checking the status alone does not tell you whether the previous operation succeeded. Make a note of your unsaved changes, select **Fetch configuration**, then re-enter any changes you still need.

Fetching the configuration discards unsaved changes across all tabs.

If a configuration conflict occurs, make a note of your edits before using **Fetch configuration**, then enter your changes again. **Discard changes** discards unsaved edits across all tabs.

![Saved and applied status](assets/1.0.0/Q05-en.png)

*Confirmation after saving*

### 10.2 System Tray

| Menu | Function |
|---|---|
| Status Details | View detailed operating status |
| Open WebUI | Open the configuration interface |
| Reload Configuration | Reload and apply the saved configuration |
| Open Configuration Folder | Open the configuration folder |
| Open Log Folder | Open the log folder |
| Release All Keys | Release held keys without stopping chains |
| Stop All Chains | Stop all running Action Chains and release held keys |
| Exit | Quit ChainHub |

When the configuration is applied using Reload Configuration, running chains stop. Applying a configuration, reloading or exiting normally releases keys held by ChainHub, including holds from completed chains.

![Status Details shows active: 1 while one chain is running](assets/1.0.0/Q06.png)

*Checking how many chains are running*

### 10.3 Startup

Use **Settings → General → Startup** to launch ChainHub automatically when the current Windows user signs in. Startup is not registered by default.

- **Register this executable**: Register the current executable
- **Switch to this executable…**: Change the registered executable
- **Unregister**: Remove the startup registration
- **Check again**: Refresh the registration status

These operations take effect immediately, separately from saving the main configuration. Check the registered path when moving ChainHub, switching editions, or updating. ChainHub prevents unintended changes to a registration owned by a different executable, so changes are not allowed when ownership does not match.

Windows may delay or disable the startup operation. Remove the registration before deleting ChainHub.

### 10.4 Configuration and Log Locations

`%LOCALAPPDATA%\ChainHub`

| File or folder | Purpose |
|---|---|
| config.json | Action Chains, triggers, and other settings |
| ui-preferences.json | WebUI language and key labels |
| loopback-management.json | Virtual MIDI port management records |
| logs/ | Operational logs |

You can open these locations from the system tray menu. We recommend using the WebUI rather than editing configuration files directly. Before sharing logs or configurations, check device names, input values, and connection details, and remove personal or confidential information. Do not share the WebUI access URL.

### 10.5 Updating, Backing Up, and Restoring

1. Select **Open Configuration Folder** to open the storage location.
2. Quit ChainHub using **Exit**.
3. Keep a backup of the old executable and configuration folder in a secure location.
4. Put the newly built `chainhub.exe` in a separate folder or extract the entire new distribution ZIP there.
5. Launch the new executable and check your configuration, startup registration, and MIDI and OBS connection status.

Run only one edition at a time.

Versions through 1.2.1 cannot read settings with HTTP, OBS with Stop chain on failure off or the new USB MIDI port identity. Before the first incompatible save, HTTP and multiport changes create separate backups (`config.pre-http.*.bak` and `config.pre-midi-group.*.bak`). Keep a copy of the current settings. Restore a `config.json` compatible with the older version; the latest backup may already include incompatible changes. Review HTTP credentials and permissions.

To roll back, exit ChainHub and restore the matching old executable and configuration. However, do not overwrite current virtual MIDI port management records with an outdated backup. If the management state or device identity is uncertain, check the actual port state before taking further action. Check your OBS credentials as well.

If the global Keyboard setting in a previous configuration was disabled but individual Keyboard triggers were enabled, those individual triggers will be active in the current version. The old global switch is no longer used, so disable any triggers you do not need.

If you used keyboard output, see [compatibility and rollback](#45-keyboard-output).

### 10.6 Troubleshooting

| Symptom | What to check |
|---|---|
| ChainHub does not start | x64 runtime, supported Windows environment, hidden system tray icons |
| WebUI does not open | Whether ChainHub is running; use Open WebUI from the tray |
| Trigger does not start a chain | Enabled state, save and apply outcome, input conditions, target chain, remaining Trial time |
| Keyboard does not respond | Key combination, releasing all keys, conflicts with other applications, detailed diagnostics |
| OSC does not respond | Address, arguments, ports, receive mode, OSC settings in the other application |
| MIDI cannot connect | Device detection in Windows, registered port, MIDI enabled state, connection status |
| OBS cannot connect | WebSocket settings, IP address and port, password, save and apply outcome |
| Virtual ports cannot be created | Compatible services and tools, Windows port state, use of other tools |
| Save outcome is unknown | Check current state after communication recovers; Diagnostics |

A waiting status may be normal if the device has not yet connected. If status information has not been retrieved, wait a short time and refresh it. For a port marked Quarantined, stop using it and check whether it has been released.

If OBS connection retries have stopped because of an authentication failure or similar issue, correct the credentials and reapply the configuration. If the outcome of a send or operation is unknown, check the receiving application's state before trying again.

### 10.7 Diagnostics and Logs

Use **Status details** at the top of the WebUI or **Settings → Diagnostics** to check the current state. If necessary, use **Open Log Folder** from the system tray menu to inspect the logs.

Use the Normal log level for everyday operation. Switch to Debug only when investigating an issue and return to Normal when finished.

If the WebUI authentication is no longer valid, reopen it using **Open WebUI** from the system tray.

Operation is not guaranteed for every Windows environment, every external device or application, or every extended period of continuous use.

---

For license information, see [LICENSE](../LICENSE) and the [Third-Party Notices](../THIRD-PARTY-NOTICES.md).

## 11. HTTP Request and VLC

### 11.1 Add a profile

HTTP Request sends a request to an app running on this PC. HTTP starts off. This example uses a MIDI fader to control playback volume in VLC.

1. In VLC’s advanced preferences, enable the Web interface, set a Lua HTTP password and restart VLC. Restrict access to this PC. ChainHub’s destination limit does not restrict who can connect to VLC.
2. In **Settings → HTTP**, enable HTTP and add a profile. Name it `VLC` and enter `http://127.0.0.1:8080`. Match the port to VLC. Use `http` or `https` with `127.0.0.1` and an explicit port. ChainHub’s own management port is reserved.
3. Choose Basic, leave the username blank and use **Set / Change** to enter the VLC password. **Test connection with these settings** checks TCP/TLS only. It does not authenticate, perform an action, save changes or grant permission.

![VLC profile with Basic authentication and permission still off](assets/1.3.0/profile-en.png)

Choose no authentication, Basic, Bearer or API Key. Windows protects saved credentials for the current user. Select **Keep saved credentials** to leave them unchanged. Re-enter or remove credentials when changing the URL or authentication settings. Plain HTTP does not encrypt credentials in transit. Check which app owns the port and which inputs, including OSC, can trigger a request.

### 11.2 Control volume with a MIDI fader

1. Register the fader input under [MIDI](#6-midi). In **Action Chains**, create `VLC Volume` and select **Restart**.
2. Add **HTTP Request**, select the `VLC` profile and choose **Select from list** → **VLC media player** → **Set volume**. Select **MIDI fader**.
3. In **Triggers**, select the MIDI input and `VLC Volume`. For a DMK25Pro, match Control Change, channel 1, controller 7 and any value. Input argument 3 maps 0–127 to 0–100% volume.
4. In **Settings → HTTP**, select **Allow requests to this profile** below the profile heading. Choose **Save and apply**, review the triggers and operations, then **Allow and save**. Changes to a profile, credentials, actions or trigger routes may require confirmation again.
5. Start playback in VLC with audio output active at a low volume. Move the fader slowly and check the volume in VLC.

![MIDI fader using input argument 3 and a range of 0–127](assets/1.3.0/volume-en.png)

The catalog includes play, stop, pause, resume, next, previous, seek, open a file and set volume. Selecting the same operation preserves your input. Review changes before replacing an operation.

### 11.3 Custom requests and failure handling

Choose GET, POST, PUT, PATCH or DELETE. Set the path, query, additional headers and optional JSON or text body. GET cannot have a body. Query values, JSON values and text bodies accept fixed values, input arguments and Loop Index. The volume example uses GET `/requests/status.json` with `command=volume`. A single Linear conversion maps argument 3 to an Int32 `val` from 0 to 256. Input 64 gives 129; a fixed 50% gives 128.

The timeout is 100–10000 ms (default 3000 ms). A 2xx response with a completely read body counts as HTTP success. Check the actual result in the app. The body is not passed to later actions. ChainHub does not follow redirects or retry automatically.

**Stop chain on failure** defaults to on for HTTP Request and OBS. Failure stops the sequence, including callers. Turn it off to continue after ordinary communication failures or rejected operations. Missing permission, certificate errors and invalid values still stop execution. Stopping cannot undo an operation that has already reached the app.

Up to four requests can occupy slots, including those being cleaned up. Busy means the request was not sent. Ignore discards new triggers while the chain runs. Even with Restart, intermediate values or the final value may be missed. Reduce the input rate and check **Settings → Diagnostics** and the receiving app.
