<img src="assets/brand/chainhub-1024.png" width="88" alt="Ch">

# ChainHub

[日本語](README.ja.md) · [Quick Start](distribution/Quick-Start.md) · [User guide](docs/user-guide.md) · [Changelog](CHANGELOG.md)

**Run a sequence of actions from a single input.** ChainHub lives in the Windows tray. A MIDI pad, an OSC message or a keyboard shortcut can start the same Action Chain, so you can change the sequence once for every trigger.

![OSC, MIDI and Keyboard → Triggers → Action Chain → OSC, OBS and MIDI; independent MIDI Pass Through](docs/assets/flow.svg)

## What you can do

- Move a MIDI fader to adjust OBS volume. Convert CC 7 from 0–127 to −60–0 dB.
- Press a shortcut to send several OSC messages, with a Wait between cues.
- Turn an OSC cue into a MIDI Program Change, or combine a VRChat OSC action with an OBS scene switch.
- Reserve one controller for a chain and forward the rest to another app. MIDI Pass Through runs independently of chain execution.

Arrange steps in the local WebUI. Repeat a group with **Loop**, reuse a sequence with **Call Chain**, and choose whether a repeated trigger keeps or restarts the current run.

![Action Chains · Wait · 1.0.0-dev.1](docs/assets/chains.png)

Development screen, Japanese UI. The guide also shows [Triggers, Settings, MIDI Devices and Loopback](docs/user-guide.md).

## Get started

**Windows 11 x64** · Both editions dynamically link the CRT. Before launch, check for [Microsoft Visual C++ Redistributable v14 X64](https://learn.microsoft.com/en-us/cpp/windows/latest-supported-vc-redist) at least as recent as the MSVC build tools (current reference: 14.51.36231). If compatible, skip installation. Otherwise install or update to Microsoft's latest supported X64 package. A missing runtime can prevent startup before the tray appears. Installation may ask for administrator rights; normal use needs neither elevation nor developer tools. ChainHub neither bundles nor installs the runtime.

[Windows MIDI Services Tools](https://github.com/microsoft/MIDI/releases) are optional, only for managing the standard loopback pair.

Candidate baseline: supported Windows 11 24H2 or later, 25H2 or later for pair management. Minimum builds are not yet confirmed. MIDI requires Windows.Devices.Midi endpoints; management also checks available service and tool capabilities.

The first release is in preparation. GitHub is for source, not binary downloads. Once you have an edition ZIP, extract it, run `chainhub.exe` and choose **Open WebUI** from the tray. Create a chain, select it in Triggers, then click **保存・適用** to apply all tabs. Try the [15-second timer](distribution/Quick-Start.md) without external hardware.

### Trial / Full

**Trial** accepts new OSC, MIDI and Keyboard starts for the first 60 minutes of each run. From exactly 60:00 it rejects new external starts, including Restart requests. Accepted runs continue, as do MIDI forwarding, editing and saving. Filtered still suppresses matches. The WebUI shows remaining time. Sleep counts; restarting the process resets the timer. Each start is judged at acceptance, not receipt. **Full** has no time limit. Settings are shared; neither edition needs online activation.

### Manual update

Before updating, use **Open Configuration Folder**, then **Exit**. Keep the old executable and a private backup of `%LOCALAPPDATA%\ChainHub` together. Extract the new ZIP separately, run one edition at a time and check settings and startup registration. To roll back, exit first and restore the matching old configuration and executable. Never overwrite live loopback ownership records with stale backups.

## Build from source

Use a clean checkout with Git, stable Rust for x64 MSVC, Visual Studio C++ tools, Windows SDK and PowerShell 7.2+. From the repository root run:

```powershell
./scripts/build-editions.ps1
```

Look under `target/editions/` for the run’s `builds.json` and separate Full and Trial outputs. Full is the unrestricted default; Trial enables the `trial` feature. Both require the runtime above.

## License and measurements

Original work is [MIT](LICENSE). See [third-party notices](THIRD-PARTY-NOTICES.md) for dependencies and the CC BY-SA 4.0 catalog adaptations. Release size, memory, CPU and latency measurements are pending.

### Phase 4の測定結果

Historical development results only, in Japanese. These are not release benchmarks.

<details>
<summary>Phase 4 · MIDI / CPU / Memory</summary>

**MIDI転送（4-G）**：隔離した計測版とWindows標準Loopbackで、代表的なControl Changeを各1,000件測定しました。送信前追加負担は機器間の総遅延ではありません。

| 指標（ms） | Full | Filtered不一致 |
|---|---:|---:|
| 送信前追加負担 P95 | 0.0929 | 0.0747 |
| 送信前追加負担 P99 | 0.1364 | 0.1143 |
| 絶対間隔誤差 P99 | 0.1390 | 0.1768 |

送信前追加負担のP99差は0.0221 msです。意図しない欠落・重複・順序逆転・誤転送・誤抑止・予期しない飽和は各0件で、承認済み性能基準を満たしました。上流のタイミング変動は残り、SysEx途中のReal-Time通知は実機未確認です。通常版の全条件や他のWindows環境での性能を保証する値ではありません。

**常駐資源（4-I）**：通常Release版（3,701,248 bytes）をWindows 11 Home 26H2、Core i7-11370H（4コア／8論理CPU）で測定しました。疑似OBSと専用Loopbackを使い、ChainHubプロセスのみを各約5秒、約1秒間隔で観測した区間末の値です。

| 状態 | Private Bytes（MiB） | Working Set（MiB） |
|---|---:|---:|
| 基本常駐 | 2.004 | 14.402 |
| OBS接続アイドル | 2.035 | 12.559 |
| MIDI接続アイドル | 3.098 | 16.340 |
| OBS・MIDI・OSC共存 | 3.145 | 16.813 |
| WebUI閉鎖・適用後 | 9.438 | 49.148 |
| 代表Chain・転送動作 | 9.348 | 49.121 |
| 負荷終了後 | 9.348 | 49.121 |

代表動作時のCPU使用率は全論理CPUに対する区間平均で0.273%でした。アイドル時にCPU時間の増加は検出されませんでしたが、消費が厳密にゼロという意味ではありません。初回WebUI起動後はタブを閉じても資源使用量が増えた状態が続きました。短時間の観測では継続的な増加は見られず、長時間の安定性は未確認です。

終了指示からプロセス終了までは基本常駐で約18.3 ms、OBS接続で約39.8 ms、MIDI接続で約38.1 ms、WebUI・OBS・MIDI・OSC共存で約48.3 msでした。4条件とも終了コード0で、プロセスの残存はありませんでした。これらは測定条件下の実績で、終了時間の上限ではありません。

</details>
