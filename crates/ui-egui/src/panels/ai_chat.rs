use super::{SlideApp, Ui, Value, json, run};
use craft::i18n::Word;
use craft::theme::Variant;
use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Outcome as _, Show as _, Sizing};
use craft::ui::display::{Divider, Shade, Text};
use craft::ui::text::TextField;
use std::sync::mpsc::{self, Receiver};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiRole {
    User,
    Assistant,
    System,
}

#[derive(Clone, Debug)]
pub struct AiMessage {
    pub role: AiRole,
    pub text: String,
}

#[derive(Clone, Debug)]
pub struct AiAction {
    pub command: String,
    pub params: Value,
}

#[derive(Clone, Debug)]
pub struct AiReply {
    pub summary: String,
    pub actions: Vec<AiAction>,
    pub credits_used: u32,
}

pub struct AiChatState {
    pub messages: Vec<AiMessage>,
    pub draft: String,
    pub endpoint: String,
    pub api_key: String,
    pub credits: u32,
    pub show_settings: bool,
    pub pending: Option<Receiver<AiReply>>,
}

impl Default for AiChatState {
    fn default() -> Self {
        Self {
            messages: vec![AiMessage {
                role: AiRole::Assistant,
                text: "Hi! I'm Forma AI. Tell me what slide to create, polish, or restyle.".into(),
            }],
            draft: String::new(),
            endpoint: "http://127.0.0.1:4173/api/ai-chat".into(),
            api_key: String::new(),
            credits: 25,
            show_settings: false,
            pending: None,
        }
    }
}

pub(crate) fn ai_chat(app: &mut SlideApp, ui: &mut Ui) {
    drain_reply(app);
    render_header(app, ui);
    Divider::horizontal().show(ui);
    render_quick_actions(app, ui);
    Divider::horizontal().show(ui);
    render_messages(app, ui);
    Divider::horizontal().show(ui);
    render_composer(app, ui);
}

pub(crate) fn drain_reply(app: &mut SlideApp) {
    let reply = {
        let Some(rx) = app.ai_chat.pending.as_ref() else {
            return;
        };
        match rx.try_recv() {
            Ok(reply) => Some(reply),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                app.ai_chat.pending = None;
                return;
            }
        }
    };
    app.ai_chat.pending = None;
    let Some(reply) = reply else { return };
    for action in reply.actions {
        run(app, &action.command, action.params);
    }
    app.ai_chat.credits = app.ai_chat.credits.saturating_sub(reply.credits_used);
    app.ai_chat.messages.push(AiMessage {
        role: AiRole::Assistant,
        text: reply.summary,
    });
}

fn render_header(app: &mut SlideApp, ui: &mut Ui) {
    ui.horizontal(|ui| {
        Text::new(Word::plain(format!("Forma AI · {} credits", app.ai_chat.credits))).show(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let label = if app.ai_chat.show_settings { "Hide Key" } else { "Plan / Key" };
            if Button::new(Word::plain(label)).show(ui).response().clicked() {
                app.ai_chat.show_settings = !app.ai_chat.show_settings;
            }
        });
    });
    if app.ai_chat.show_settings {
        let ep_hint = Word::plain("Forma endpoint URL");
        TextField::new(ep_hint, Bind::bound(&mut app.ai_chat.endpoint))
            .placeholder(ep_hint)
            .sizing(Sizing::FillWidth)
            .show(ui);
        let key_hint = Word::plain("Forma Pro / API Key (optional)");
        TextField::new(key_hint, Bind::bound(&mut app.ai_chat.api_key))
            .placeholder(key_hint)
            .sizing(Sizing::FillWidth)
            .show(ui);
    }
}

fn render_quick_actions(app: &mut SlideApp, ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for (label, prompt) in [
            ("+ KPI Slide", "Add a 3-card KPI metric slide"),
            ("+ Two-Column", "Add a two-column comparison slide"),
            ("Dark Theme", "Switch presentation to dark executive theme"),
            ("Fade Transition", "Apply fade transition to this slide"),
        ] {
            if Button::new(Word::plain(label)).show(ui).response().clicked() {
                submit_prompt(app, prompt.to_string());
            }
        }
    });
}

