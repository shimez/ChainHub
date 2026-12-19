# ChainHub · User guide

[日本語](user-guide.ja.md) · [Overview](../README.md)

## 1. Before you start

**Windows 11 x64** · Both editions dynamically link the CRT. Before launch, check for [Microsoft Visual C++ Redistributable v14 X64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist) at least as recent as the MSVC build tools (current reference: 14.51.36231). If compatible, skip installation. Otherwise install or update to Microsoft's latest supported X64 package. A missing runtime can prevent startup before the tray appears. Installation may ask for administrator rights; normal use needs neither elevation nor developer tools. ChainHub neither bundles nor installs the runtime.

[Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases) are optional, only for managing the standard loopback pair.

Candidate baseline: supported Windows 11 24H2 or later, 25H2 or later for pair management. Minimum builds are not yet confirmed. MIDI requires Windows.Devices.Midi endpoints; management also checks available service and tool capabilities.

**Trial** accepts new OSC, MIDI and Keyboard starts for the first 60 minutes of each run. From exactly 60:00 it rejects new external starts, including Restart requests. Accepted runs continue, as do MIDI forwarding, editing and saving. Filtered still suppresses matches. The WebUI shows remaining time. Sleep counts; restarting the process resets the timer. Each start is judged at acceptance, not receipt. **Full** has no time limit. Settings are shared; neither edition needs online activation.

## 2. First run: a timer without hardware

1. Extract the entire ZIP to a stable folder. Run `chainhub.exe`. Right-click Ch in the notification area (check hidden icons) → **Open WebUI**. The editor runs on this PC and uses Japanese labels.
2. **Action Chains → Chainを追加** (add chain). Name it `Pause`. Add **Actionを追加 → Wait**, enter `15000` ms and click **編集完了**. This only waits; it sends nothing.
3. **Triggers → Triggerを追加** (add trigger). Name it `Test`, check **有効**, select **Keyboard** under **Trigger種別**, choose Ctrl + Shift + F8 manually and set **実行先 → Action Chain** to `Pause`. Pick another unused shortcut if necessary: the foreground app receives it too.
4. **Settings → Keyboard → Keyboard Trigger を有効にする** (enable). Click **保存・適用** (save and apply) and confirm. This applies all tabs and stops running chains. Check for errors.
5. With no other chains running, press and release the shortcut once. Immediately open the tray menu → **Status Details**. Look for `active: 1`. Reopen after 15 seconds: `active: 0`. To end early use **Stop All Chains**. Disable the test trigger and save; switch Keyboard off if unused. **Exit** quits the app; closing the tab only closes the editor.

![Action Chains · Wait](assets/chains.png)

Screens show the Japanese development WebUI (1.0.0-dev.1), with sample settings. The example above uses 15000 instead of the pictured 750 so you have time to check the tray. Use your own ports.

## 3. Build a sequence

Triggers decide **when**; Action Chains decide **what happens**. Point several triggers to one chain. Drag actions into order or use the arrows. Duplicate a step or a whole loop to reuse its values. Remove references, including disabled triggers and calls, before deleting a chain.

| Action | Effect |
|---|---|
| Wait | Delay this run by 1–3,600,000 ms. Other chains can run. |
| Loop | Repeat the enclosed steps 1–10,000 times. Nest up to 8 levels per chain. |
| Call Chain | Run another chain and return. Up to 16 outstanding calls; cycles are rejected. |
| Stop All Chains | Stop other runs and continue this one, even inside a call. The tray command stops **all** runs. |
| OSC / MIDI / OBS | Send a message or request an operation as described below. |

On a second trigger for a running root, **Ignore** keeps its progress and original input; **Restart** stops that run including calls, then starts at step one with the new input. Calls do not apply the callee’s retrigger rule. Different roots can run concurrently in no guaranteed order. Stop cannot recall sent messages or undo external changes.

## 4. Keyboard

![Triggers · Keyboard](assets/triggers.png)

Initially off, including older configurations. Select one main key and exactly the required Ctrl, Alt and Shift modifiers (either side, or none). Press modifiers first. A main-key press starts once; release it before pressing again. Holding it, changing modifiers while held or releasing does not retrigger. Enabled duplicates are rejected even for different targets. Keyboard supplies **no input arguments**.

Use A–Z, top-row digits, F1–11 or F13–24, keypad digits, arithmetic keys and decimal point, Space, Tab, Enter, Backspace, Esc, arrows, Home, End, Page Up/Down, Insert or Delete. Check NumLock. Win, modifiers alone, F12, IME keys, layout-specific symbols, lock/media/power keys and reserved shortcuts are excluded.

Alternatively click **直接登録**, wait for capture readiness, then press the combination within 30 seconds. Only Keyboard starts pause during capture. Cancel or leave the window to abort. Check the result and save. Use manual selection if the browser misses a key.

