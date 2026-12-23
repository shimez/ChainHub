<img src="assets/brand/chainhub-1024.png" width="88" alt="Ch">

# ChainHub

[日本語](README.ja.md) · [Quick Start](distribution/Quick-Start.md) · [User Guide](docs/user-guide.md) · [Changelog](CHANGELOG.md)

**One input. A sequence of actions.**

ChainHub is a Windows system tray application that connects OSC, MIDI, and keyboard inputs to customizable sequences of actions.

Build your own Action Chains by combining OSC messages, MIDI messages, OBS controls, and more, then trigger them from a single input.

Automate streaming workflows, integrate with VRChat, and connect MIDI controllers with your favorite applications.

## Key Features

- **Action Chains** — Combine multiple actions into reusable sequences.
- **Triggers** — Start Action Chains from OSC, MIDI, or global keyboard shortcuts.
- **Keyboard output** — Send a shortcut to the active app, hold or release keys, or adjust volume and media playback. [Enable output in Settings](docs/user-guide.md#45-keyboard-output) only after reviewing your triggers. Output is off by default.
- **OBS WebSocket** — Control scenes, audio levels, streaming, recording, and more.
- **MIDI Pass Through** — Forward MIDI messages independently of Action Chain execution.
- **Flexible Execution** — Use Wait, Loop, Call Chain, and input value conversions.
- **Lightweight Operation** — Runs in the Windows system tray.
- **WebUI** — Configure and edit settings from your browser.
- **Japanese and English** — Switch between both WebUI languages.
- **VRChat OSC Address Catalog** — Search and select from 112 entries across 11 categories.

## System Overview

![ChainHub system overview](docs/assets/flow.svg)

Multiple triggers can start the same Action Chain.

Add or change input methods without rebuilding the underlying sequence of actions.

## Use Cases

### Control OBS with a MIDI Controller

Map MIDI fader values to OBS audio levels or switch scenes using MIDI pads.

### Run Multiple Actions with a Keyboard Shortcut

Send multiple OSC messages from a single keyboard shortcut. Use Wait actions to control the timing between messages.

### Connect VRChat with External Applications

Send MIDI messages in response to OSC input, or combine VRChat OSC commands and OBS scene changes in one Action Chain.

### Use a MIDI Controller for Multiple Applications

Use selected MIDI messages to trigger Action Chains while forwarding other messages to another application.

## WebUI

Configure ChainHub directly from your web browser without installing a separate editor.

- **Action Chains** — Create and edit sequences of actions.
- **Triggers** — Configure the conditions that start Action Chains.
- **Settings** — Configure OSC, MIDI, OBS, and review connection status.

The WebUI supports both Japanese and English.

![Fade waits 250 ms and sends an OSC message. Import and Export are available in Action Chains.](docs/assets/1.1.0/buttons-en.png)

*Action Chains: wait briefly, then send an OSC message*

![Test enabled with Ctrl + Shift + F8 assigned to Pause](docs/assets/1.0.0/Q04-en.png)

*Triggers: hotkey and target settings with sample data*

![MIDI inputs, outputs, default output and virtual port management](docs/assets/1.0.0/R03-en.png)

*Settings: MIDI configuration with simulated devices and status*

## Share an Action Chain

In **Action Chains**, select a chain and choose **Export** next to the trash icon. The `.chainhub.json` file includes unsaved edits and every chain called through **Call Chain**, even inside a Loop. Check names, OSC destinations and argument values before sharing. Triggers, device registrations and connection settings stay on your PC.

Use **Import** below the list in either Full or Trial Edition. Reassign individual MIDI outputs, confirm OSC overrides and review OBS operations and input arguments. **Add** creates independent copies, numbering duplicate names starting at `(2)`. Review the unsaved changes, then choose **Save and apply**. [See the illustrated steps](docs/user-guide.md#37-share-action-chains).

## System Requirements and Prerequisites

- Windows 11 (64-bit, x64)
- Microsoft Visual C++ Redistributable v14 (latest version, x64)

Download the required runtime from Microsoft's official download link:

**[vc_redist.x64.exe](https://aka.ms/vc14/vc_redist.x64.exe)**

If a compatible version is already installed, no additional installation is required.

Only virtual MIDI port management in ChainHub requires compatible Windows MIDI Services and the separately installed Windows MIDI Services Tools.

## Getting Started

We plan to distribute Full Edition (paid) and Trial Edition (free) as separate ZIP files, each with the Quick Start in English and Japanese. BOOTH is our first choice for distribution. The initial release of `chainhub.exe` will be unsigned.

1. Extract the downloaded ZIP file.
2. Run `chainhub.exe`.
3. Right-click the ChainHub icon in the Windows system tray.
4. Select **Open WebUI**.

See the [Quick Start](distribution/Quick-Start.md) for detailed instructions.

## Full Edition / Trial Edition

| Feature | Full | Trial |
|---|---|---|
| Action Chains | Yes | Yes |
| OSC, MIDI, and Keyboard Triggers | Yes | Yes |
| Keyboard output and emergency key release | Yes | Yes |
| OBS WebSocket | Yes | Yes |
| MIDI Pass Through | Yes | Yes |
| Japanese and English WebUI | Yes | Yes |
| Time limit for starting new chains | None | 60 minutes per session |
| Online activation | Not required | Not required |

After 60 minutes, the Trial Edition restricts new Action Chain starts from triggers.

Running Action Chains, MIDI Pass Through, and configuration editing and saving remain available. Restarting ChainHub resets the timer.

The Full and Trial Editions share the same configuration.

## Performance

ChainHub is designed for lightweight background operation alongside other applications.

**Initial 1.0.0 candidate measurements** (Windows 11 Home 26H2, Core i7-11370H, 8 logical processors)

| Edition | Private Bytes | Working Set | Full forwarding P95 / P99 | Filtered, no match P95 / P99 |
|---|---:|---:|---:|---:|
| Full | 2.32 MiB | 18.41 MiB | 0.146 / 0.176 ms | 0.140 / 0.165 ms |
| Trial | 2.31 MiB | 14.37 MiB | 0.149 / 0.199 ms | 0.141 / 0.192 ms |

Each executable is about 5.4 MiB. We sampled each regular build six times at roughly one-second intervals while idle, with the WebUI unopened, no external connections and no enabled hotkeys. Memory figures are the last sample. We detected no increase in CPU time during either five-second interval. Long-term usage can vary with your system and configuration.

For MIDI, we used separate instrumented builds with keyboard monitoring off and Windows loopback ports. We sent 1,000 Control Change messages about 5 ms apart in each mode: Full forwarding and Filtered with no matching trigger. The percentiles cover processing from receive entry until just before the send API call. They exclude end-to-end device latency. No messages were lost in these four runs.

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
