## Context

Target [UxPlay v1.73.7 parser and lifecycle](https://github.com/FDH2/UxPlay/blob/df67c212a433cf6dda3676dd40c097900d24e645/uxplay.cpp) and the [parent inventory](../migrate-uxplay-to-rust/parity.md). Option names below identify reference behavior. Document any CLI spelling differences.

## Decisions

1. The public library validates typed settings and owns start, admission, discovery and stop for each instance. It accepts explicit providers for identity, ports, discovery, challenges and trust. Only the standalone CLI searches files, reads environment and arguments, renders diagnostics and selects an operator terminal. Keep compatibility file search within explicit receiver mode. No configuration file implicitly enables LAN access.
2. Validate policy and resolve identity before binding. Publish only after binding and report actual endpoints. Withdraw before releasing sockets. On partial startup failure unwind only resources owned by that instance. BLE hands data to a separate beacon advertiser, not a media transport.
3. Evaluate device-ID filters before challenges. They do not authenticate a sender. Reuse M8 verification and [M10 11.1](../add-receiver-parity/specs/persistent-pairing/spec.md) for enrollment, key ownership, restart, corruption and revocation. Do not add another trust store. Exercise simulated providers until prerequisites land.

## Risks and differences

Use bounded files, option counts, lists and challenge lifetimes. Keep secrets out of diagnostics even in debug mode. Treat invalid configuration as failure, including a missing explicit file (the reference reports it but exits zero). Record safety, naming and default-scope differences separately from matches. No automatic network or radio tests.
