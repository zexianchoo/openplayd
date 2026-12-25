## ADDED Requirements

### Requirement: Closed native pairing routes
Before authorization the native parser SHALL accept only these RTSP/1.0 requests, matching method and path exactly:

| Request | Body bytes | Body Content-Type |
| --- | --- | --- |
| `OPTIONS *` | 0 | none |
| `GET /info` | 0 to 1024 | `application/x-apple-binary-plist` |
| `POST /pair-pin-start` | 0 | none |
| `POST /pair-setup` | 1 to 4096 | `application/octet-stream` or `application/x-apple-binary-plist` |
| `POST /pair-verify` | 1 to 4096 | `application/octet-stream` |

#### Scenario: Recorded request shapes
- **WHEN** a sender issues `/info` with 70 bytes, `/pair-verify` with 37 bytes and `/pair-setup` with 9 then 457 bytes, split at any byte boundary
- **THEN** each request is yielded once, in order, with its exact body
- **AND** `/info` is accepted before pairing because the recorded sender opens each connection with it

#### Scenario: A Mac opens with OPTIONS
- **WHEN** a sender sends `OPTIONS *` before pairing
- **THEN** reply 200 with its CSeq and no body, keep the connection open and leave the pairing state and deadline unchanged

#### Scenario: Route outside the table
- **WHEN** a complete valid header names any other method or path, including `/fp-setup`, `/info?x` or `SETUP`
- **THEN** the receiver replies 470 with the request CSeq and closes without yielding a request

### Requirement: Separate parser with opaque bodies
The native parser SHALL be separate from the default probe and the `--receive` publisher, whose wire behavior SHALL NOT change. It SHALL yield the route, content type and body without interpreting the body, and SHALL NOT include body bytes in debug output or errors.

#### Scenario: Request logged for diagnosis
- **WHEN** a yielded request is formatted for debugging
- **THEN** the output gives its route, content type and body length but no body bytes

#### Scenario: Pairing request sent to an existing mode
- **WHEN** a sender declares a pairing body to the default probe
- **THEN** the probe still returns its bodyless 400 and closes

### Requirement: Native request framing
The parser SHALL cap each header at 4096 bytes including the terminator. It SHALL require one unsigned 32-bit decimal CSeq. An absent Content-Length SHALL mean zero. A present one SHALL occur once, in decimal digits without a sign or leading zero. Transfer-Encoding SHALL be rejected.

#### Scenario: Header limit
- **WHEN** a valid header ends at byte 4096, and separately 4096 bytes arrive without a terminator
- **THEN** the first is accepted and the second gets 400 and closes

#### Scenario: Ambiguous framing before a valid request
- **WHEN** a header has duplicate Content-Length, CSeq or Content-Type fields, a signed or zero-padded length, or Transfer-Encoding, and a valid request follows
- **THEN** the receiver sends one 400 and closes without yielding either request

### Requirement: Terminal native refusals
The parser SHALL validate the whole header before reserving or waiting for a body. Every refusal SHALL close the connection, with the first matching reply:

| Condition | Reply |
| --- | --- |
| Header malformed, ambiguous or over the cap | 400 without CSeq |
| Route not listed | 470 |
| Body over the route limit | 413 |
| Required body empty | 400 |
| Body Content-Type missing or not listed | 415 |

#### Scenario: Exact limit and one byte over
- **WHEN** a route receives a body at its maximum, and separately a declaration one byte larger or too large to represent
- **THEN** the first is yielded and the second gets 413 from the header alone, with no body storage reserved

### Requirement: Native read deadlines
One 15-second deadline SHALL cover a whole request, header and body, from its first byte. Partial reads SHALL NOT extend it. Between requests the caller SHALL supply an idle limit, capped at 300 seconds, so a person can enter a PIN. Expiry or EOF inside a request SHALL end the connection without a reply.

#### Scenario: Slow sender
- **WHEN** a sender keeps sending single bytes but does not finish the request before the deadline
- **THEN** reading fails with a timeout and nothing is yielded

#### Scenario: Requests kept permanently in flight
- **WHEN** a sender always has a partial request pending, or stops reading replies
- **THEN** the connection still closes at the pairing deadline before authorization, or at grant expiry after it

#### Scenario: Waiting for a PIN
- **WHEN** a sender completes `/pair-pin-start` and pauses for longer than the request deadline but less than the idle limit
- **THEN** its next request is still accepted with a fresh request deadline

### Requirement: Ordered native replies and encryption boundary
The receiver SHALL answer each yielded request once, before reading another, echoing its CSeq digits and giving an exact Content-Length. Bodies SHALL carry one of the two media types above. The transport SHALL release the socket for encrypted framing only after the last plaintext reply is written and only if no further plaintext is buffered.

#### Scenario: Clean switch
- **WHEN** the final pairing reply has been written and no bytes are buffered
- **THEN** the caller receives the socket and this plaintext parser reads nothing more from it

#### Scenario: Plaintext pipelined past pairing
- **WHEN** bytes following the final pairing request are already buffered, or that request is still unanswered
- **THEN** the switch fails and the connection closes

### Requirement: Encrypted control after pairing
After authorization the receiver SHALL accept only authenticated encrypted frames on that connection, applying the same request framing, limits and 15-second deadline to their contents. It SHALL answer `/info` and refuse every other request with 501 and close. It SHALL close when the grant expires.

#### Scenario: Session request before a media contract exists
- **WHEN** an authorized sender issues `SETUP` or any route other than `/info`
- **THEN** the receiver replies 501 over the encrypted channel, closes and allocates no output

#### Scenario: Unauthenticated bytes after pairing
- **WHEN** plaintext or a frame that fails authentication arrives after the switch
- **THEN** the connection closes without a reply

#### Verification

[Task 9.1](../../tasks.md) · [Issue #20](https://github.com/zexianchoo/openplayd/issues/20)

```sh
cargo test --locked --lib native
cargo test --locked --test control
cargo test --locked --test ingress
cargo test --locked --features discovery,pairing --test native
```

The first command uses synthetic bodies on loopback and performs no cryptography. The next two are regressions for the unchanged modes. The last pairs over loopback with the provider crate's own sender. None is evidence that a device can pair. Media routes are outside this contract.