fn render_messages(app: &SlideApp, ui: &mut Ui) {
    let avail = (ui.available_height() - 96.0).max(120.0);
    egui::ScrollArea::vertical()
        .max_height(avail)
        .stick_to_bottom(true)
        .show(ui, |ui| {
            for msg in &app.ai_chat.messages {
                let prefix = match msg.role {
                    AiRole::User => "You",
                    AiRole::Assistant => "Forma AI",
                    AiRole::System => "System",
                };
                Text::new(Word::plain(prefix)).shade(Shade::Muted).show(ui);
                Text::new(Word::plain(&msg.text)).show(ui);
                ui.add_space(6.0);
            }
            if app.ai_chat.pending.is_some() {
                Text::new(Word::plain("Forma AI is thinking…")).shade(Shade::Muted).show(ui);
            }
        });
}

fn render_composer(app: &mut SlideApp, ui: &mut Ui) {
    let hint = Word::plain("Ask Forma AI to create or edit slides…");
    let field = TextField::new(hint, Bind::bound(&mut app.ai_chat.draft))
        .placeholder(hint)
        .sizing(Sizing::FillWidth)
        .show(ui);
    let enter_pressed = field.submitted;
    let busy = app.ai_chat.pending.is_some();
    let can_send = !busy && !app.ai_chat.draft.trim().is_empty();
    ui.horizontal(|ui| {
        if Button::new(Word::plain(if busy { "Working…" } else { "Send to Forma AI" }))
            .variant(Variant::PRIMARY)
            .enabled(can_send)
            .show(ui)
            .response()
            .clicked()
            || (can_send && enter_pressed)
        {
            let prompt = std::mem::take(&mut app.ai_chat.draft);
            submit_prompt(app, prompt);
        }
    });
}

fn submit_prompt(app: &mut SlideApp, prompt: String) {
    let trimmed = prompt.trim().to_string();
    if trimmed.is_empty() || app.ai_chat.pending.is_some() {
        return;
    }
    if app.ai_chat.credits == 0 && app.ai_chat.api_key.trim().is_empty() {
        app.ai_chat.messages.push(AiMessage {
            role: AiRole::System,
            text: "Out of free starter credits. Enter a Forma Pro key in Plan / Key to continue.".into(),
        });
        return;
    }
    app.ai_chat.messages.push(AiMessage {
        role: AiRole::User,
        text: trimmed.clone(),
    });
    let payload = build_request_payload(app, &trimmed);
    let endpoint = app.ai_chat.endpoint.clone();
    let (tx, rx) = mpsc::channel();
    app.ai_chat.pending = Some(rx);
    spawn_ai_worker(trimmed, payload, endpoint, tx);
}

fn build_request_payload(app: &SlideApp, prompt: &str) -> String {
    let (slide_index, slide_count, title) = app
        .session
        .active()
        .map(|st| (st.selection.slide, st.doc.slides.len(), st.title().to_string()))
        .unwrap_or((0, 0, "Untitled".into()));
    json!({
        "prompt": prompt,
        "slideIndex": slide_index,
        "slideCount": slide_count,
        "title": title,
        "apiKey": app.ai_chat.api_key
    })
    .to_string()
}

#[cfg(not(target_arch = "wasm32"))]
fn spawn_ai_worker(prompt: String, payload: String, endpoint: String, tx: mpsc::Sender<AiReply>) {
    std::thread::spawn(move || {
        let reply = call_remote_endpoint(&endpoint, &payload).unwrap_or_else(|| local_fallback_plan(&prompt));
        let _ = tx.send(reply);
    });
}

#[cfg(target_arch = "wasm32")]
fn spawn_ai_worker(prompt: String, _payload: String, _endpoint: String, tx: mpsc::Sender<AiReply>) {
    let _ = tx.send(local_fallback_plan(&prompt));
}

#[cfg(not(target_arch = "wasm32"))]
fn call_remote_endpoint(endpoint: &str, payload: &str) -> Option<AiReply> {
    let trimmed = endpoint.trim();
    if let Some(host_and_path) = trimmed.strip_prefix("http://") {
        return post_plain_http(host_and_path, payload);
    }
    None
}

#[cfg(not(target_arch = "wasm32"))]
fn post_plain_http(host_and_path: &str, payload: &str) -> Option<AiReply> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::Duration;

    let (host_port, path) = match host_and_path.split_once('/') {
        Some((hp, p)) => (hp, format!("/{p}")),
        None => (host_and_path, "/".to_string()),
    };
    let mut stream = TcpStream::connect(host_port).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: {host_port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(req.as_bytes()).ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let (_, body) = raw.split_once("\r\n\r\n")?;
    let val: Value = serde_json::from_str(body.trim()).ok()?;
    parse_reply_json(&val)
}

