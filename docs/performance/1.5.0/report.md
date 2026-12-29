# ChainHub 1.5.0 performance: how much does it use in the background?

[日本語](report.ja.md) · [Performance reports](../README.md) · [Summary CSV](summary.csv)

ChainHub waits for input in the Windows system tray and runs actions when needed. We compared versions 1.0.0 through 1.5.0 on one PC to see how much everyday resource use changed as features were added.

**With only OSC configured, idle private memory in Full rose from 2.217 MiB in 1.0.0 to 2.354 MiB in the final 1.5.0 design, a difference of about 0.14 MiB.** Across versions and editions, the OSC-only medians stayed around 2.20–2.37 MiB. Connecting MIDI input and output brought Full to 10.250 MiB in the final design. On this PC, the choice of connections made a bigger difference than the version. Background use stayed modest.

Starting Monitor to troubleshoot inputs and outputs increases the load on both ChainHub and the browser. We measured everyday use with the WebUI unopened separately from live monitoring.

## Which builds were measured?

We used the adopted executables for eight versions from 1.0.0 through 1.4.0. The charts distinguish two 1.5.0 development builds: **1.5 E** for the early design and **1.5 F** for the final design. Both Full and Trial were tested.

- Nine versions including the early design × 2 editions × 8 conditions × 6 runs gave 864 measurements. We later added 96 measurements of the final design using the same procedure.
- The only changes between the final design tested (`6d97f96fd415`) and the source of the adopted build (`82c5cee8a780`) were version information, documentation and screenshots. The processing code, WebUI and dependencies matched. **These measurements were taken on development builds, not the adopted 1.5.0 executables.**
- Blue circles show Full and orange squares show Trial. Each marker gives the median of six runs. Vertical lines span the minimum and maximum and can disappear behind the marker. **100% CPU means one logical processor.** A zero reading means no increase in CPU time was detected.

## Everyday use: idle and 10 inputs per second

### Idle memory and CPU

These are median readings at the end of 30 seconds of idle time in the final design. Private memory (Private Bytes) is committed memory private to the process. Working set counts pages currently resident in physical memory, including shared pages. The two measures overlap and should not be added.

| Edition and setup | Private memory (MiB) | Working set (MiB) |
|---|---:|---:|
| Full · OSC only | 2.354 | 15.209 |
| Trial · OSC only | 2.348 | 15.172 |
| Full · MIDI connected | 10.250 | 33.311 |
| Trial · MIDI connected | 9.916 | 33.084 |

![Idle private memory stayed near 2 MiB for OSC alone and around 9–10 MiB with MIDI](charts/private-memory.svg)

![Idle working set across versions with OSC alone and with MIDI connected, on the same scale](charts/working-set.svg)

From 1.0.0 to the final design, Full's working set rose from 14.227 to 15.209 MiB with OSC alone and from 31.926 to 33.311 MiB with MIDI connected. Comparing versions alone cannot attribute the increase to any particular feature.

Every idle CPU median was below detection. Individual runs reached 0.156%. Brief work can fall below the resolution of the operating system's CPU timer.

![All idle CPU medians sit on the baseline; two conditions had measurable increases in individual runs](charts/idle-cpu.svg)

### Everyday traffic

We sent 10 inputs per second for 60 seconds. MIDI was connected for all traffic tests, including OSC. From top to bottom, the charts show an OSC input triggering an OSC reply, a MIDI input triggering an OSC message while the original MIDI message passes through, and an unmatched MIDI input that only passes through.

![CPU by route at 10 inputs per second, with the range of each set of six runs](charts/normal-cpu.svg)

In the final design, median CPU time increments were below detection for OSC replies and forwarding alone in both editions. For a MIDI trigger with forwarding, the medians were 0.013% in Full and 1.249% in Trial. In 1.4.0 the same route measured 1.288% in Full and below detection in Trial. The highest individual reading across all routes and versions was 4.163%. Neither edition was consistently higher.

**CPU time alone missed a difference.** Trial's median CPU cycles per OSC input rose from 628,156 in the early design to 712,196 in the final design, up 13.38% against a +10% limit. Run four reached 1,140,986. In six additional pairs (12 measurements) alternating between the two builds in one session, the median difference was +0.49%, with two pairs over the limit. The combined +6.47% is for context only. The follow-up supported acceptance for everyday use. The original exceedance stands and its cause is unresolved.

## High traffic: 500 inputs per second

This stress test sent 5,000 inputs in 10 seconds, well above typical button use. The table shows final-design medians. P99 is the 99th percentile of the time from sending an input to receiving the result independently. We timed each output separately when a route produced two outputs.

