# RTSP control specification

## Purpose

Define the local probe supported by openplayd without claiming playback compatibility.

## Requirements

### Requirement: Local control endpoint
By default openplayd SHALL listen only on 127.0.0.1:7000 without advertising on the LAN.

#### Scenario: Default startup
- **WHEN** the receiver starts without arguments on a free port
- **THEN** a local TCP client can connect and no discovery record is published

#### Scenario: Occupied port and restart
- **WHEN** another instance attempts to start on the same occupied loopback port
- **THEN** it exits nonzero without falling back to another endpoint and the original probe still answers
- **AND** after the original process stops a new instance can answer on that same port

### Requirement: Local probe configuration and diagnostics
The probe SHALL accept only an optional `--port N` with one to five ASCII decimal digits in the range 0 to 65535. It SHALL keep the listener on IPv4 loopback without discovery. Diagnostics SHALL contain only fixed event descriptions and the local listening address, never supplied argument text or request fields.

#### Scenario: OS-assigned port
- **WHEN** the probe starts with `--port 0`
- **THEN** it reports the actual bound loopback address on stderr and accepts local probes there

#### Scenario: Invalid configuration
- **WHEN** the port is missing, malformed, out of range or specified twice, or an unsupported argument is supplied
- **THEN** the process exits nonzero before binding and emits fixed usage text on stderr

### Requirement: Ordered responses
The server SHALL reply to bodyless RTSP/1.0 requests in order, preserve decimal CSeq text, and advertise only OPTIONS.

#### Scenario: Pipelined requests
- **WHEN** a client sends OPTIONS with CSeq 01 followed by PLAY with CSeq 2
- **THEN** it receives 200 with CSeq 01 followed by 501 with CSeq 2, both with zero content length

### Requirement: Bounded framing
The receiver SHALL cap each header at 16384 bytes and reject nonzero payload lengths, transfer encoding and duplicate CSeq fields.

#### Scenario: Body declared
- **WHEN** a complete header declares Content-Length 1
- **THEN** the receiver sends 400 and closes the connection

#### Scenario: Incomplete oversized header
- **WHEN** 16384 bytes arrive without a header terminator
- **THEN** the receiver closes the connection without a success response
