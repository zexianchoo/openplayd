# RTSP control specification

## Purpose

Define the local probe supported by openplayd without claiming playback compatibility.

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

### Requirement: Bounded framing
The receiver SHALL cap each header at 16384 bytes and reject nonzero payload lengths, transfer encoding and duplicate CSeq fields.

#### Scenario: Body declared
- **WHEN** a complete header declares Content-Length 1
- **THEN** the receiver sends 400 and closes the connection

#### Scenario: Incomplete oversized header
- **WHEN** 16384 bytes arrive without a header terminator
- **THEN** the receiver closes the connection without a success response
