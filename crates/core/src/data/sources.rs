//! Public sources behind the curated tactical knowledge (ported from the web `sources.ts`).

/// One public reference (official article, guide, engine test or forum thread).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Source {
    pub id: &'static str,
    pub title: &'static str,
    pub publisher: &'static str,
    pub url: &'static str,
}

/// All public sources, in the order they appear in the web project.
pub const SOURCES: &[Source] = &[
    Source { id: "si-fm26-tactics", title: "In Possession & Out of Possession: FM26's New Tactical Evolution", publisher: "Sports Interactive", url: "https://www.footballmanager.com/news/possession-out-possession-fm26s-new-tactical-evolution" },
    Source { id: "si-fm27-effectiveness", title: "Tactical Effectiveness: Understanding FM27's Key New Feature", publisher: "Sports Interactive", url: "https://www.footballmanager.com/the-dugout/tactical-effectiveness-understanding-fm27s-key-new-feature" },
    Source { id: "si-fm27-tweaks-me", title: "FM27 Tactical Tweaks and Match Engine Upgrades", publisher: "Sports Interactive", url: "https://www.footballmanager.com/fm27/features/fm27-tactical-tweaks-and-match-engine-upgrades" },
    Source { id: "fmportugal-fm27-tweaks", title: "FM27 Tactical Tweaks: what each one changes in a match", publisher: "FMPortugal", url: "https://fmportugal.net/en/ajustes-taticos-fm27/" },
    Source { id: "fm-match-lab-tweaks", title: "Fm-Match-Lab study 8: Tactical Tweaks", publisher: "caiograco (GitHub)", url: "https://github.com/caiograco289/Fm-Match-Lab/blob/main/docs/studies/08-tactical-tweaks.md" },
    Source { id: "metafm-tempo-passing-width", title: "FM27 tempo, passing and width: what tested tactics share", publisher: "metaFM", url: "https://metafm.net/guides/fm27-tempo-passing-width" },
    Source { id: "metafm-pressing-line", title: "FM27 pressing and defensive line: what tested tactics share", publisher: "metaFM", url: "https://metafm.net/guides/fm27-pressing-and-defensive-line-settings" },
    Source { id: "metafm-long-ball", title: "FM27 long ball and route one: does direct play work?", publisher: "metaFM", url: "https://metafm.net/guides/fm27-long-ball-route-one-tactics" },
    Source { id: "metafm-counter-attack", title: "FM27 counter-attack tactics", publisher: "metaFM", url: "https://metafm.net/guides/fm27-counter-attack-tactics" },
    Source { id: "fmdelicious-attribute-index", title: "FM27 Attribute Index (Final): Best Attributes for Every Position", publisher: "FMDelicious", url: "https://fmdelicious.com/forum/topic/14099/fm27-attribute-index-final-best-attributes-for-every-position-tested-on-7-million-matches" },
    Source { id: "fmportugal-position-rating", title: "Out of possession position in FM27", publisher: "FMPortugal", url: "https://fmportugal.net/en/posicao-sem-bola-fm27/" },
    Source { id: "metafm-player-roles", title: "FM27 player roles explained: what tested tactics use", publisher: "metaFM", url: "https://metafm.net/guides/fm27-player-roles-explained" },
    Source { id: "fmdelicious-dissection", title: "FM27 Tactical Dissection: 308,448 Matches, One META Tactic", publisher: "FMDelicious", url: "https://fmdelicious.com/forum/topic/12119/fm27-tactical-dissection-308-448-matches-one-meta-tactic-some-surprising-results" },
    Source { id: "bustthenet-crossing", title: "How to exploit crossing on FM27", publisher: "BusttheNet Gaming", url: "https://www.youtube.com/watch?v=yvD9x0AwNHw" },
    Source { id: "fmdelicious-in-match-playbook", title: "FM27 In-Match Playbook: what should you change when losing, winning or down to 10 men", publisher: "FMDelicious", url: "https://www.fmdelicious.com/forum/topic/13792/fm27-in-match-playbook-what-should-you-change-when-losing-winning-or-down-to-10-men/1" },
    Source { id: "sortitoutsi-fm26-tactics", title: "FM26 New Tactics Revealed", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/74556/fm-26-new-tactics-revealed" },
    Source { id: "sortitoutsi-fm26-roles", title: "Updated FM26 Player Roles Revealed", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/74008/updated-fm26-player-roles-revealed" },
    Source { id: "sortitoutsi-fm26-role-attrs", title: "FM26 Important Attributes for Every Role", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/75078/fm26-important-attributes-for-every-role" },
    Source { id: "sortitoutsi-player-roles-tool", title: "FM Player Roles & Attributes Reference Tool", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/tools/player-roles" },
    Source { id: "sortitoutsi-fm27-training-tactics", title: "FM27 Training and Tactics: New System Breakdown", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/77912/fm27-training-and-tactics-new-system" },
    Source { id: "sortitoutsi-fm27-me-tweaks", title: "FM27 Match Engine and Tactical Tweaks", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/77885/fm27-match-engine-and-tactical-tweaks" },
    Source { id: "sortitoutsi-fm27-effectiveness-test", title: "Full Analysis and Testing of Tactical Effectiveness and Tactical Understanding", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/78377/full-analysis-and-testing-of-tactical-effectiveness-and-tactical-understanding" },
    Source { id: "sortitoutsi-fm27-decay-test", title: "How to Stop Your Squad From Forgetting Your Tactic: Mastering FM27's Training & Tactical Effectiveness", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/78794/how-to-stop-your-squad-from-forgetting-your-tactic-mastering-fm27s-training-tactical-effectiveness" },
    Source { id: "fmportugal-fm27-attributes", title: "Most important attributes in FM27: what each one is worth, according to the tests", publisher: "FMPortugal", url: "https://fmportugal.net/en/atributos-mais-importantes-fm27/" },
    Source { id: "fmportugal-fm27-oop-position", title: "Out of possession position in FM27: it counts far less than the in-possession one", publisher: "FMPortugal", url: "https://fmportugal.net/en/posicao-sem-bola-fm27/" },
    Source { id: "sortitoutsi-fm27-attr-test", title: "FM27 Attribute Test: Tactical Understanding, Training System & Engine Reverse-Engineering", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/78219/fm27-attribute-test-tactical-understanding-training-system-preset-tactics-ai-reverse-engineering-engine-for-test" },
    Source { id: "sortitoutsi-oi-guide", title: "FM26 Guide: Opposition Instructions", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/76647/fm26-guide-opposition-instructions" },
    Source { id: "sortitoutsi-mentality-ladder", title: "The Mentality Ladder (Part 2)", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/content/11189/the-mentality-ladder-part-2" },
    Source { id: "sortitoutsi-fm26-set-pieces", title: "FM26 / FM27 Set Pieces Downloads & Routines Hub", publisher: "Sortitoutsi", url: "https://sortitoutsi.net/football-manager-2026-downloads/type/set_piece" },
    Source { id: "si-forums-lines-diamonds", title: "Lines and Diamonds: The Tactician's Handbook", publisher: "Sports Interactive Forums", url: "https://community.sigames.com/forums/topic/345094-lines-and-diamonds-the-tacticians-handbook-for-football-manager-2015/" },
    Source { id: "si-forums-tactics", title: "Sports Interactive Forums — Tactics, Training & Strategies", publisher: "Sports Interactive Forums", url: "https://community.sports-interactive.com/forums/" },
    Source { id: "bustthenet-rest-defence", title: "BustTheNet — Rest Defence, High Lines & Positional Play", publisher: "BustTheNet (Daljit / Rashidi)", url: "https://www.youtube.com/@BusttheNet" },
    Source { id: "strikerless-fm26-engine", title: "Creating Tactics & Verticality in the Dual-Shape Engine", publisher: "Guido Merry (Strikerless)", url: "https://strikerless.com/" },
    Source { id: "crusadertsar-hybrid-oop", title: "Hybrid IP/OOP Shapes, Compact Pressing & Player Traits", publisher: "Ihor Crusadertsar", url: "https://www.footballmanager.com/the-dugout" },
    Source { id: "dlp-role-mechanics", title: "Granular Role Mechanics & Space Occupation", publisher: "The Deep Lying Playmaker", url: "https://www.youtube.com/@TheDeepLyingPlaymaker" },
    Source { id: "mustermann-moneyball", title: "Moneyball Clinic & Percentile Player Evaluation", publisher: "MustermannFM", url: "https://www.youtube.com/@MustermannFM" },
    Source { id: "fmstag-pvi", title: "The Player Value Index (PVI) & Statistical Benchmarking", publisher: "FM Stag", url: "https://fmstag.com/" },
    Source { id: "syc-scouting", title: "Market-Inefficiency Scouting & Full-Detail Data Hygiene", publisher: "Second Yellow Card", url: "https://www.youtube.com/@SecondYellowCard" },
    Source { id: "ebfm-training-growth", title: "Empirical Training, Professionalism & Youth Growth Curves", publisher: "Evidence Based Football Manager", url: "https://www.youtube.com/@EvidenceBasedFootballManager" },
    Source { id: "cleon-touchline", title: "Youth Development Pipelines & Game Model Stability", publisher: "Cleon (View From The Touchline)", url: "https://viewfromthetouchline.com/" },
    Source { id: "maddux-cautious-possession", title: "The Second Coming of Jesus (Arribas): Cautious Possession & FM27 OOP/OI Mechanics", publisher: "Maddux (@GRMFM)", url: "https://madduxfm.substack.com/p/the-second-coming-of-jesus-arribas" },
];

/// Source ids backing the confirmed role attribute lists (`AttrSrc::Conf`).
pub const ROLE_ATTR_SOURCES: &[&str] = &[
    "si-fm26-tactics",
    "sortitoutsi-fm26-roles",
    "sortitoutsi-fm26-role-attrs",
    "sortitoutsi-player-roles-tool",
];

/// Look up a source by id.
pub fn source_by_id(id: &str) -> Option<&'static Source> {
    SOURCES.iter().find(|s| s.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_attr_sources_resolve_and_ids_are_unique() {
        for id in ROLE_ATTR_SOURCES {
            assert!(source_by_id(id).is_some(), "unknown source {id}");
        }
        for (i, s) in SOURCES.iter().enumerate() {
            assert!(s.url.starts_with("https://"));
            assert!(SOURCES[..i].iter().all(|p| p.id != s.id), "duplicate {}", s.id);
        }
    }
}
