# Measurements and historical results

[日本語](measurements.ja.md) · [Overview](../README.md)

## During 1.2.0 development

These are readings from a standard Full Edition release build during development, before the final 1.2.0 binaries were selected. Each run used the same PC, local OSC, no WebUI, no OBS or MIDI and no triggers. Only the enabled case included a Key Down action, which never ran. Sampling started three seconds after launch and continued at ten-second intervals for about 30 seconds. The table shows the final readings.

| Keyboard output | Private Bytes (MiB) | Working Set (MiB) |
|---|---:|---:|
| Off | 2.242 | 14.844 |
| On | 2.434 | 16.051 |

No increase in CPU time was detected at the available resolution. These observations do not establish long-term stability or performance under load or on other PCs. The earlier tests below used different builds and conditions.

## 1.0.0

**Initial 1.0.0 candidate measurements** (Windows 11 Home 26H2, Core i7-11370H, 8 logical processors)

| Edition | Private Bytes | Working Set | Full forwarding P95 / P99 | Filtered, no match P95 / P99 |
|---|---:|---:|---:|---:|
| Full | 2.32 MiB | 18.41 MiB | 0.146 / 0.176 ms | 0.140 / 0.165 ms |
| Trial | 2.31 MiB | 14.37 MiB | 0.149 / 0.199 ms | 0.141 / 0.192 ms |

Each 1.0.0 candidate executable was about 5.4 MiB. We sampled each regular build six times at roughly one-second intervals while idle, with the WebUI unopened, no external connections and no enabled hotkeys. Memory figures are the last sample. We detected no increase in CPU time during either five-second interval. Long-term usage can vary with your system and configuration.

For MIDI, we used separate instrumented builds with keyboard monitoring off and Windows loopback ports. We sent 1,000 Control Change messages about 5 ms apart in each mode: Full forwarding and Filtered with no matching trigger. The percentiles cover processing from receive entry until just before the send API call. They exclude end-to-end device latency. No messages were lost in these four runs.

## Phase 4

Historical development runs only. The instrumented build sent 1,000 Control Change messages per condition over Windows loopback. The additional processing time before sending was 0.0929 / 0.1364 ms (P95 / P99) with Full forwarding and 0.0747 / 0.1143 ms with Filtered and no trigger match. The P99 difference was 0.0221 ms. Absolute interval error P99 was 0.1390 and 0.1768 ms respectively. These figures exclude device latency. No unintended drops, duplicates, reordering, forwarding, suppression or saturation were observed. Upstream jitter remains; real-time notifications during SysEx were not checked on hardware.

In a separate run, the 3,701,248-byte release build used simulated OBS and dedicated loopback on Windows 11 Home 26H2 with a Core i7-11370H (4 cores, 8 logical processors). Only the ChainHub process was sampled, about once per second for about five seconds per condition.

| End of interval | Private Bytes (MiB) | Working Set (MiB) |
|---|---:|---:|
| Basic idle | 2.004 | 14.402 |
| OBS idle | 2.035 | 12.559 |
| MIDI idle | 3.098 | 16.340 |
| OBS, MIDI and OSC | 3.145 | 16.813 |
| WebUI closed after applying | 9.438 | 49.148 |
| Chain execution and forwarding | 9.348 | 49.121 |
| After load | 9.348 | 49.121 |

Mean CPU usage during the representative workload was 0.273% across all logical processors. No increase in CPU time was detected at idle. Memory stayed above the initial level after closing the WebUI. Long-term stability was not tested. Exit took roughly 18.3 ms at basic idle, 39.8 ms with OBS, 38.1 ms with MIDI and 48.3 ms with the WebUI, OBS, MIDI and OSC. All four exited with code 0 and no remaining process. These are observations, not time limits.