Shortcuts work across apps on the ordinary desktop and **do not consume input**. Even password entry can trigger them. Avoid single letters and everyday shortcuts. Other apps or Windows may intercept events. Do not rely on elevated, locked or secure desktops or Modern Standby resume. If unresponsive, release all keys, check Keyboard diagnostics, disable and apply, then re-enable and apply or restart.

Ordinary typing is not recorded. Unmatched keys are not logged or sent. Only registered settings and their local editing traffic are needed. No key data is passed to the chain.

## 5. OSC

Settings defaults to **Local Only**, UDP 19000. Use All Interfaces only on a trusted network; OSC can control real outputs. Set the sender to this PC and port. For **OSC** triggers enter a literal address such as `/show/main`. Remove the initial argument for a no-argument trigger. **Exact Match** checks address and ordered argument count, types and values. **Address Only** ignores arguments for matching but passes them on. Use single messages, not bundles.

For an OSC action enter the address and zero or more Int32, Float32, String or Bool arguments. Reorder as the receiver expects. Default destination is `127.0.0.1:9000`; **Destination Override** sets a numeric IPv4 and port per action. Avoid sending back to your listener. **一覧から選択** offers VRChat addresses for actions only. Confirm the receiver’s OSC settings; UDP send success does not confirm delivery.

## 6. MIDI Devices

![MIDI Devices](assets/midi.png)

In Settings, connect USB or pair BLE in Windows, enable MIDI, click **利用可能なポートを検索**, choose a port and add the input or output. Name it, select a default output if needed, save and click **接続状態を更新**. A MIDI action uses that default or a specific registered output.

Automatic reconnect requires unique identity after Windows reconnects. For BLE use a paired, identifiable public address; random addresses including RPA cannot auto-bind. For manual or suspended entries, search again and use **登録内容を編集** to reselect after disconnect or restart. Keep the existing registration to preserve references. On migration, reselect legacy ports; unselected ones can remain paused. First migration save backs up the original as `config.pre-4.1.*.bak`.

For a MIDI trigger choose one input and message. Each field must match **Any**, **Exact** or inclusive **Range**. Input arguments are Int32. #1 is Channel 1–16. Remaining fields are 0–127 except Bend. The same fields define output messages.

| Message | #2 | #3 |
|---|---|---|
| Note On / Note Off | Note | Velocity / Release Velocity |
| Polyphonic Key Pressure | Note | Pressure |
| Control Change | Controller | Value |
| Program Change | Program (0–127) | — |
| Channel Pressure | Pressure | — |
| Pitch Bend | −8192 … 0 … 8191 | — |

Note On with velocity zero matches Note Off, but forwarding preserves the original message. An explicit Note On action sends the specified form. Multiple matches for one root on the same input start it at most once.

### Pass Through

Choose the route output separately per input. **Off** sends nothing through; **Full** forwards supported short messages unchanged; **Filtered** suppresses those matching any enabled MIDI trigger on that input. For example, match Channel 1, CC 7, Value Any: CC 7 drives the chain, CC 8 passes through. Ignore, failure or Trial expiry does not release CC 7. Disable the trigger to let it through. This is separate from MIDI actions, though both share the output queue. Avoid feedback through other apps; detectable cycles are rejected. SysEx is not forwarded.

## 7. MIDI Loopback

Use one Windows session and one editor for management. ChainHub cannot always detect unsent edits in another tab, another app using the pair, or Windows still restoring a saved pair. Close other editors and stop external use before making changes. An incomplete list may look normal; if in doubt, wait for Windows to finish restoring devices and check again.

![Loopback](assets/loopback.png)

This crop shows the actual editor with a simulated management store, not a live device.

