//! Shared FM Bridge controls: quiet status refresh, the
//! "… in FM" buttons (connected: primary + action; not connected: outline, opens Settings and the
//! tooltip says what is missing) and the off-thread tactic write.

use crate::state::{BackendBridgeTransport, NavSection, TeamTab, ToastAction, ToastKind};
use crate::views::team::apply_tactic_to_app;
use crate::ArchitectApp;
use gpui_kit::component::button::Button;
use crate::widgets::common::ToggleStyle;
use gpui_kit::component::Sizable;
use gpui_kit::*;
use ta_core::data::{l, pi_name, pi_violations};
use ta_core::live::{ApplyTacticOptions, LiveTactic};
use ta_core::types::{BridgeStatus, Lang};

pub fn bridge_ready(st: &BridgeStatus) -> bool {
    st.ok && st.ready
}

/// Why the bridge cannot be used right now (tooltip of a disconnected "… in FM" button).
pub fn bridge_off_reason(st: &BridgeStatus, lang: Lang) -> &'static str {
    if st.ok {
        l(
            lang,
            "O FM está aberto mas ainda não carregou um jogo.",
            "FM is open but has not loaded a game yet.",
        )
    } else {
        l(
            lang,
            "Precisa do plugin Tactical Bible Bridge dentro do FM (Definições › Integrações).",
            "Needs the Tactical Bible Bridge plugin inside FM (Settings › Integrations).",
        )
    }
}

/// "… in FM" button. Ready: primary, `desc` tooltip, runs `on_ready`. Otherwise: outline, the
/// missing-piece tooltip, and a click opens Settings (where the plugin is installed / checked).
pub fn fm_button(
    app: &ArchitectApp,
    id: impl Into<ElementId>,
    label: &str,
    desc: &str,
    running: bool,
    on_ready: impl Fn(&mut ArchitectApp, &mut Context<ArchitectApp>) + 'static,
    cx: &mut Context<ArchitectApp>,
) -> Button {
    let st = &app.state.bridge_status;
    let ready = bridge_ready(st);
    let tip = if ready {
        desc.to_string()
    } else {
        bridge_off_reason(st, app.state.lang).to_string()
    };
    Button::new(id)
        .small()
        .label(format!("● {label}"))
        .toggle_style(ready)
        .loading(running)
        .tooltip(tip)
        .on_click(cx.listener(move |this, _, _, cx| {
            if bridge_ready(&this.state.bridge_status) {
                on_ready(this, cx);
            } else {
                this.section = NavSection::Settings;
                cx.notify();
            }
        }))
}

/// Re-reads the bridge status off-thread without toasts; re-renders only when it changed.
pub fn spawn_refresh_bridge_status(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    cx.spawn(async move |this, cx| {
        let st = cx
            .background_executor()
            .spawn(async move { BackendBridgeTransport::client(lang).status(true) })
            .await;
        let _ = this.update(cx, |this, cx| {
            if this.state.bridge_status != st {
                this.state.bridge_status = st;
                cx.notify();
            }
        });
    })
    .detach();
}

/// "Refresh tactic from FM": opens the tactic active in FM, with its instructions.
pub fn refresh_tactic_button(
    app: &ArchitectApp,
    id: &'static str,
    cx: &mut Context<ArchitectApp>,
) -> Button {
    let lang = app.state.lang;
    fm_button(
        app,
        id,
        l(lang, "Atualizar tática do FM", "Refresh tactic from FM"),
        l(
            lang,
            "Lê a tática activa no FM (formações, XI, papéis, mentalidade e instruções) e abre-a aqui, no lugar da actual.",
            "Reads FM's active tactic (shapes, XI, roles, mentality and instructions) and opens it here, in place of the current one.",
        ),
        app.analyse_ui.bridge_running,
        spawn_refresh_tactic_from_fm,
        cx,
    )
}

/// Reads FM's active tactic off-thread and opens it in Analyse.
fn spawn_refresh_tactic_from_fm(app: &mut ArchitectApp, cx: &mut Context<ArchitectApp>) {
    if app.analyse_ui.bridge_running {
        return;
    }
    let lang = app.state.lang;
    let squad = app.state.squad.clone();
    app.analyse_ui.bridge_running = true;
    app.state.set_busy(l(lang, "A ler a tática do FM…", "Reading the tactic from FM…"), None);
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move { BackendBridgeTransport::client(lang).read_active_tactic(&squad) })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.analyse_ui.bridge_running = false;
            this.state.clear_busy();
            match res {
                Ok(read) => {
                    let (msg, kind) = refreshed_message(&read, this.state.lang);
                    this.analyse_ui.tac_done = None;
                    apply_tactic_to_app(this, read.tactic, true, cx);
                    this.state.set_toast(msg, kind);
                }
                Err(err) => this.state.set_toast_action(
                    err.to_string(),
                    ToastKind::Error,
                    ToastAction::navigate(
                        this.state.lang.pick("Abrir Definições", "Open Settings"),
                        NavSection::Settings,
                        None,
                        None,
                    ),
                ),
            }
            cx.notify();
        });
    })
    .detach();
}

