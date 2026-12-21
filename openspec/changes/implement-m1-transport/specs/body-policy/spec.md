## ADDED Requirements

### Requirement: Zero-byte payload limit on every method
The probe SHALL accept only an absent Content-Length or one value equal to `0` after trimming spaces and tabs. It SHALL reject Transfer-Encoding, duplicate Content-Length and all other length values before method dispatch. The set of methods allowed to carry a body SHALL be empty.

#### Scenario: Bodyless probes remain valid
- **WHEN** one valid OPTIONS request has `Content-Length: 0` and the following valid OPTIONS request omits it
- **THEN** both requests receive ordered 200 responses with `Content-Length: 0`

#### Scenario: A body is declared on a supported or unsupported method
- **WHEN** OPTIONS or PLAY declares a length of 1 and a valid probe follows the header or payload
- **THEN** the receiver sends one 400 and closes without interpreting any trailing bytes as another command

#### Scenario: Ambiguous framing is terminal
- **WHEN** a complete request includes two length fields even with identical zero values, `Content-Length: 00`, or any Transfer-Encoding
- **THEN** the receiver returns a single 400 and closes even if a complete probe is buffered

### Requirement: Separate approval for payload support
A body-aware implementation SHALL require a separate reviewed change to `rtsp-control` specifying the method, media type, maximum byte count, read deadline and failure behavior. The [candidate policy](../../../migrate-uxplay-to-rust/m1-transport.md#proposed-body-policy-23-not-enabled) SHALL NOT enable a body handler or expand the advertised methods in M1.

#### Scenario: Reviewing the proposed exception
- **WHEN** evaluating the initial proposal for RTSP SET_PARAMETER with `text/parameters`
- **THEN** the proposal limits that combination to 1–4096 bytes under a single 15-second body deadline, leaves all other combinations at zero bytes and requires tests at 0, 1, 4096 and 4097 bytes before enablement

#### Scenario: No separate change has been approved
- **WHEN** a sender declares a nonzero length even for the proposed combination
- **THEN** the current zero-byte rule still applies and the probe does not advertise SET_PARAMETER

#### Verification

[Issue #2](https://github.com/zexianchoo/openplayd/issues/2) · [Parent task 2.3](../../../migrate-uxplay-to-rust/tasks.md#2-m1-transport) · [T1](../../../migrate-uxplay-to-rust/testing.md#acceptance-matrix)

```sh
cargo test --locked --lib transport::replay::probe_and_pipeline
cargo test --locked --lib transport::replay::invalid_frame
cargo test --locked --lib transport::replay::unsupported_methods
cargo test --locked --test control rejects_payload_and_closes
cargo test --locked --test control proposed_set_parameter_payloads_remain_disabled
```

Review the candidate against the [current contract](../../../../specs/rtsp-control/spec.md). The limits above are proposal criteria only. The tests exercise current bodyless behavior, not a future handler.
