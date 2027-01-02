# ChainHub — Quick Start

[日本語](Quick-Start.ja.md) · [User Guide (online)](https://github.com/shimez/ChainHub/blob/main/docs/user-guide.md)

In steps 1–7, you'll use a hotkey to start a chain that waits 15 seconds. You don't need external devices or keyboard output permission. Upgrading? Read step 11 first.

If you don't have `chainhub.exe` yet, the [project overview on GitHub](https://github.com/shimez/ChainHub) explains how to build it yourself or get a prebuilt copy.

## 1. System Requirements and Prerequisites

- Windows 11 (64-bit, x64)
- Microsoft Visual C++ Redistributable v14 (latest version, x64)

Before launching ChainHub, download and install the following file:

**[vc_redist.x64.exe (Official Microsoft Download)](https://aka.ms/vc14/vc_redist.x64.exe)**

ChainHub requires the x64 version. You do not need to install the x86 or ARM64 versions in addition.

If a compatible version is already installed, you can skip this step.

Installing the runtime may require administrator privileges, but ChainHub itself runs with standard user permissions.

If the runtime is missing or outdated, ChainHub may fail to start.

Windows MIDI Services Tools are required only for managing virtual MIDI ports. You do not need them for normal use.

The prebuilt 1.6.1 executable (`chainhub.exe`) is unsigned. Verify where it came from before running it.

Before saving folders, a custom list order or MIDI Note On → Off, exit ChainHub and back up `%LOCALAPPDATA%\ChainHub` privately. Version 1.5.1 cannot load settings that use these features.

## 2. Launch ChainHub

ChainHub connects to GitHub to check for updates when you open the WebUI or select **Check now** in About. A dot on About indicates an available update. Open About to read the release notes and get the new version from BOOTH. ChainHub does not check on a schedule or download or install updates automatically.

1. If you built ChainHub yourself, open the output folder for your edition. If you have a prebuilt ZIP, extract the entire archive and open the resulting folder.
2. Double-click `chainhub.exe`.
3. The ChainHub icon will appear in the Windows system tray.
4. Double-click the ChainHub icon, or right-click it and select **Open WebUI**.

The ChainHub configuration interface will open in your browser.

If you cannot find the ChainHub icon, check the hidden icons in the system tray.

## 3. Select Your Language

Use the globe icon in the upper-right corner of the WebUI to switch between Japanese and English.

Your language and any key labels you select persist across restarts and are shared by both editions and all browsers for this Windows user.

The following instructions assume that English is selected.

## 4. Create Your First Action Chain

Let's create an Action Chain that waits for 15 seconds without requiring any external devices or applications.

1. Open the **Action Chains** tab.
2. Click **+ Chain** above the list.
3. Name the chain `Pause`.
4. Click **Add Action** and select **Wait**.
5. Enter `15000` as the wait time.
6. Confirm that the displayed duration is 15 seconds, then click **Done editing**.

You have created an Action Chain that waits for 15 seconds.

You can also combine multiple actions in a single Action Chain.

## 5. Add a Keyboard Trigger

Configure a keyboard shortcut to start your Action Chain.

1. Select the target in **Action Chains** and click **Add Trigger** at the bottom of the editor. You can also use **Triggers → + Trigger**.
2. Check **Include keyboard (up to 60 seconds)** and click **Start Detection**. Input to other apps can be observed. Avoid typing sensitive information.
3. Wait for detection to start, press and release Ctrl + Shift + F8, select the combination and click **Use This Input**.
4. Once normal input resumes, check the key, modifiers, enabled state and target. To enter the combination yourself, choose **Add Trigger → Manual Setup**, switch the type to Keyboard, select the keys and enable the trigger.

Check that the target is `Pause`.

Detection pauses new starts from all triggers. Running chains and MIDI passthrough continue. OSC messages may be discarded during resynchronization. Check that normal input has resumed before sending again. Adding a trigger alone does not save, apply or run it.

**Using other inputs**

- Select OSC before detection, then send Int32 1 to `/studio/fade` after detection starts. **Use This Input** sets Exact Match with the address and every argument in order, including types and values. Switch to Address Only to ignore arguments.
- Choose a registered MIDI input before starting detection, then move a fader. Select the Control Change event and check the input, channel and controller number. The variable value is set to Any.

Choose **Monitor → Start** to see inputs and outputs in time order, including unmatched inputs. Chains and MIDI forwarding continue. Open an event and choose **Show Related I/O** to follow one input. Monitoring increases CPU usage. Click **End** when done, or monitoring will stop automatically after 10 minutes.

Keyboard capture is off by default. **Include Keyboard** also captures keys pressed in other apps. Avoid sensitive input and check the contents before copying. Trigger detection is a separate mode that pauses new trigger starts for up to 60 seconds.

In this example, Ctrl + Shift + F8 will start the Action Chain. Other apps still receive the shortcut. Pick a different combination if it conflicts.

## 6. Save and Apply Your Configuration

1. Click **Save and apply** at the bottom of the page.
2. Review the confirmation dialog and click **Save and apply**.
3. Confirm that **Saved and applied** is displayed.

Saving and applying affects changes across all tabs.

Applying a configuration stops any running Action Chains.

## 7. Run Your Action Chain

Make sure no other Action Chains are running before trying this example.

1. Press and release Ctrl + Shift + F8.
2. Right-click the ChainHub icon in the system tray.
3. Open **Status Details**.
4. Confirm that `active: 1` is displayed.
5. After 15 seconds, reopen Status Details and confirm that it has returned to `active: 0`.

You have successfully started an Action Chain using a keyboard shortcut.

This example only waits. It does not send OSC or MIDI messages or control other applications.

When you have finished testing, disable the test trigger, then save and apply your changes.

## 8. Choose a next step (optional)

Try any of these three examples independently. Sharing chains and sending keys do not require VRChat.

### Send OSC to VRChat

If you use VRChat, try combining several actions to make your avatar jump.

#### Before You Begin

- Launch VRChat and enable OSC.
- Enter a world where jumping is permitted.
- Set ChainHub's OSC destination to `127.0.0.1:9000` (when VRChat runs on the same PC with its default OSC settings).

#### Create an Action Chain

1. Create an Action Chain named `VRChat Jump`.
2. Add an OSC action.
3. Click **Select from list** in the OSC Address field.
4. Search for `Jump`, then select `/input/Jump` and apply the suggestion.
5. Set the argument type to Int32 and its value to `1`.
6. Add a Wait action and set its duration to `500` ms.
7. Add another OSC action and select `/input/Jump` in the same way.
8. Set the argument type to Int32 and its value to `0`.

Your Action Chain should look like this:

| Order | Action | Settings |
|---|---|---|
| 1 | OSC | `/input/Jump`, Int32, 1 |
| 2 | Wait | 500 ms (0.5 s) |
| 3 | OSC | `/input/Jump`, Int32, 0 |

This simulates pressing the jump button, waiting for half a second, and releasing it.

ChainHub includes a built-in OSC address catalog for VRChat. Use **Select from list** to search by operation name without having to remember OSC addresses.

#### Add a Trigger

Add a Keyboard trigger and assign an available hotkey to `VRChat Jump`. Use the chain's Ignore (keep running) retrigger setting.

Enable the trigger, then save and apply your changes.

Press the hotkey in VRChat and check that your avatar jumps.

This is how ChainHub lets you combine several actions and execute them from a single input.

*Note: If the chain is stopped midway, the final 0 may not be sent. If this happens, send 0 to `/input/Jump` to release the input.*

### Share an Action Chain

Save a sequence as a file to keep for later, reuse on another PC or send to someone else. If someone sent you a file, start at step 2.

1. In **Action Chains**, select a chain and choose **Export** to the left of the trash icon. Check the names, OSC destinations and arguments, then confirm the download. The file includes unsaved edits and all chains called through Call Chain, even inside loops.
2. In **Action Chains**, choose **Import** above the list and open the `.chainhub.json` file. Reassign individual MIDI outputs, confirm OSC overrides and review OBS actions and input arguments. For keyboard actions, review the keys and current permission and tick the acknowledgment box.
3. Choose **Add**. The copies are independent and unsaved. Duplicate names get a number such as `(2)`. Set up a Trigger if needed, then choose **Save and apply**.

Exports omit folders, display order, triggers, device registrations, connection settings, credentials and permissions. ChainHub checks the entire chain, including loops and called chains. MIDI Note On → Off requires v4 (1.6.0 or later). Otherwise, HTTP Request or OBS with Stop chain on failure off requires v3 (1.3.0 or later), Keyboard actions require v2 (1.2.0 or later), and the rest use v1.

### Send a key to the active app

1. In **Action Chains**, create a chain and choose **Add Action → Keyboard**. Select **Key Down/Up**, a shortcut you can safely test in your app, and a hold time (for example, 50 ms). JIS and ASCII only change the labels.
2. Follow [step 5](#5-add-a-keyboard-trigger) to create a trigger. Select the Action Chain containing the Keyboard action from step 1 as the target and check **Enable this Trigger**. Review any other triggers that can start this chain. **All Interfaces** allows OSC from the network to trigger keystrokes. Keep **Local Only** unless you need remote control.
3. Under **Settings → Keyboard**, select **Allow keyboard output** and choose **Save and apply**. Check the permission box in the dialog, then choose **Save and apply** again. Output starts off. Permission persists across restarts, so review later edits before saving.
4. Activate the intended app before triggering the chain. **Key Down** can stay held after the chain ends. Pair it with **Key Up**. Use **Release All Keys** in the tray for emergency release. Chains can press keys again.

### USB MIDI and HTTP Request

For multiple USB MIDI ports or VLC on this PC, see sections 6 and 11 of the [User Guide](https://github.com/shimez/ChainHub/blob/main/docs/user-guide.md). HTTP starts off. After importing, assign a profile and review the actions before allowing requests.

## 9. Stop or Exit ChainHub

Right-click the ChainHub system tray icon to access the following options:

| Menu | Function |
|---|---|
| Open WebUI | Open the configuration interface |
| Status Details | View the current operating status |
| Release All Keys | Release keys held by ChainHub and let chains continue |
| Stop All Chains | Stop all running Action Chains and release held keys |
| Exit | Quit ChainHub |

The **Stop Other Chains** action stops other runs and releases all keys held by ChainHub. The issuing sequence continues after successful resynchronization. Use **Stop All Chains** in the tray to stop that sequence too.

ChainHub continues running even after you close your browser.

To exit ChainHub, select **Exit** from the system tray menu.

## 10. About the Trial Edition

The Trial Edition provides access to all features for the first 60 minutes after launch.

After 60 minutes, starting new Action Chains from triggers is restricted. Keys held by completed chains are released then. Running chains release remaining keys when they finish. Sharing and emergency release remain available.

The following remain available:

- Action Chains that are already running
- MIDI Pass Through
- Configuration editing and saving

Time spent in sleep mode counts toward the time limit. Exiting and restarting ChainHub resets the timer.

The Full Edition has no time limit.

Both editions share settings for the same Windows user. Exit one before starting the other. You don't need to import settings or activate either edition online.

## 11. Update ChainHub

Versions through 1.2.1 cannot load configurations that use HTTP, disable Stop chain on failure for OBS or use the new USB MIDI port identity. Version 1.1.1 and earlier cannot load settings containing Keyboard actions or enabled output. To roll back, exit ChainHub and restore your previous settings. Do not overwrite current virtual MIDI port management records with older copies.

1. Select **Open Configuration Folder** from the system tray menu.
2. Select **Exit** to quit ChainHub.
3. Back up your current executable and configuration folder.
4. Put the newly built `chainhub.exe` in a separate folder or extract the entire new distribution ZIP there.
5. Launch the new `chainhub.exe` and check your configuration and connection status.

Your configuration is stored in:

`%LOCALAPPDATA%\ChainHub`

If ChainHub is configured to start automatically at Windows sign-in, check the registered executable path after updating.

Refer to the [User Guide](https://github.com/shimez/ChainHub/blob/main/docs/user-guide.md) for information about rolling back to an earlier version or restoring virtual MIDI port management records.

---

For license information, see `LICENSE`, `THIRD-PARTY-NOTICES.md` and `licenses/` in the source tree or distribution ZIP.