fn refreshed_message(read: &LiveTactic, lang: Lang) -> (String, ToastKind) {
    let mut gaps = Vec::new();
    if !read.not_in_app.is_empty() {
        let label = l(
            lang,
            "Instruções do FM que a app não tem:",
            "FM instructions the app doesn't have:",
        );
        let names: Vec<String> = read.not_in_app.iter().map(|name| pi_name(name, lang)).collect();
        gaps.push(format!("{label} {}.", names.join(", ")));
    }
    if read.unknown_roles > 0 {
        let label = l(
            lang,
            "Papéis não reconhecidos, trocados pelo papel base:",
            "Roles not recognised, replaced by the basic role:",
        );
        gaps.push(format!("{label} {}.", read.unknown_roles));
    }
    if read.unknown_players > 0 {
        let label = l(
            lang,
            "Jogadores do XI que não estão no plantel da app:",
            "Players in the XI who are not in the app's squad:",
        );
        gaps.push(format!("{label} {}.", read.unknown_players));
    }
    let opened = l(lang, "Tática lida do FM:", "Tactic read from FM:");
    let kind = if gaps.is_empty() { ToastKind::Success } else { ToastKind::Warn };
    (format!("{opened} {}. {}", read.tactic.name, gaps.join(" ")).trim_end().to_string(), kind)
}

/// Writes `state.tactic` into FM (active tactic, or a new one when `create`), off-thread.
pub fn spawn_bridge_tactic(app: &mut ArchitectApp, create: bool, cx: &mut Context<ArchitectApp>) {
    let lang = app.state.lang;
    if app.analyse_ui.bridge_running {
        return;
    }
    if app.state.squad.len() < 11 {
        app.state.set_toast_action(
            l(
                lang,
                "Precisa de pelo menos 11 jogadores no plantel",
                "You need at least 11 players in the squad",
            ),
            ToastKind::Warn,
            ToastAction::navigate(
                l(lang, "Ir para o plantel", "Go to squad"),
                NavSection::Team,
                Some(TeamTab::Squad),
                None,
            ),
        );
        cx.notify();
        return;
    }
    let violations = pi_violations(&app.state.tactic);
    if !violations.is_empty() {
        const SHOWN: usize = 3;
        let mut list: Vec<String> = violations.iter().take(SHOWN).map(|v| v.message(lang)).collect();
        if violations.len() > SHOWN {
            list.push(format!("(+{})", violations.len() - SHOWN));
        }
        app.state.set_toast(
            format!(
                "{} {}",
                l(
                    lang,
                    "Instruções individuais inválidas, nada foi enviado ao FM:",
                    "Invalid player instructions, nothing was sent to FM:",
                ),
                list.join(" · ")
            ),
            ToastKind::Error,
        );
        cx.notify();
        return;
    }
    let tactic = app.state.tactic.clone();
    let squad = app.state.squad.clone();
    app.analyse_ui.bridge_running = true;
    app.state.set_busy(l(lang, "A aplicar a tática no FM…", "Applying the tactic in FM…"), None);
    cx.notify();

    cx.spawn(async move |this, cx| {
        let res = cx
            .background_executor()
            .spawn(async move {
                let mut client = BackendBridgeTransport::client(lang);
                client.apply_tactic(&tactic, &squad, ApplyTacticOptions { create }, |_| {})
            })
            .await;
        let _ = this.update(cx, |this, cx| {
            this.analyse_ui.bridge_running = false;
            this.state.clear_busy();
            let lang = this.state.lang;
            match res {
                Ok(done) => {
                    this.analyse_ui.tac_done = Some(done);
                    this.state.set_toast(
                        l(lang, "Tática aplicada no FM", "Tactic applied in FM"),
                        ToastKind::Success,
                    );
                }
                Err(err) => this.state.set_toast_action(
                    err.to_string(),
                    ToastKind::Error,
                    ToastAction::navigate(
                        this.state.lang.pick("Abrir Definições", "Open Settings"),
                        NavSection::Settings,
                        None,
                        None,
                    ),
                ),
            }
            spawn_refresh_bridge_status(this, cx);
            cx.notify();
        });
    })
    .detach();
}