| Edition and route | CPU (%) | Cycles/input | OSC P99 (ms) | MIDI P99 (ms) |
|---|---:|---:|---:|---:|
| Full · OSC reply | 6.140 | 420,165 | 0.385 | — |
| Full · trigger + forwarding | 18.169 | 1,170,739 | 0.650 | 0.589 |
| Full · forwarding only | 9.239 | 638,368 | — | 0.534 |
| Trial · OSC reply | 6.449 | 431,911 | 0.410 | — |
| Trial · trigger + forwarding | 18.648 | 1,226,776 | 0.706 | 0.635 |
| Trial · forwarding only | 9.711 | 657,006 | — | 0.578 |

![CPU at 500 inputs per second peaks on the combined trigger and forwarding route](charts/high-frequency-cpu.svg)

![CPU cycles per input at 500 inputs per second, in thousands](charts/cycles.svg)

![P99 at 500 inputs per second for independent OSC and MIDI receivers](charts/latency.svg)

Triggering and forwarding together used the most CPU. All high-rate P99 medians for the final design were below 1 ms, but one Trial run reached 1.123 ms for OSC output triggered by MIDI. Delays also occurred at lower rates. At 10 inputs per second, 1.4.0 Trial had a median P99 of 0.617 ms on that route, with one run reaching 57.711 ms. The cause remains unknown.

### Did the expected messages arrive?

Independent receivers matched all 2,419,200 expected outputs from 1,814,400 inputs across the nine builds, and 268,800 outputs from 201,600 inputs for the final design. Triggering and forwarding produces two outputs per input. All 7,200 outputs in the follow-up matched too. These totals exclude setup and preliminary trials. MIDI connectivity failed twice during startup checks for 1.1.0 Trial before the formal loads ran successfully. The checks cannot rule out a loss and a duplicate of the same value cancelling across loads or predict results on every device.

## Using Monitor

We compared six runs per condition at 500 inputs per second for 10 seconds with a dedicated final-design test build and a separate Chrome instance. The keyboard hook was simulated. “WebUI only” means the page was open without monitoring. OFF and ON both mean monitoring was active, with keyboard capture excluded or included. The table shows median results for OSC replies.

| Edition and state | App CPU (%) | Chrome CPU (%) | App private (MiB) | Chrome private (MiB) |
|---|---:|---:|---:|---:|
| Full · WebUI only | 6.83 | 0.82 | 10.18 | 289.59 |
| Full · OFF | 9.23 | 22.18 | 10.54 | 386.37 |
| Full · ON | 9.24 | 21.52 | 10.60 | 387.70 |
| Trial · WebUI only | 6.91 | 1.15 | 10.13 | 304.85 |
| Trial · OFF | 9.39 | 21.92 | 10.61 | 384.41 |
| Trial · ON | 9.69 | 22.32 | 10.46 | 386.90 |

![ChainHub and Chrome CPU before and during monitoring](charts/monitor-cpu.svg)

![Private memory for ChainHub and Chrome on separate scales](charts/monitor-memory.svg)

![Working set for ChainHub and Chrome on separate scales](charts/monitor-ws.svg)

Chrome figures sum its dedicated processes. Their working sets can count shared pages more than once. The memory charts use different scales for ChainHub and Chrome. Live display adds substantial browser work, so end monitoring after troubleshooting. Monitoring, including keyboard capture, stops automatically after 10 minutes at most.

Compared with the open WebUI without monitoring, median changes in app CPU and P99 stayed within limits. **Cycles per input exceeded the +20% limit in five cases.** In Full with keyboard capture off, OSC rose 21.43% and forwarding alone 21.99%. In Trial with capture off, OSC rose 25.20% and forwarding alone 20.67%; with capture on, OSC rose 28.48%. We could not separate collection, API and rendering costs. These exceedances were accepted specifically for active monitoring given the independent delivery and recovery checks. They remain recorded as exceedances.

In a separate early-build test, live display also exceeded the limit relative to an idle Web server without monitoring: +39.10% for Full OSC, +36.22% for Trial OSC and +23.78% for Trial triggering with forwarding. The early baseline had no browser open, so the difference from the final figures cannot directly measure improvement.

Independent communication checks succeeded across 108 load intervals in the final design. In contrast, contention during collection left 43–82 events out of the history per monitoring session. History holds 100 inputs and outputs combined, and rows may be overwritten or missed between reads. Gaps on screen alone do not establish a communication failure.

### After monitoring ends

