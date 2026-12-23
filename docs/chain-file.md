# ChainHub Action Chain JSON v1 and v2

[日本語・共通フィールド詳細](chain-file-v1.md) · [User Guide](user-guide.md) · [Key list](keyboard-keys.md)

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

Key messages use page 07. Bits 0–7 of `modifiers` represent left Ctrl, Shift, Alt, Win, then their right counterparts. Reserved combinations are rejected.

```json
{"kind":"keyboard","message":"key_down_up","usage":104,"modifiers":0,"hold_ms":50}
```

Both formats retain `stop_all_chains` for **Stop Other Chains**. The issuing sequence continues after key release and synchronization. Existing [simple](examples/simple.chainhub.json) and [multi-chain](examples/show.chainhub.json) v1 files remain valid.

Both formats allow 512 KiB each for input and normalized output, 128 chains, 16 MIDI slots, 2,048 actions, eight nested loops and 16 call edges along a path. JSON depth is limited to 48, values to 65,536 and individual strings and keys to 16,384 UTF-8 bytes. Duplicate or unknown keys, missing references, cycles, unreachable chains and unused slots are invalid. See the [shared field tables](chain-file-v1.md) for OSC, OBS, MIDI, control actions and value conversions.