1. For pair management only, close MIDI applications and follow the [official Tools release instructions](https://github.com/microsoft/MIDI/releases). Select the compatible Tools installer. If unavailable, check Windows MIDI Services, installation, permissions and signature. Do not manage the pair concurrently in another tool.
2. Under MIDI Devices click **再確認** then **一時作成** if offered. Send from ChainHubInternal output to ChainHubExternal input in the other app. Creation changes Windows immediately. The editor suggests the Internal output, preferring the same registration and filling only an empty default. Use **Internal 出力を補完** to restore a missing suggestion. Enable MIDI and save separately. Inputs are not added automatically. Discarding edits does not remove the pair or its management record.
3. The pair survives app exit but is not OS-persistent. At normal startup a valid management record and verified absence with no conflict allow recreation. Only a verified new creation with both actual endpoints matching permits a targeted Association ID update. Registration identities and references stay intact. A name or empty list alone proves nothing. If ownership, either end, configuration or a previous result is uncertain, use read-only **再確認** and inspect the official tool separately. Never edit `loopback-management.json` to claim a pair.
4. To remove, close other users of the pair. Clear all trigger, action, route and default references and registrations, save and apply, and wait for ports to be released. Resolve other edits. Review both ends and confirm **削除**. Only verified deletion and absence complete removal. If already absent, **管理のみ解除** clears management without OS deletion under the same safety checks. If busy, isolated or uncertain, leave it on hold.

Only explicit creation starts management. Copying settings does not. On normal startup, existing verified pairs are reused. Recreation requires consistent boot history, complete enumeration, trusted Tools, service and transport, exclusive access and matching settings and management revisions. At most one creation request is made, with no periodic retries or retries on apply. Removal or release ends recreation. External pairs can be registered but not taken over. Management failure does not disable ordinary operation.

## 8. OBS WebSocket

In OBS enable WebSocket v5 (RPC 1). In Settings enable OBS, enter IPv4 and port (usually `127.0.0.1:4455`), choose **設定・変更** to enter the password, then **編集先を接続テスト**. Testing does not save. Apply and check **接続済み**. Use local or trusted networks only (`ws://`). Stored credentials use Windows user DPAPI. Keep, replace or delete them explicitly; re-enter if unavailable.

Add an OBS action. Choose a candidate or enter the exact fixed target name and item ID as applicable. A listed input may have no audio. Available operations: program scene; scene/group item show, hide or toggle; mute, unmute or toggle; absolute/relative volume; media restart, stop, pause, play, next or previous; stream start/stop; recording start/stop/pause/resume; virtual camera and replay buffer start/stop/toggle; save replay. Check OBS capabilities and actual state before retrying a toggle or unknown result.

## 9. Values and recipes

Type a fixed value or click **(x)** for **入力引数** (Input Argument, from 1). Calls share the original input. Where offered, **Loop Index** is the current innermost iteration from 1, local to that chain. Without conversion the type must match. Missing arguments, bad types or invalid results can stop that run before later steps.

**Cast** changes supported types. **Linear** scales a numeric range; **Error** rejects out-of-range input, **Clamp** uses the nearest endpoint. **Bool** tests nonzero or ≥ threshold. Use **仮入力** to preview, then **決定** and save.

- **OSC → OBS**: create a chain with **Program Scene · 切り替え**, scene `Main` (create it in OBS first). Target it from an enabled Exact Match trigger for `/show/main`, no arguments. Save and send that message to port 19000. Check the program scene, not preview.
- **MIDI → OBS**: target **音量 · 絶対指定** on an audio input named `Mic` from the CC 7 trigger above. For volume select argument **3**, Linear Int32 0–127 → Float32 −60–0 dB, Clamp. Preview 0 and 127, save, then move the fader at a safe monitoring level. Check the OBS mixer.
- **OSC → MIDI**: match `/cue` with no arguments and send Program Change, Channel 1, Program 2 to a registered output. **Keyboard → OSC**: replace Wait with two fixed OSC messages, e.g. `/light` and `/title` to a receiver that knows them. For VRChat and OBS, use the picker for a supported VRChat action and add the scene change to the same chain.

## 10. Settings and recovery

![Settings](assets/settings.png)

**保存・適用** writes the whole configuration to `config.json`. If another editor wins, note your edits and use **設定を再取得** before re-entering them. Discarding edits loses unsaved work. If saved but not applied, resolve the error (e.g. a busy UDP port) and reapply the saved version or use **Reload Configuration**. Successful reload stops current chains. An invalid file should be backed up before repair.

In **自動起動**, use **この exe を登録** to register, **登録を解除** to remove, or **再確認** to refresh. This registers or removes startup at sign-in immediately for this user, separately from saving. Check the resulting status. Confirm the path and edition before replacing a moved registration. Unknown ownership blocks changes. Windows may delay or disable startup. Unregister before removing the app.

Before updating, use **Open Configuration Folder**, then **Exit**. Keep the old executable and a private backup of `%LOCALAPPDATA%\ChainHub` together. Extract the new ZIP separately, run one edition at a time and check settings and startup registration. To roll back, exit first and restore the matching old configuration and executable. Never overwrite live loopback ownership records with stale backups.

Before using a version without Keyboard support, back up, disable Keyboard and remove every Keyboard trigger, including disabled ones, then save in the current version. Prefer the original backup when reverting a migration. Recheck MIDI identities and OBS credentials.

If nothing happens, check the tray status, edition timer, enabled switches, input conditions and target. Expand the status in the editor and inspect **Open Log Folder**. Busy means status was not obtained; refresh later. Waiting can be normal. For an isolated port, stop using it and check release before reconnecting. Use Debug briefly and return to Normal; redact device details and input values before sharing. Reopen an expired editor via the tray; keep its URL private. For OBS retry suspension correct credentials and reapply. For uncertain sends inspect the receiver first. Long-running stability, every device and non-development PC setup have not been verified.
