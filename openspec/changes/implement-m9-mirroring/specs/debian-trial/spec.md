## ADDED Requirements

### Requirement: Debian 13 trial build
The Linux CI job SHALL build `openplayd` with `discovery,mirroring` in a Debian 13 x86_64 container and offer it as a workflow artifact with the start script, the license, the FairPlay notice and a link to its source revision. It SHALL NOT create a release or use secrets.

#### Scenario: Build checked before upload
- **WHEN** the build finishes
- **THEN** CI runs it in a separate Debian 13 container without a network, and uploads it only if that check passes

### Requirement: Checked start
`try_mirror.sh` SHALL check the binary, `ffplay`, its sound output, the Wayland session, the LAN address, the TCP port and the available memory. It SHALL NOT stop UxPlay, install a service, or start one except when the operator runs `back`.

#### Scenario: Check only
- **WHEN** the operator runs `try_mirror.sh check`
- **THEN** it reports every problem, starts no receiver, and exits nonzero if any check failed
- **AND** a running UxPlay is only noted

#### Scenario: Start
- **WHEN** the operator runs `try_mirror.sh start` in a terminal and every check passes
- **THEN** `openplayd --mirror --sound` runs in that terminal on the reported address until Ctrl+C
- **AND** the video player fills the screen, and the sound player and version checks get no extra option

#### Scenario: Too little memory
- **WHEN** less than 400 MB of memory is available
- **THEN** the script says how much there is and refuses to start

#### Scenario: UxPlay is running
- **WHEN** a `uxplay` process exists, or a user service with `airplay` or `uxplay` in its name is active or restarting, or systemd cannot be asked
- **THEN** `start` refuses and leaves UxPlay running

#### Scenario: No terminal
- **WHEN** `start` runs without a terminal
- **THEN** it refuses, because the PIN could not be shown

### Requirement: One command back to UxPlay
`try_mirror.sh back` SHALL work without a terminal, whether or not openplayd is still running.

#### Scenario: After a stop, a crash or a lost connection
- **WHEN** the operator runs `try_mirror.sh back`
- **THEN** it stops any `openplayd` from its own folder and any player it left behind, starts UxPlay's user service only once they are gone, and reports whether that service is running
- **AND** it does not enable the service

#### Scenario: Unclear service
- **WHEN** there is not exactly one user service with `airplay` or `uxplay` in its name and `SERVICE` is not set
- **THEN** it changes nothing and asks for `SERVICE`

Verification: `scripts/check_debian_bundle.sh openplayd-debian13-x86_64.tar.gz` with Docker, as CI does. Expect each refusal, a clean start and stop, a return after a hangup, a kill and no stop, and a window in a headless Wayland session. This does not test a sender, a TV, a speaker or PipeWire.
