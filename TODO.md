# Later iterations

Generator / analysis ideas deferred from issue #7 (team judgement) and the BusttheNet FM27 notes.

- [ ] Generator plan reasons: a short EN+PT summary of the team plan (box attackers, creators, rest-defence, chosen OOP plan) at the top of the generator report.
- [ ] Generator tests for finisher-heavy, creator-heavy and screen (DM) squads, like the no-striker test in `crates/core/src/planning/mod.rs`.
- [ ] Role/duty search inside the team-level local search (`improve` in `crates/core/src/planning/generator.rs` only changes players today).
- [ ] Meta-attribute baseline: flag XI players below 12 in Stamina, Aggression, Work Rate, Acceleration, Concentration, Determination; add Pace and Anticipation for a high line. Check first whether `scoring.rs`/`audit.rs` already apply a minimum.
- [ ] Balance audit warnings (e.g. "No width on the left flank") in the generator objective; today they only move `bal` slightly, so the search can trade one Warn for another.
- [ ] Diagnosis: "high possession, few clear chances" (camping against a low block) → Work Ball Into Box, Inverted Wingers / Wide Forwards with low crosses, or one mentality notch down.
- [ ] Defaults to keep complexity low: Crossing Balanced, Attacking Transition Counter-Attack, avoid Work Ball Into Box and focus-play instructions unless the plan needs them.
- [ ] Training cadence suggestions (pre-season boot camp, Tactical Understanding focus until the system is learned). Do not hard-code third-party TE percentages without an FM27 source.
