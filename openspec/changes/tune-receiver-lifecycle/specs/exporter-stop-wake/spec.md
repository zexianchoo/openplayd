## ADDED Requirements

### Requirement: Wake the metrics endpoint on drop
The Unix exporter SHALL wake on cancellation and on the nearest incomplete request deadline without periodic empty scans when idle.

#### Scenario: Expected behavior
- **WHEN** the exporter is idle or has a partial client when its guard is dropped
- **THEN** close all clients and release the bound address without needing a new scrape

#### Scenario: Refusal or regression
- **WHEN** all slots are occupied or a client trickles bytes
- **THEN** retain the eight-client cap, independent absolute read and write deadlines, and recover without delaying RTSP

Verification: Follow the [T20 evidence and reproduction steps](../../tasks.md).
