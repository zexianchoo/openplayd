## ADDED Requirements

### Requirement: Resolve startup before activation (12.1)

The standalone CLI SHALL apply defaults, at most one startup file, then arguments in order. In receiver mode the first `-rc file` replaces search. Otherwise select the first existing file from `$UXPLAYRC`, `~/.uxplayrc`, `~/.config/uxplayrc`.

The library SHALL accept equivalent typed settings without ambient file reads.

#### Scenario: Home search

- **WHEN** the environment file does not exist
- **THEN** resolve `~` from `XDG_CONFIG_HOMEDIR`, then `HOME`, then the account home where supported. No match leaves defaults.

#### Scenario: File syntax

- **WHEN** a selected file contains one option per line without the leading dash, quoted values, blank lines and leading `#` comments
- **THEN** parse the options preserving quoted values and ignore blank and comment lines.

#### Scenario: Ordered overrides

- **WHEN** the selected file supplies a quoted name and an allow entry and arguments supply another name and allow entry
- **THEN** the argument name wins and both entries reach the library.

#### Scenario: Invalid source

- **WHEN** an explicit file is missing, a selected file is unreadable or an option is invalid or exceeds its bound
- **THEN** exit nonzero with a bounded diagnostic on stderr, without fallback, binding or publication.

### Requirement: Information and debug output

The CLI SHALL print help (`-h`) or its own version (`-v`) on stdout and exit successfully without starting services. Bare `-d` toggles debug from initially off. `-d 1` enables debug without packet data. All diagnostic levels SHALL omit raw payloads, addresses, identifiers, paths, secrets and provider text.

#### Scenario: Debug cannot disclose credentials

- **WHEN** startup rejects a password while debug is enabled
- **THEN** stderr identifies the option class but never includes the supplied value.

#### T11 verification

- Offline: give each candidate a distinct name in a temporary home. Remove winners in order and check all three selections, explicit replacement and no-file defaults. Compare typed settings. Capture both streams for information, double toggle and invalid cases. Expect zero starts for information or errors and zero secret markers anywhere.
- Reference: replay the same files and arguments on v1.73.7. Compare precedence, debug states, streams and exit codes, noting intentional differences.
- Device: verify only the winning name appears after explicit startup and no entry appears for information exits.
