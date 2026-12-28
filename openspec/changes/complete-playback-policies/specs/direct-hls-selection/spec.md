## ADDED Requirements

### Requirement: Direct HLS uses the selected player and actual audio rendition
An enabled direct receiver SHALL support explicit HLS player selection and ordered language preferences. An explicit original-audio request SHALL override environment preferences. Player selection SHALL preserve the source, ownership and cancellation rules of direct playback.

#### Scenario: Language preference survives refresh
- **WHEN** the CLI overrides LANGUAGE=de with fr:es:en and a selected variant offers Spanish and English in changing order
- **THEN** Spanish plays before and after seeking and playlist reload, and a separate English-only session is unaffected

#### Scenario: Original and fallback
- **WHEN** the sender supplies an identified original plus dubbed renditions and the operator explicitly requests original audio
- **THEN** the original plays even with a conflicting environment preference. If no preference matches, use a playable original, otherwise the declared playable default, then the first playable choice in the group. Never label an unknown original as confirmed

#### Scenario: Backend selection
- **WHEN** a supported GStreamer setup selects playbin 2 or 3, or a caller chooses the native direct path
- **THEN** the requested path delivers both tracks through the bounded relay. A missing explicit player, absent playable track or disallowed target causes an explicit refusal, not a silent backend switch or unrestricted fetch

#### Scenario: Replacement during buffering
- **WHEN** a replacement clip uses a different audio group while a prior segment is delayed
- **THEN** only the new group may reach output after commit, and the existing seek, buffering, cancellation and stop limits still hold

#### Verification
For [14.1](../../tasks.md) use a loopback master playlist with independently marked audio for each language and a mismatched group. Compare decoded audio, not just selected labels. Repeat in both CLI and library with no preference, explicit original, missing language, reordered groups and a disabled backend. Run the [continuity harness](../../../implement-direct-airplay-playback/harness.md). Compare against -hls and -lang with an eligible native YouTube sender separately. Missing alternate tracks block that device case.
