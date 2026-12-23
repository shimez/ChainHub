# ChainHub Action Chain JSON v1 and v2

[日本語](chain-file-v1.md) · [User Guide](user-guide.md) · [Key list](keyboard-keys.md)

A `.chainhub.json` file contains one root chain and all chains it calls, including calls inside loops. Use integer `format_version` **2** if any reachable action is `keyboard`, even `release_all` alone. Otherwise use **1**. ChainHub rejects a mismatch, an unknown version or an invalid action as a whole. Versions through 1.1.1 cannot read v2.

The UTF-8 object has exactly six fields: `format` (`chainhub.action-chains`), `format_version`, `product_version` (a three-part version string), `root_chain_id`, `chains` and `midi_outputs`. The product version does not select the format. Each chain has `id`, `name`, `retrigger` (`ignore` or `restart`) and ordered `actions`. MIDI output slots have `id` and `name`. IDs are unique lowercase, hyphenated, nonzero UUIDs. Import assigns fresh IDs and reconnects calls inside the imported group. Triggers, output permission, key labels and credentials are never transferred.

## Keyboard actions (v2)

Set `kind` to `keyboard` and `message` to one of the following. Include exactly the additional fields shown, as fixed integers.

| `message` | Additional fields |
|---|---|
| `key_down` | `usage`, `modifiers` |
| `key_up` | `usage` |
| `key_down_up` | `usage`, `modifiers`, `hold_ms` (0–86,400,000) |
| `consumer` | `usage` (Consumer page 0C) |
| `release_all` | None |

Key messages use page 07. Bits 0–7 of `modifiers` represent left Ctrl, Shift, Alt, Win, then their right counterparts. Use page 07 for ordinary keys and 0C for consumer commands. `modifiers` ranges from 0 to 255. Ctrl+Alt+Delete, Win+L and Win+U are blocked.

```json
{"kind":"keyboard","message":"key_down_up","usage":104,"modifiers":0,"hold_ms":50}
```

Both formats retain `stop_all_chains` for **Stop Other Chains**. Other runs stop. ChainHub releases every key it holds, including those held by the issuing sequence. That sequence continues after successful key release and synchronization. Existing [simple](examples/simple.chainhub.json) and [multi-chain](examples/show.chainhub.json) v1 files remain valid.

Both formats allow 512 KiB each for input and normalized output, 128 chains, 16 MIDI slots, 2,048 actions, eight nested loops and 16 call edges along a path. JSON depth is limited to 48, values to 65,536 and individual strings and keys to 16,384 UTF-8 bytes. Duplicate or unknown keys, missing references, cycles, unreachable chains and unused slots are invalid.

## File rules and examples

This is a transfer format, separate from configuration schema version 1. Export writes UTF-8 without a BOM. Import accepts one leading UTF-8 BOM. Field names and enum values are case-sensitive. `product_version` has three groups of 1–10 ASCII digits separated by periods, with no leading zeros except `0` itself. No comments, trailing commas, null values or extra data are allowed.

Use `root_chain_id` to find the entry point, regardless of array order. Nonblank names may repeat. Include each reachable chain once, retaining every call. A chain may have an empty action list. MIDI registrations and forwarding settings stay local. Names, OSC overrides, OBS targets and argument values can reveal private information.

- [Fade (v1)](examples/simple.chainhub.json) waits and sends OSC.
- [Opening (v1)](examples/show.chainhub.json) calls Lights at two sites. Check the example address, MIDI assignments, input argument and OBS scene before use.
- [F13 sample (v2)](examples/keyboard.chainhub.json) contains a 50 ms press. Import requires a review of key actions and leaves output permission unchanged. If allowed, the key goes to the active app when run.

## Common actions

Each object has `kind` plus the fields below. V denotes a value object. Fields are required unless stated otherwise.

