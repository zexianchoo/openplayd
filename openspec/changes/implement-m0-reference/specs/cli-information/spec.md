## ADDED Requirements

### Requirement: Standalone receiver information
The executable SHALL recognize the historical -h and -v switches for help and version respectively, with --help and --version aliases. It SHALL report its own identity and only available modes. Run the informational test with `cargo test --locked --test control informational` with and without the discovery feature.

#### Scenario: Single informational switch
- **WHEN** a help or version flag is the only argument
- **THEN** exit zero with explanatory stdout, empty stderr, no listener and no discovery side effects

#### Scenario: Mixed operations
- **WHEN** additional parameters accompany an informational flag
- **THEN** reject the command with nonzero status, no stdout and no echoed input