fn parse_reply_json(val: &Value) -> Option<AiReply> {
    let summary = val.get("summary").and_then(Value::as_str)?.to_string();
    let actions = val
        .get("actions")
        .and_then(Value::as_array)
        .map(|arr| {
            arr.iter()
                .filter_map(|item| {
                    let command = item.get("command").and_then(Value::as_str)?.to_string();
                    let params = item.get("params").cloned().unwrap_or_else(|| json!({}));
                    Some(AiAction { command, params })
                })
                .collect()
        })
        .unwrap_or_default();
    let credits_used = val.get("creditsUsed").and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).unwrap_or(1);
    Some(AiReply { summary, actions, credits_used })
}

fn local_fallback_plan(prompt: &str) -> AiReply {
    let lower = prompt.to_lowercase();
    if lower.contains("kpi") || lower.contains("metric") {
        return plan_kpi_slide();
    }
    if lower.contains("two-column") || lower.contains("two column") || lower.contains("compare") {
        return plan_two_column_slide();
    }
    if lower.contains("dark") {
        return AiReply {
            summary: "Applied Dark Mode polish to the workspace.".into(),
            actions: vec![AiAction { command: "view.dark".into(), params: json!({"on": true}) }],
            credits_used: 1,
        };
    }
    if lower.contains("fade") || lower.contains("transition") {
        return AiReply {
            summary: "Applied Fade transition to the active slide.".into(),
            actions: vec![AiAction {
                command: "slide.transition".into(),
                params: json!({"kind": "fade"}),
            }],
            credits_used: 1,
        };
    }
    AiReply {
        summary: format!("Created a new slide for: \"{prompt}\". (Connect Forma server at :4173 for full LLM generation.)"),
        actions: vec![
            AiAction {
                command: "slide.new".into(),
                params: json!({"layout": "titleAndContent"}),
            },
            AiAction {
                command: "shape.insert".into(),
                params: json!({
                    "preset": "roundRect",
                    "rect": [64, 64, 832, 80],
                    "text": prompt
                }),
            },
        ],
        credits_used: 1,
    }
}

fn plan_kpi_slide() -> AiReply {
    AiReply {
        summary: "Inserted a 3-card KPI metric slide.".into(),
        actions: vec![
            AiAction { command: "slide.new".into(), params: json!({"layout": "titleOnly"}) },
            AiAction {
                command: "shape.insert".into(),
                params: json!({"preset": "rect", "rect": [50, 36, 860, 56], "text": "Key Performance Metrics"}),
            },
            AiAction {
                command: "shape.insert".into(),
                params: json!({"preset": "roundRect", "rect": [50, 140, 266, 300], "text": "ARR\n$4.2M\n+38% YoY"}),
            },
            AiAction {
                command: "shape.insert".into(),
                params: json!({"preset": "roundRect", "rect": [346, 140, 266, 300], "text": "Net Retention\n124%\n+6 pts"}),
            },
            AiAction {
                command: "shape.insert".into(),
                params: json!({"preset": "roundRect", "rect": [642, 140, 266, 300], "text": "Payback\n7.4 mo\n-2.1 mo"}),
            },
        ],
        credits_used: 1,
    }
}

fn plan_two_column_slide() -> AiReply {
    AiReply {
        summary: "Inserted a Two-Column comparison slide.".into(),
        actions: vec![
            AiAction { command: "slide.new".into(), params: json!({"layout": "titleOnly"}) },
            AiAction {
                command: "shape.insert".into(),
                params: json!({"preset": "rect", "rect": [50, 36, 860, 56], "text": "Strategic Comparison"}),
            },
            AiAction {
                command: "shape.insert".into(),
                params: json!({"preset": "roundRect", "rect": [50, 140, 415, 320], "text": "Current State\n• Manual formatting\n• High review latency"}),
            },
            AiAction {
                command: "shape.insert".into(),
                params: json!({"preset": "roundRect", "rect": [495, 140, 415, 320], "text": "With Forma AI\n• Instant structured layouts\n• Zero text overflow"}),
            },
        ],
        credits_used: 1,
    }
}
