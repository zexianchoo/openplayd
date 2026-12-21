# RTSP control specification

## Purpose

Define the default OPTIONS probe, also used by opt-in discovery. The separate loopback-only `--receive` profile follows the [clear ingress contract](../../changes/integrate-receiver-runtime/specs/clear-ingress/spec.md). Neither mode establishes device compatibility.

## Requirements

### Requirement: Local control endpoint
By default openplayd SHALL listen only on 127.0.0.1:7000 without advertising on the LAN.

#### Scenario: Default startup
- **WHEN** the receiver starts without arguments on a free port
- **THEN** a local TCP client can connect and no discovery record is published

### Requirement: Ordered responses
The server SHALL reply to bodyless RTSP/1.0 requests in order, preserve decimal CSeq text, and advertise only OPTIONS.

#### Scenario: Pipelined requests
- **WHEN** a client sends OPTIONS with CSeq 01 followed by PLAY with CSeq 2
- **THEN** it receives 200 with CSeq 01 followed by 501 with CSeq 2, both with zero content length

#### Scenario: Split or coalesced probes
- **WHEN** two valid probes arrive together or split at any byte boundary, including inside the header terminator
- **THEN** the same two responses are returned in order with the original CSeq digits

### Requirement: Bounded framing
The receiver SHALL cap each header at 16384 bytes including the terminator. It SHALL require a single decimal CSeq in the unsigned 32-bit range and allow only absent Content-Length or one Content-Length with value `0`. It SHALL reject Transfer-Encoding and close on invalid framing without dispatching trailing bytes.

#### Scenario: Body declared
- **WHEN** a complete header declares Content-Length 1
- **THEN** the receiver sends 400 and closes the connection

#### Scenario: Incomplete oversized header
- **WHEN** 16384 bytes arrive without a header terminator
- **THEN** the receiver closes the connection without a success response

#### Scenario: Complete header at the limit
- **WHEN** a valid OPTIONS header ends at byte 16383 or 16384
- **THEN** the receiver sends 200 and applies a fresh header budget to the next request

#### Scenario: Early EOF
- **WHEN** the client closes its write side partway through a header
- **THEN** no response is sent for the partial request

#### Scenario: Invalid header followed by a valid probe
- **WHEN** a complete header with a bare line break in the request line, duplicate CSeq or Content-Length fields, or an out-of-range CSeq precedes another probe
- **THEN** the receiver returns one 400 and closes without processing the probe
