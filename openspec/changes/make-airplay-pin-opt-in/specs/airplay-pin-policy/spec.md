## ADDED Requirements

### Requirement: Select the PIN policy explicitly
The receiver SHALL default explicitly started AirPlay modes to guest access without a terminal or PIN and require PIN pairing only under `--pin`.

#### Scenario: Expected behavior
- **WHEN** an operator starts an approved guest route without a terminal, then separately starts it with `--pin`
- **THEN** only the second start requires an operator terminal for fresh enrollment; a verified returning registration is usable only with `--pin --persistent`

#### Scenario: Refusal or regression
- **WHEN** a policy is unsupported, a required terminal is missing, or `--persistent` appears alone
- **THEN** startup stops before bind or discovery with a static diagnostic; no secret is printed to redirected streams

Verification: Exercise all four CLI modes with and without a TTY, invalid orders, repeated flags and unsupported providers. Check that the bare command still only serves local OPTIONS.
