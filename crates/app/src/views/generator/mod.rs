//! My Team › Generate Tactic view wired to `ta_core::planning::generator`.

mod controls;
mod report;

use crate::state::{non_empty, ToastKind};
use crate::widgets::common::{empty_state_card, page_title};
use crate::ArchitectApp;
use controls::{render_controls, sort_players_for_chips};
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::{ActiveTheme, Sizable, StyledExt};
use gpui_kit::*;
use report::{render_candidate_list, render_report_column};
use std::collections::HashSet;
use ta_core::planning::{filter_generator_pool, generate_tactic};
use ta_core::types::{GeneratorConfig, GeneratorResult, Lang, Tactic};

/// View-local UI state for the Tactic Generator.
#[derive(Debug, Clone)]
pub struct GeneratorViewState {
    pub config: GeneratorConfig,
    pub result: Option<GeneratorResult>,
    /// The active tactic when `result` was generated, when it was really in use: the switch cost
    /// is measured against it, not against whatever "View on pitch" later applies.
    pub baseline: Option<Tactic>,
    pub pick: usize,
    /// Calibrate complexity, team instructions and player instructions to the loaded league context.
    pub use_league_context: bool,
    /// User explicitly clicked an objective button (stops auto-syncing from `league_ctx`).
    pub expect_manual: bool,
}

impl Default for GeneratorViewState {
    fn default() -> Self {
        Self {
            config: GeneratorConfig::default(),
            result: None,
            baseline: None,
            pick: 0,
            use_league_context: true,
            expect_manual: false,
        }
    }
}

/// Runs `generate_tactic` off-thread with busy indicator and stores the result.
pub fn spawn_generate_tactic(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    let mut cfg = app.gen_ui.config.clone();
    cfg.fit_mode = app.state.fit_mode;
    cfg.league = app
        .gen_ui
        .use_league_context
        .then(|| app.state.league_ctx.clone())
        .flatten();

    let filtered = filter_generator_pool(&app.state.squad, non_empty(&app.state.my_club), &cfg);
    if filtered.eligible.len() < 11 {
        app.state.set_toast(
            lang.pick(
                "São precisos pelo menos 11 jogadores elegíveis no clube.",
                "At least 11 eligible players at the club are needed.",
            ),
            ToastKind::Warn,
        );
        cx.notify();
        return;
    }
    let squad = filtered.eligible;
    let elig_ids: HashSet<&str> = squad.iter().map(|p| p.id.as_str()).collect();
    cfg.must.retain(|id| elig_ids.contains(id.as_str()));
    cfg.youth.retain(|id| elig_ids.contains(id.as_str()));
    if cfg.star.as_deref().is_some_and(|id| !elig_ids.contains(id)) {
        cfg.star = None;
    }
    // `filtered.eligible` already removed manually excluded players; clear exclude so `generate_tactic`
    // doesn't scan it a second time.
    cfg.exclude.clear();
    let baseline = app.state.has_tactic().then(|| app.state.tactic.clone());
    cfg.current = baseline.clone();
    app.state.set_busy(
        lang.pick(
            "A gerar tática ideal para o plantel…",
            "Generating optimal tactic for your squad…",
        ),
        Some(0.25),
    );
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move { generate_tactic(&squad, &cfg, lang, |_| {}) })
            .await;

        let _ = this.update(cx, |this, cx| {
            this.state.clear_busy();
            match res {
                Some(gen) => {
                    let msg = format!(
                        "{} ({} {})",
                        this.state
                            .lang
                            .pick("Tática gerada", "Tactic generated"),
                        gen.considered,
                        this.state.lang.pick("pares avaliados", "pairs evaluated")
                    );
                    this.gen_ui.result = Some(gen);
                    this.gen_ui.baseline = baseline;
                    this.gen_ui.pick = 0;
                    this.state.set_toast(msg, ToastKind::Success);
                }
                None => {
                    this.state.set_toast(
                        this.state.lang.pick(
                            "Não foi possível gerar uma tática com este plantel.",
                            "Could not generate a tactic with this squad.",
                        ),
                        ToastKind::Error,
                    );
                }
            }
            cx.notify();
        });
    })
    .detach();
}

