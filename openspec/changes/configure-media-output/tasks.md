## 13. M12 media output

[Parent tasks](../migrate-uxplay-to-rust/tasks.md) · [T12](../migrate-uxplay-to-rust/testing.md#acceptance-matrix) · [Issues](proposal.md#impact)

- [ ] 13.1 [Output routing and synchronization](specs/output-routing-sync/spec.md): verify sink selection, suppression, latency and both clocks.
- [ ] 13.2 [Session gain curve](specs/session-gain-curve/spec.md): extend 11.4 and measure initial, flat and tapered levels.
- [ ] 13.3 [Renderer selection](specs/renderer-selection/spec.md): qualify decode, conversion, color and both sink branches.
- [ ] 13.4 [Display and frame reporting](specs/display-frame-reporting/spec.md): extend 11.5 and verify window behavior, rates and reports.

Begin each task with a failing offline case. Exercise an independent Rust caller and the standalone CLI against the same fixtures. Record all three [evidence sets](design.md#t12-evidence) before closing a row. No results yet.
