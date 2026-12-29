# Receiver lifecycle under load

Separate three costs: TEARDOWN through EOF on finite PCM input, receiver stop with no metrics, and the additional wait when metrics are enabled. In each case, wake the owner directly. Never infer success from a notification: join the worker and inspect its result. Do not skip flush, detach work, increase timeouts or wake by sending fake public traffic.

Use private, per-instance wake handles where OS polling requires them. Bound their count, unwind on creation failure and keep the portable fallback. Idle HTTP has no client deadline. For active clients keep the original deadline, even after a partial operation. Preserve interface checks and worker reaping for the receiver.

Run the same debug profile and generated inputs in alternating order. Include marker checks, partial peers, capacity refusal, cancellation and immediate rebind. Reject regressions in output or cleanup regardless of timing. Distinguish process exit from port reuse and account for client-side polling. Revert any independent optimization that does not hold up. Never infer physical playback or energy results from loopback.
