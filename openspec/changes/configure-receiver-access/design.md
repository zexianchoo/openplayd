## Context

Target [UxPlay v1.73.7 parser and lifecycle](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.cpp) and the [parent inventory](../migrate-uxplay-to-rust/parity.md). Option names below identify reference behavior. Document any CLI spelling differences.

## Decisions

1. The public library validates typed settings and owns start, admission, discovery and stop for each instance. It accepts explicit providers for identity, ports, discovery, challenges and trust. Only the standalone CLI searches files, reads environment and arguments, renders diagnostics and selects an operator terminal. Keep compatibility file search within explicit receiver mode. No configuration file implicitly enables LAN access.
2. Validate policy and resolve identity before binding. Publish only after binding and report actual endpoints. Withdraw before releasing sockets. On partial startup failure unwind only resources owned by that instance. BLE hands data to a separate beacon advertiser, not a media transport.
3. Evaluate device-ID filters before challenges. They do not authenticate a sender. Reuse M8 verification and [M10 11.1](../add-receiver-parity/specs/persistent-pairing/spec.md) for enrollment, key ownership, restart, corruption and revocation. Do not add another trust store. Exercise simulated providers until prerequisites land.

## Risks and differences

Use bounded files, option counts, lists and challenge lifetimes. Keep secrets out of diagnostics even in debug mode. Treat invalid configuration as failure, including a missing explicit file (the reference reports it but exits zero). Record safety, naming and default-scope differences separately from matches. No automatic network or radio tests.

## CLI mapping and implementation boundary

Only an explicit leading `--receiver` selects the compatibility startup parser. Plain `openplayd` still starts the loopback OPTIONS probe on TCP 7000. Existing `--native`, `--mirror`, `--direct`, `--receive` and `--hls` modes do not search receiver files. In the new mode use one of:

~~~sh
openplayd --receiver --check -nh -n 'Living room' -p 8000 -p udp 9000,9010
openplayd --receiver --simulate-discovery -nh -m -p tcp 8000,8010
openplayd --receiver -nh -p tcp 8000,8010
~~~

- Default action: start only the existing loopback OPTIONS listener on the shared control slot (8010 in the third example, dynamic when unspecified). No media listeners or advertising. An effective filter, PIN, password or beacon request fails before binding, rather than running with a weaker policy. An allow list alone is not a restriction.
- `--check` validates settings and identity without binding, writing a handoff, prompting or printing resolved values. Validation does not guarantee an available authentication provider. A sole -h or -v after --receiver, or at top level, bypasses file search.
- `--simulate-discovery` binds the five roles on IPv4 loopback, gives the two records to an in-memory registrar and immediately releases everything. It does not run media, authenticate a sender or send radio traffic. On Unix -ble [FILE] additionally publishes and removes a real temporary handoff at FILE or the selected home/.uxplay.ble. Choose a trusted private directory without an active beacon advertiser. On Unix the immediate parent must not be a symlink or group/world writable. The handoff pins that directory through teardown. Existing files are never replaced. A failed handoff fails this action. Neither activation selector is valid in a file.
- First `-rc FILE` wins, otherwise search UXPLAYRC, home/.uxplayrc and home/.config/uxplayrc in that order. Home uses XDG_CONFIG_HOMEDIR then HOME then the account fallback. A selected file must be regular, not a final symlink, UTF-8 and at most 64 KiB. One option per line with no leading dash. Single or double quotes delimit whole values with spaces. No escaping, inline comments, includes or interpolation. Blank and leading # lines are ignored.
- Options after file selection: -n NAME, -nh, -m [ID], -p [tcp|udp] [PORTS], -ble [FILE], -allow ID, -block ID, -restrict [yes|no], -pw [VALUE], -pin [DIGITS], -d [1]. Option-like values and -- are rejected. Up to 256 options total, 4096 UTF-8 bytes per word, 64 entries per list, 128 bytes per sender ID and 4 to 256 bytes per fixed password. A receiver name including any suffix must fit 50 bytes. Use -nh for long hostnames. The CLI loopback scope has no interface MAC and uses OS randomness unless a fixed ID is selected. Never put real passwords in process arguments or a public startup file.

## Public boundary

Use `openplayd::access::Settings` with explicit identity, ports, admission and discovery policies. Resolve with supplied host, interface and randomness. The returned `Resolved` owns one identity for control and publication. Its `start` method takes the binder, scoped registrar and effective features, not ambient network choices. Guards must own their resources and withdraw on drop. A missing DNS-SD route with a live beacon is visible through `dns_sd_available`. A collision is fatal even with a beacon. Pass provider loss to `require_provider`, which consumes and drops the owner on failure.

`Admission::authorize` consumes one `Connection`. The provider must bind the claimed filter ID and fresh proof to that connection, enforce the supplied monotonic deadline, and recheck revocation at commit. Only a PIN enrollment can request a new registration. The policy never implements cryptography or persistence. Existing native pairing is unchanged: do not assume it supports pre-prompt IDs, fixed PINs or password verification. Native activation, durable registration management and ordinary LAN discovery are separate from the simulation.

No copied upstream code. The CLI uses the existing pinned getrandom 0.4.4 (MIT OR Apache-2.0) as a direct OS randomness dependency and the hostname feature of the existing Unix nix 0.32.0 dependency (MIT). No new package versions.
