# ChainHub · Quick Start

[日本語](Quick-Start.ja.md)

**Windows 11 x64** · Both editions dynamically link the CRT. Before launch, check for [Microsoft Visual C++ Redistributable v14 X64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist) at least as recent as the MSVC build tools (current reference: 14.51.36231). If compatible, skip installation. Otherwise install or update to Microsoft's latest supported X64 package. A missing runtime can prevent startup before the tray appears. Installation may ask for administrator rights; normal use needs neither elevation nor developer tools. ChainHub neither bundles nor installs the runtime.

[Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases) are optional, only for managing the standard loopback pair.

Candidate baseline: supported Windows 11 24H2 or later, 25H2 or later for pair management. Minimum builds are not yet confirmed. MIDI requires Windows.Devices.Midi endpoints; management also checks available service and tool capabilities.

## Try a 15-second chain

1. Extract the entire ZIP to a stable folder. Run `chainhub.exe`. Right-click Ch in the notification area (check hidden icons) → **Open WebUI**. The editor runs on this PC and uses Japanese labels.
2. **Action Chains → Chainを追加** (add chain). Name it `Pause`. Add **Actionを追加 → Wait**, enter `15000` ms and click **編集完了**. This only waits; it sends nothing.
3. **Triggers → Triggerを追加** (add trigger). Name it `Test`, check **有効**, select **Keyboard** under **Trigger種別**, choose Ctrl + Shift + F8 manually and set **実行先 → Action Chain** to `Pause`. Pick another unused shortcut if necessary: the foreground app receives it too.
4. **Settings → Keyboard → Keyboard Trigger を有効にする** (enable). Click **保存・適用** (save and apply) and confirm. This applies all tabs and stops running chains. Check for errors.
5. With no other chains running, press and release the shortcut once. Immediately open the tray menu → **Status Details**. Look for `active: 1`. Reopen after 15 seconds: `active: 0`. To end early use **Stop All Chains**. Disable the test trigger and save; switch Keyboard off if unused. **Exit** quits the app; closing the tab only closes the editor.

**Trial** accepts new OSC, MIDI and Keyboard starts for the first 60 minutes of each run. From exactly 60:00 it rejects new external starts, including Restart requests. Accepted runs continue, as do MIDI forwarding, editing and saving. Filtered still suppresses matches. The WebUI shows remaining time. Sleep counts; restarting the process resets the timer. Each start is judged at acceptance, not receipt. **Full** has no time limit. Settings are shared; neither edition needs online activation.

## Manual update

Before updating, use **Open Configuration Folder**, then **Exit**. Keep the old executable and a private backup of `%LOCALAPPDATA%\ChainHub` together. Extract the new ZIP separately, run one edition at a time and check settings and startup registration. To roll back, exit first and restore the matching old configuration and executable. Never overwrite live loopback ownership records with stale backups.

`LICENSE` · `THIRD-PARTY-NOTICES.md` · `licenses/`