/// Renders the My Team › Generate Tactic view.
pub fn render_generator(app: &ArchitectApp, cx: &mut Context<ArchitectApp>) -> impl IntoElement {
    let lang = app.state.lang;
    let squad = &app.state.squad;

    if squad.len() < 11 {
        return screen(lang, cx, div().v_flex().w_full().child(empty_state_card(
            lang.pick("Carregue o plantel primeiro", "Load your squad first"),
            lang.pick(
                "O gerador monta uma tática completa à volta do teu plantel: formas IP/OOP, XI húngaro, 27 instruções com justificação, bolas paradas, profundidade, reforços e 3 alternativas.",
                "The generator builds a complete tactic around your squad: IP/OOP shapes, Hungarian XI, all 27 instructions with reasons, set pieces, depth, weak spots, and 3 alternatives.",
            ),
            Some(
                Button::new("gen-read-save")
                    .primary()
                    .small()
                    .label(lang.pick("Ler save agora", "Read save now"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.spawn_read_save_now(cx);
                    }))
                    .into_any_element(),
            ),
            cx,
        )));
    }

    let cfg = &app.gen_ui.config;
    let filtered = filter_generator_pool(squad, non_empty(&app.state.my_club), cfg);
    let mut chip_cfg = cfg.clone();
    chip_cfg.exclude.clear();
    let club_pool = filter_generator_pool(squad, non_empty(&app.state.my_club), &chip_cfg).eligible;
    let by_quality = sort_players_for_chips(&club_pool);

    let mut left_col = render_controls(app, &by_quality, &filtered, cx);

    let Some(res) = &app.gen_ui.result else {
        return screen(
            lang,
            cx,
            div()
                .h_flex()
                .w_full()
                .items_start()
                .gap_4()
                .child(left_col)
                .child(div().flex_1().min_w_0().child(empty_state_card(
                    lang.pick("Gerar tática à medida", "Generate a tailored tactic"),
                    lang.pick(
                        "Escolha o modo de avaliação, objetivo, lesões/indisponíveis ou jogador-estrela e clique em Gerar tática.",
                        "Pick your scoring mode, objective, unavailable/injured players or star player and click Generate tactic.",
                    ),
                    None,
                    cx,
                ))),
        );
    };

    let mut all_candidates = Vec::with_capacity(1 + res.alts.len());
    all_candidates.push(&res.main);
    for alt in &res.alts {
        all_candidates.push(alt);
    }
    let picked_idx = app.gen_ui.pick.min(all_candidates.len().saturating_sub(1));
    let cand = all_candidates[picked_idx];

    left_col = left_col.child(render_candidate_list(&all_candidates, picked_idx, lang, cx));

    let report_squad = if filtered.eligible.len() >= 11 {
        filtered.eligible.as_slice()
    } else {
        squad.as_slice()
    };
    let youth_set: HashSet<&str> = cfg.youth.iter().map(String::as_str).collect();
    let right_col = render_report_column(app, res, cand, report_squad, &youth_set, cx);

    screen(
        lang,
        cx,
        div()
            .h_flex()
            .w_full()
            .items_start()
            .gap_4()
            .child(left_col)
            .child(right_col),
    )
}

/// Screen header (`.top h2` + subtitle) above the generator body.
fn screen(lang: Lang, cx: &App, body: Div) -> Div {
    let theme = cx.theme();
    div()
        .v_flex()
        .w_full()
        .gap_4()
        .child(
            div()
                .v_flex()
                .gap_1()
                .child(page_title(lang.pick("Gerar tática", "Generate tactic"), cx))
                .child(div().text_sm().text_color(theme.muted_foreground).child(lang.pick(
                    "Uma tática completa feita à volta do teu plantel, pronta a copiar para o FM27.",
                    "A complete tactic built around your squad, ready to copy into FM27.",
                ))),
        )
        .child(body)
}