In the final design, all 100 ordinary OSC messages arrived in order in each recovery check. With keyboard capture previously on, app private memory / working set 30 seconds after stopping was 10.340 / 35.812 MiB for Full and 10.236 / 35.670 MiB for Trial. Chrome was still open, unlike the background-only tests.

These medians come from a separate test on the early build. We stopped monitoring, left the tab open and resumed OSC replies at 500 inputs per second.

| Edition | App CPU (%) | Chrome CPU (%) | App private (MiB) | Chrome private (MiB) |
|---|---:|---:|---:|---:|
| Full | 6.29 | 0.69 | 10.56 | 329.08 |
| Trial | 5.98 | 1.09 | 10.47 | 329.58 |

We repeated the high-rate loads on the early build, with six matched pairs per edition following the same steps with or without monitoring. Across stopping Monitor, closing the tab and quitting Chrome, the largest differences between medians were +1.552 percentage points for app CPU and +6.87% for cycles per input. This supports a return to ordinary performance, with variation: of 72 individual comparisons, 14 exceeded +2 CPU points and eight exceeded +10% in cycles.

## A 65-minute run and repeated operations

Before the final design changes, each edition ran once in an instrumented build: 3,901.380 seconds for Full and 3,901.769 seconds for Trial. Each completed 50 start/stop cycles and 50 more with operations including pause, resume and clear. From 26,424 inputs per edition, receivers matched the expected 39,636 outputs for Full and 38,430 for Trial. At the 60-minute boundary Trial let an existing chain finish. It suppressed new starts for 603 subsequent input pairs while forwarding all 603 MIDI messages.

When ordinary traffic resumed about 30 minutes into the Full run, the first MIDI input took 40.527 ms to produce an OSC output and 39.917 ms to pass through. The cause remains unknown.

![Memory, threads and handles over 65 minutes. Solid line for Full and dashed line for Trial](charts/resource-recovery.svg)

| End of first idle interval → last quiet interval | Full | Trial |
|---|---:|---:|
| Private (MiB) | 10.770 → 10.176 | 10.520 → 10.211 |
| Working set (MiB) | 39.117 → 39.828 | 34.422 → 38.957 |
| Threads | 23 → 11 | 23 → 12 |
| Handles | 353 → 342 | 347 → 334 |

Trial's working set did not return to its starting value. Its thread count rose from 11 near the end to 12 at the last reading for an unknown reason. Under mixed traffic, Trial CPU increased by 6.212 points during display. Cycles per input were about 16.7% above the first run in the first 60 seconds back under ordinary traffic. That increase did not persist across the next six intervals.

We retested the affected behavior in the final design. Two sequences of 50 cycles per edition with a simulated hook gave 200 cycles. Five seconds after stopping, no dedicated workers, subscriptions, session leases or history remained. Compared with warmed-up readings, the largest increases were 324 KiB private and 192 KiB in working set, with no increase in threads or handles. A separate real-hook test confirmed automatic release after the 10-minute timeout. Finite tests cannot establish long-term stability or rule out leaks.

## Methods and CSV guide

- One Windows 11 x64 PC (build 26300), Intel Core i7-11370H, 8 logical processors. We confirmed 40 GiB of installed RAM on the same PC when preparing this report. The records do not establish the installed amount at test time. Rust, Windows x64 MSVC, Release builds for the background comparison.
- Local UDP and one virtual MIDI input and output through Windows MIDI Services. We checked startup connectivity and let the process settle, then warmed up with 50 OSC and 50 MIDI messages before traffic tests. Channel 1 Control Change matched the trigger; channel 2 did not. Both used Full forwarding. We varied run order, but timing and background activity differed.
- App CPU is the change in process CPU time divided by elapsed time × 100. Cycles per input divide the change in process CPU cycles by the input count. A high-resolution clock timed delivery from just before sending to separate UDP or WinMM receivers. Each run's P99 uses rank ⌈0.99 × count⌉. Tables take the median of those per-run values rather than pooling messages.
- The [CSV](summary.csv) has one row per metric. `desktop` covers background comparisons, `repeat` the additional Trial runs, `web` the final live display, `recovery` readings 5 and 30 seconds after stopping, `web_repeat` early high-rate retests and `endurance` samples roughly every 30 seconds. `run1`–`run6` hold run summaries; `minimum`, `median` and `maximum` describe their distribution. `n=1` denotes one observation. `pct` means %, `ws` working set, `trigger` trigger plus forwarding, and `forward` forwarding only.
- Blank fields or absent rows cover missing historical 30-second WebUI idle comparisons, versions without Monitor and latency for unused outputs. These tests do not cover all devices, networks or environments.