| `kind` | Additional fields |
|---|---|
| `wait` | `duration_ms`: Int32 V, 1–3,600,000 ms |
| `stop_all_chains` | None. See Stop Other Chains above. |
| `loop` | `count`: Int32 V, 1–10,000; `actions`: nonempty array, stored once |
| `call_chain` | `chain_id`: ID in this file, including for calls inside loops |
| `osc` | `address` starting with `/`; `arguments` array of V; optional `destination_override` with IPv4 string `ip` and integer `port` 1–65535. Omit for the recipient’s default. No NUL in addresses or fixed string arguments. |
| `midi` | `output`, `channel`, `message` and its fields below |
| `obs` | `operation` and its fields below |

## Values and conversions

- `{"source":"fixed","value":{"type":"int32","value":250}}` — Types are `int32` (signed), `float32` (finite), `string` and `bool`. Match the JSON value type. Parse Float32 from the original number token, preserving negative zero.
- `{"source":"input_argument","index":1}` — One-based integer up to 18,446,744,073,709,551,615 on Windows x64. Preserve precision. Omit `convert` to pass the argument through. Actual availability and type depend on the trigger.
- `{"source":"loop_index"}` — One-based Int32 for the innermost loop in this chain. Valid for Wait, OSC arguments and MIDI send values. Invalid for loop counts and OBS.

`convert` requires `from`, `to` (`int32`, `float32` or `bool`) and `kind`. Match the destination type. Round Int32 to the nearest integer, with ties away from zero.

| `kind` | Rules |
|---|---|
| `cast` | Change type to a numeric type. False maps to 0 and true to 1. |
| `linear` | Numeric types. Specify `in_min` &lt; `in_max` in the input type and `out_start`, `out_end` within the destination range in the output type. Optional `out_of_range`: `error` (default) or `clamp`. |
| `bool` | Numeric input. Set `test` to `nonzero` or `at_least`; the latter requires `threshold` in the input type. |

## MIDI

`output` is `{"mode":"default"}` for the recipient’s default or `{"mode":"device","output_id":"00000000-0000-4000-8000-000000000003"}` for a slot. Reuse one slot per original registration. Assign each slot to a registered output or the default during import. Names are not matched automatically. A default must be configured if used.

`channel` is an Int32 V from 1 to 16. Message fields are also top-level Int32 V objects, 0–127 except `bend` (−8192 to 8191). Note On may send velocity 0.

| `message` | Fields |
|---|---|
| `note_on` | `note`, `velocity` |
| `note_off` | `note`, `release_velocity` |
| `control_change` | `controller`, `value` |
| `program_change` | `program` |
| `poly_pressure` | `note`, `pressure` |
| `channel_pressure` | `pressure` |
| `pitch_bend` | `bend` |

## OBS

Use nonempty target names without NUL. A fixed name is a V with source `fixed` and type `string`. Check targets and connections separately.

| `operation` | Additional fields |
|---|---|
| `set_current_program_scene` | `scene_name` (fixed name) |
| `set_scene_item_visibility` | `container_type` (`scene` or `group`), `scene_name` (plain string), integer `scene_item_id` 0–9,007,199,254,740,991, `mode` (`set` requires Bool V `enabled`; `toggle` omits it) |
| `set_input_mute` | `input_name` (fixed name), `muted` (Bool V) |
| `toggle_input_mute` | `input_name` (fixed name) |
| `set_input_volume` | `input_name` (fixed name), `mode` and `volume_db` (Float32 V, `absolute` −100 to 26 dB or `relative` −126 to 126 dB) |
| `trigger_media_input_action` | `input_name` (fixed name), `media_action` (`restart`, `stop`, `pause`, `play`, `next`, `previous`) |

No additional fields: `start_stream`, `stop_stream`, `start_record`, `stop_record`, `pause_record`, `resume_record`, `start_virtual_cam`, `stop_virtual_cam`, `toggle_virtual_cam`, `start_replay_buffer`, `stop_replay_buffer`, `toggle_replay_buffer`, `save_replay_buffer`.

## Import checks

Count containers as values, exclude keys and count the root object at depth 1. String lengths apply after unescaping. The input limit includes whitespace and any BOM. Count each loop, body action and call once. Preserve array order and optional field presence. The string limit still applies after renaming. Complete MIDI assignments and confirm OSC overrides before adding. The combined configuration validation request must fit in 2 MiB. Adding chains does not save or run them. ChainPad JSON is not supported.
