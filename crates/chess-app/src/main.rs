//! Desktop GUI entry point for Rusty Chess.

mod pieces;

use chess_ai::{AiMode, AiSource};
use chess_app::controller::{DEMO_PRESETS, GameController, HumanMoveOutcome};
use chess_core::{Color, DrawClaimReason, DrawReason, FenError, GameStatus, Role};
use eframe::egui::{self, Color32, CornerRadius, FontId, Pos2, Rect, Stroke, StrokeKind, Vec2};

const LIGHT_SQUARE: Color32 = Color32::from_rgb(240, 217, 181);
const DARK_SQUARE: Color32 = Color32::from_rgb(181, 136, 99);
const LAST_MOVE_HIGHLIGHT: Color32 = Color32::from_rgba_premultiplied(245, 224, 66, 95);
const SOURCE_HIGHLIGHT: Color32 = Color32::from_rgba_premultiplied(110, 175, 240, 110);
const CHECK_HIGHLIGHT: Color32 = Color32::from_rgba_premultiplied(220, 55, 55, 130);
const LEGAL_MARKER: Color32 = Color32::from_rgba_premultiplied(35, 110, 55, 125);

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([880.0, 640.0])
            .with_min_inner_size([640.0, 480.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Rusty Chess",
        options,
        Box::new(|_cc| Ok(Box::new(RustyChessApp::default()))),
    )
}

struct DragState {
    from: String,
    role: Role,
    color: Color,
    pointer_pos: Pos2,
}

struct IntendedDrawDialog {
    candidates: Vec<(String, DrawClaimReason)>,
    selected: Option<usize>,
    error: Option<String>,
}

#[derive(Default)]
struct RustyChessApp {
    controller: GameController,
    dragging: Option<DragState>,
    selected: Option<String>,
    fen_input: String,
    fen_error: Option<String>,
    api_key_input: String,
    model_input: String,
    draw_dialog: Option<IntendedDrawDialog>,
}

impl RustyChessApp {
    fn execute_drop(&mut self, from: &str, to: &str) {
        match self.controller.try_human_drop(from, to) {
            HumanMoveOutcome::Played(_) | HumanMoveOutcome::NeedsPromotion => {
                self.selected = None;
            }
            HumanMoveOutcome::Rejected => {}
        }
    }

    fn clear_interaction(&mut self) {
        self.dragging = None;
        self.selected = None;
    }

    fn close_draw_dialog(&mut self) {
        self.draw_dialog = None;
    }

    fn draw_side_panel(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(6.0);
            ui.heading("Rusty Chess");
            ui.separator();

            let (status, turn, in_check, legal_count, claimable_draws) = {
                let snap = self.controller.snapshot();
                (
                    snap.status,
                    snap.turn,
                    snap.in_check,
                    snap.legal_moves.len(),
                    snap.claimable_draws.clone(),
                )
            };

            match status {
                GameStatus::Ongoing => {
                    let turn_text = if turn == Color::White {
                        "White (You)"
                    } else {
                        "Black (AI)"
                    };
                    ui.horizontal(|ui| {
                        ui.strong("Turn:");
                        ui.label(turn_text);
                    });
                    if in_check {
                        ui.colored_label(Color32::from_rgb(220, 70, 70), "Check!");
                    }
                    if self.controller.is_ai_thinking() {
                        let label =
                            match (self.controller.pending_ai_mode(), self.controller.ai_mode()) {
                                (Some(AiMode::Local), AiMode::DeepSeek) => "Retrying locally…",
                                (Some(AiMode::DeepSeek), _) => "DeepSeek thinking…",
                                _ => "Local AI thinking…",
                            };
                        ui.colored_label(Color32::from_rgb(230, 175, 65), label);
                    }
                }
                GameStatus::Checkmate { winner } => {
                    let winner_name = match winner {
                        Color::White => "White",
                        Color::Black => "Black",
                    };
                    ui.colored_label(
                        Color32::from_rgb(235, 195, 75),
                        egui::RichText::new(format!("Checkmate — {winner_name} wins!")).strong(),
                    );
                }
                GameStatus::Draw(reason) => {
                    ui.colored_label(
                        Color32::from_rgb(135, 195, 240),
                        egui::RichText::new(format_draw_reason(reason)).strong(),
                    );
                }
            }

            ui.horizontal(|ui| {
                ui.strong("Legal moves:");
                ui.label(legal_count.to_string());
            });

            ui.separator();
            ui.strong("Opponent");
            let mut selected_mode = self.controller.ai_mode();
            let thinking = self.controller.is_ai_thinking();
            ui.add_enabled_ui(!thinking, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .selectable_value(&mut selected_mode, AiMode::Local, "Local AI")
                        .clicked()
                    {
                        self.controller.set_ai_mode(AiMode::Local);
                    }
                    if ui
                        .selectable_value(&mut selected_mode, AiMode::DeepSeek, "DeepSeek API")
                        .clicked()
                    {
                        self.controller.set_ai_mode(AiMode::DeepSeek);
                    }
                });
            });

            if self.controller.ai_mode() == AiMode::DeepSeek {
                if self.controller.has_session_api_key() {
                    ui.colored_label(
                        Color32::from_rgb(90, 200, 120),
                        "API key: entered (session only)",
                    );
                } else if chess_ai::has_deepseek_api_key() {
                    ui.colored_label(Color32::from_rgb(90, 200, 120), "API key: detected (env)");
                } else {
                    ui.colored_label(
                        Color32::from_rgb(230, 175, 65),
                        "API key: missing (will fallback)",
                    );
                }

                let mut sim_timeout = self.controller.simulate_timeout();
                ui.add_enabled_ui(!thinking, |ui| {
                    ui.add_space(2.0);
                    ui.label("API key (memory only):");
                    let key_field = ui.add(
                        egui::TextEdit::singleline(&mut self.api_key_input)
                            .id_salt("deepseek-session-key")
                            .password(true)
                            .hint_text("Paste key or use env var...")
                            .desired_width(f32::INFINITY),
                    );
                    let clear =
                        !self.api_key_input.is_empty() && ui.small_button("Clear key").clicked();
                    if clear || key_field.changed() {
                        if clear {
                            self.api_key_input.clear();
                        }
                        self.controller.set_deepseek_api_key(&self.api_key_input);
                        // Masking hides the text but egui still records edits for Undo.
                        if let Some(mut state) = egui::TextEdit::load_state(ui.ctx(), key_field.id)
                        {
                            state.clear_undoer();
                            egui::TextEdit::store_state(ui.ctx(), key_field.id, state);
                        }
                    }

                    ui.add_space(2.0);
                    ui.label("Model (optional):");
                    if ui
                        .add(
                            egui::TextEdit::singleline(&mut self.model_input)
                                .id_salt("deepseek-session-model")
                                .hint_text("Env or deepseek-flash")
                                .desired_width(f32::INFINITY),
                        )
                        .changed()
                    {
                        self.controller.set_deepseek_model(&self.model_input);
                    }

                    ui.add_space(2.0);
                    if ui
                        .checkbox(&mut sim_timeout, "Simulate timeout (demo)")
                        .changed()
                    {
                        self.controller.set_simulate_timeout(sim_timeout);
                    }
                });
            }

            if self.controller.is_human_turn() && !claimable_draws.is_empty() {
                ui.add_space(4.0);
                for reason in claimable_draws {
                    let label = match reason {
                        DrawClaimReason::ThreefoldRepetition => "Claim Draw (3-Fold)",
                        DrawClaimReason::FiftyMoveRule => "Claim Draw (50-Move)",
                    };
                    if ui.button(label).clicked() && self.controller.claim_draw(reason).is_ok() {
                        self.clear_interaction();
                    }
                }
            }

            ui.add_space(4.0);
            if ui
                .add_enabled(
                    self.controller.is_human_turn(),
                    egui::Button::new("Claim by Intended Move…"),
                )
                .clicked()
            {
                self.clear_interaction();
                self.draw_dialog = Some(IntendedDrawDialog {
                    candidates: self.controller.intended_draws(),
                    selected: None,
                    error: None,
                });
            }

            ui.separator();

            if let Some(last) = self.controller.last_move() {
                let actor = if last.by_ai { "Black" } else { "White" };
                ui.label(format!("Last move ({actor}): {}", last.uci));
            } else {
                ui.label("Last move: -");
            }

            if let Some(decision) = self.controller.last_ai_decision() {
                match decision.source {
                    AiSource::Local => {
                        ui.label(format!("AI: {} (Local)", decision.uci));
                    }
                    AiSource::DeepSeek => {
                        ui.colored_label(
                            Color32::from_rgb(90, 200, 120),
                            format!(
                                "AI: {} (DeepSeek, {} ms)",
                                decision.uci, decision.latency_ms
                            ),
                        );
                    }
                    AiSource::LocalFallback => {
                        let reason = decision
                            .fallback_reason
                            .as_ref()
                            .map_or_else(|| "unknown".to_string(), ToString::to_string);
                        ui.colored_label(
                            Color32::from_rgb(230, 175, 65),
                            format!(
                                "AI: {} (Local Fallback — {reason}, {} ms)",
                                decision.uci, decision.latency_ms
                            ),
                        );
                    }
                }
            } else {
                ui.label("AI: -");
            }

            if let Some(err) = self.controller.status_error() {
                ui.separator();
                ui.colored_label(Color32::from_rgb(225, 85, 85), err);
                if ui.button("Retry Local Move").clicked() {
                    self.controller.retry_ai_local();
                }
            }

            ui.separator();
            if ui.button("New Game").clicked() {
                self.controller.reset();
                self.clear_interaction();
                self.close_draw_dialog();
                self.fen_error = None;
            }

            ui.separator();
            ui.strong("Demo Positions");
            ui.add_space(4.0);

            for preset in DEMO_PRESETS {
                if ui.button(preset.name).clicked() {
                    match self.controller.load_fen(preset.fen) {
                        Ok(()) => {
                            self.clear_interaction();
                            self.close_draw_dialog();
                            self.fen_error = None;
                        }
                        Err(err) => {
                            self.fen_error = Some(fen_error_message(&err));
                        }
                    }
                }
            }

            ui.add_space(6.0);
            ui.label("Custom FEN:");
            ui.add(
                egui::TextEdit::singleline(&mut self.fen_input)
                    .hint_text("Paste 6-field FEN...")
                    .desired_width(f32::INFINITY),
            );
            if ui.button("Load FEN").clicked() {
                let fen = self.fen_input.trim().to_string();
                match self.controller.load_fen(&fen) {
                    Ok(()) => {
                        self.clear_interaction();
                        self.close_draw_dialog();
                        self.fen_error = None;
                    }
                    Err(err) => {
                        self.fen_error = Some(fen_error_message(&err));
                    }
                }
            }
            if let Some(err) = &self.fen_error {
                ui.colored_label(Color32::from_rgb(225, 85, 85), err);
            }
        });
    }

    fn draw_board(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_rect_before_wrap();
        let side = (avail.width().min(avail.height()) - 16.0).max(200.0);
        let board_rect = Rect::from_center_size(avail.center(), Vec2::splat(side));
        let sq_size = side / 8.0;

        let board_response = ui.allocate_rect(board_rect, egui::Sense::click_and_drag());
        self.handle_board_input(ui, board_rect, sq_size, &board_response);

        let painter = ui.painter_at(board_rect);
        let snap = self.controller.snapshot();

        // Draw 64 squares and coordinate labels.
        for rank in 0..8_u8 {
            for file in 0..8_u8 {
                let rect = square_rect(board_rect, sq_size, file, rank);
                let is_light = (file + rank) % 2 == 1;
                painter.rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    if is_light { LIGHT_SQUARE } else { DARK_SQUARE },
                );

                let label_color = if is_light { DARK_SQUARE } else { LIGHT_SQUARE };
                let font = FontId::proportional((sq_size * 0.19).clamp(9.0, 14.0));

                if file == 0 {
                    let rank_char = (b'1' + rank) as char;
                    painter.text(
                        rect.left_top() + Vec2::new(3.0, 2.0),
                        egui::Align2::LEFT_TOP,
                        rank_char.to_string(),
                        font.clone(),
                        label_color,
                    );
                }
                if rank == 0 {
                    let file_char = (b'a' + file) as char;
                    painter.text(
                        rect.right_bottom() - Vec2::new(3.0, 2.0),
                        egui::Align2::RIGHT_BOTTOM,
                        file_char.to_string(),
                        font,
                        label_color,
                    );
                }
            }
        }

        // Highlight last move squares.
        if let Some(last) = self.controller.last_move() {
            for sq in [&last.from, &last.to] {
                if let Some((f, r)) = square_to_coords(sq) {
                    painter.rect_filled(
                        square_rect(board_rect, sq_size, f, r),
                        CornerRadius::ZERO,
                        LAST_MOVE_HIGHLIGHT,
                    );
                }
            }
        }

        // Highlight checked king square.
        if snap.in_check
            && let Some(king) = snap
                .pieces
                .iter()
                .find(|p| p.color == snap.turn && p.role == Role::King)
            && let Some((f, r)) = square_to_coords(&king.square)
        {
            painter.rect_filled(
                square_rect(board_rect, sq_size, f, r),
                CornerRadius::ZERO,
                CHECK_HIGHLIGHT,
            );
        }

        // Highlight active source square and legal target hints.
        let active_source = self
            .dragging
            .as_ref()
            .map(|d| d.from.as_str())
            .or(self.selected.as_deref());

        if let Some(from_sq) = active_source {
            if let Some((f, r)) = square_to_coords(from_sq) {
                painter.rect_filled(
                    square_rect(board_rect, sq_size, f, r),
                    CornerRadius::ZERO,
                    SOURCE_HIGHLIGHT,
                );
            }
            for dest in self.controller.legal_destinations_from(from_sq) {
                if let Some((f, r)) = square_to_coords(&dest) {
                    let dest_rect = square_rect(board_rect, sq_size, f, r);
                    let occupied = snap.pieces.iter().any(|p| p.square == dest);
                    if occupied {
                        painter.circle_stroke(
                            dest_rect.center(),
                            sq_size * 0.42,
                            Stroke::new((sq_size * 0.08).max(2.5), LEGAL_MARKER),
                        );
                    } else {
                        painter.circle_filled(dest_rect.center(), sq_size * 0.16, LEGAL_MARKER);
                    }
                }
            }
        }

        // Draw stationary pieces.
        let dragged_from = self.dragging.as_ref().map(|d| d.from.as_str());
        for piece in &snap.pieces {
            if dragged_from == Some(piece.square.as_str()) {
                continue;
            }
            if let Some((f, r)) = square_to_coords(&piece.square) {
                let rect = square_rect(board_rect, sq_size, f, r).shrink(sq_size * 0.06);
                pieces::draw_piece(&painter, rect, piece.color, piece.role);
            }
        }

        // Draw crisp board border.
        painter.rect_stroke(
            board_rect,
            CornerRadius::ZERO,
            Stroke::new(2.0, Color32::from_rgb(70, 50, 35)),
            StrokeKind::Inside,
        );

        // Draw dragged piece floating under the pointer (not clipped to board).
        if let Some(drag) = &self.dragging {
            let drag_rect = Rect::from_center_size(drag.pointer_pos, Vec2::splat(sq_size * 0.92));
            let layer_painter = ui.painter();
            pieces::draw_piece(layer_painter, drag_rect, drag.color, drag.role);
        }

        if self.controller.pending_promotion().is_some() {
            self.draw_promotion_overlay(ui, board_rect, sq_size);
        }
    }

    fn handle_board_input(
        &mut self,
        ui: &egui::Ui,
        board_rect: Rect,
        sq_size: f32,
        response: &egui::Response,
    ) {
        if self.controller.is_game_over()
            || self.controller.pending_promotion().is_some()
            || !self.controller.is_human_turn()
            || self.draw_dialog.is_some()
        {
            self.dragging = None;
            return;
        }

        let (primary_pressed, primary_released, interact_pos, hover_pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_released(),
                i.pointer.interact_pos(),
                i.pointer.hover_pos(),
            )
        });

        if primary_pressed && let Some(pos) = interact_pos.filter(|p| board_rect.contains(*p)) {
            let _ = response;
            if let Some(sq) = pos_to_square(pos, board_rect, sq_size) {
                if let Some(sel) = self.selected.clone()
                    && sel != sq
                    && self
                        .controller
                        .legal_destinations_from(&sel)
                        .iter()
                        .any(|d| d == &sq)
                {
                    self.execute_drop(&sel, &sq);
                    return;
                }

                if let Some(piece) = self
                    .controller
                    .snapshot()
                    .pieces
                    .iter()
                    .find(|p| p.square == sq && p.color == Color::White)
                {
                    self.dragging = Some(DragState {
                        from: sq,
                        role: piece.role,
                        color: piece.color,
                        pointer_pos: pos,
                    });
                } else {
                    self.selected = None;
                }
            }
        }

        if let Some(drag) = self.dragging.as_mut() {
            if let Some(pos) = interact_pos.or(hover_pos) {
                drag.pointer_pos = pos;
            }
            if primary_released {
                let drag = self.dragging.take().expect("checked Some");
                let drop_pos = interact_pos.unwrap_or(drag.pointer_pos);
                if board_rect.contains(drop_pos)
                    && let Some(to) = pos_to_square(drop_pos, board_rect, sq_size)
                {
                    if to == drag.from {
                        self.selected = if self.selected.as_deref() == Some(drag.from.as_str()) {
                            None
                        } else {
                            Some(drag.from)
                        };
                    } else {
                        self.execute_drop(&drag.from, &to);
                    }
                }
            }
        }
    }

    fn draw_promotion_overlay(&mut self, ui: &mut egui::Ui, board_rect: Rect, sq_size: f32) {
        let Some(pending) = self.controller.pending_promotion().cloned() else {
            return;
        };

        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
            self.controller.cancel_promotion();
            return;
        }

        // Dim the board behind the promotion picker and cancel on outside click.
        egui::Area::new(ui.make_persistent_id("promotion_backdrop"))
            .fixed_pos(board_rect.min)
            .order(egui::Order::Middle)
            .show(ui.ctx(), |ui| {
                let (rect, resp) = ui.allocate_exact_size(board_rect.size(), egui::Sense::click());
                ui.painter().rect_filled(
                    rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_premultiplied(12, 12, 12, 150),
                );
                if resp.clicked() {
                    self.controller.cancel_promotion();
                }
            });

        let btn_size = sq_size.clamp(48.0, 76.0);
        egui::Area::new(ui.make_persistent_id("promotion_card"))
            .pivot(egui::Align2::CENTER_CENTER)
            .fixed_pos(board_rect.center())
            .order(egui::Order::Foreground)
            .show(ui.ctx(), |ui| {
                egui::Frame::window(ui.style())
                    .fill(Color32::from_rgb(42, 40, 38))
                    .inner_margin(egui::Margin::same(14))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            ui.strong("Promote pawn");
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                for (role, _uci) in &pending.choices {
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::splat(btn_size),
                                        egui::Sense::click(),
                                    );
                                    let bg = if resp.hovered() {
                                        Color32::from_rgb(95, 90, 82)
                                    } else {
                                        Color32::from_rgb(66, 62, 56)
                                    };
                                    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                                    pieces::draw_piece(
                                        ui.painter(),
                                        rect.shrink(btn_size * 0.1),
                                        Color::White,
                                        *role,
                                    );
                                    if resp.clicked() {
                                        self.controller.choose_promotion(*role);
                                    }
                                }
                            });
                            ui.add_space(8.0);
                            if ui.button("Cancel").clicked() {
                                self.controller.cancel_promotion();
                            }
                        });
                    });
            });
    }

    fn draw_intended_draw_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut dialog) = self.draw_dialog.take() else {
            return;
        };
        if !self.controller.is_human_turn() {
            return;
        }

        #[derive(Clone, Copy)]
        enum DialogAction {
            None,
            Cancel,
            Confirm(usize),
        }

        let resp = egui::Modal::new(egui::Id::unique("intended_draw_dialog")).show(ctx, |ui| {
            let mut action = DialogAction::None;
            ui.set_min_width(280.0);
            ui.strong("Claim draw by intended move");
            ui.small("The declared move is not played.");
            ui.add_space(8.0);

            if dialog.candidates.is_empty() {
                ui.label("No move qualifies for a draw claim.");
            } else {
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for (group_reason, heading) in [
                            (DrawClaimReason::ThreefoldRepetition, "Threefold repetition"),
                            (DrawClaimReason::FiftyMoveRule, "50-move rule"),
                        ] {
                            let group_indices: Vec<usize> = dialog
                                .candidates
                                .iter()
                                .enumerate()
                                .filter_map(|(i, (_, r))| (*r == group_reason).then_some(i))
                                .collect();
                            if group_indices.is_empty() {
                                continue;
                            }
                            ui.strong(heading);
                            for i in group_indices {
                                let uci = &dialog.candidates[i].0;
                                if ui
                                    .selectable_label(
                                        dialog.selected == Some(i),
                                        egui::RichText::new(uci).monospace(),
                                    )
                                    .clicked()
                                {
                                    dialog.selected = Some(i);
                                }
                            }
                            ui.add_space(4.0);
                        }
                    });
            }

            if let Some(err) = &dialog.error {
                ui.add_space(4.0);
                ui.colored_label(Color32::from_rgb(225, 85, 85), err);
            }

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let confirm_label = match dialog.selected.and_then(|i| dialog.candidates.get(i)) {
                    Some((uci, _)) => format!("Claim with {uci}"),
                    None => "Claim".to_string(),
                };
                if let Some(i) = dialog.selected {
                    if ui.button(confirm_label).clicked() {
                        action = DialogAction::Confirm(i);
                    }
                } else {
                    ui.add_enabled(false, egui::Button::new(confirm_label));
                }

                if ui.button("Cancel").clicked() {
                    action = DialogAction::Cancel;
                }
            });

            action
        });

        let should_close = resp.should_close();
        let mut action = resp.inner;
        if should_close && !matches!(action, DialogAction::Confirm(_)) {
            action = DialogAction::Cancel;
        }

        match action {
            DialogAction::Cancel => {}
            DialogAction::Confirm(i) => {
                if let Some((uci, reason)) = dialog.candidates.get(i).cloned() {
                    match self.controller.claim_draw_with_move(reason, &uci) {
                        Ok(()) => {
                            self.clear_interaction();
                        }
                        Err(err) => {
                            dialog.error = Some(err.to_string());
                            dialog.candidates = self.controller.intended_draws();
                            dialog.selected = None;
                            self.draw_dialog = Some(dialog);
                        }
                    }
                }
            }
            DialogAction::None => {
                self.draw_dialog = Some(dialog);
            }
        }
    }
}

impl eframe::App for RustyChessApp {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.controller.poll_ai();

        let repaint_ctx = ctx.clone();
        self.controller.maybe_start_ai(move || {
            repaint_ctx.request_repaint();
        });
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::Panel::right("status_panel")
            .resizable(false)
            .exact_size(260.0)
            .show(ui, |ui| {
                self.draw_side_panel(ui);
            });

        egui::CentralPanel::default_margins().show(ui, |ui| {
            self.draw_board(ui);
        });

        let ctx = ui.ctx().clone();
        self.draw_intended_draw_dialog(&ctx);
    }
}

fn fen_error_message(err: &FenError) -> String {
    match err {
        FenError::InvalidFormat => {
            "Use six standard FEN fields. Fullmove number starts at 1.".into()
        }
        FenError::IllegalPosition => "This position is not legal in standard chess.".into(),
    }
}

fn format_draw_reason(reason: DrawReason) -> &'static str {
    match reason {
        DrawReason::Stalemate => "Draw — Stalemate",
        DrawReason::InsufficientMaterial => "Draw — Insufficient material",
        DrawReason::ThreefoldRepetition => "Draw — Threefold repetition",
        DrawReason::FivefoldRepetition => "Draw — Fivefold repetition",
        DrawReason::FiftyMoveRule => "Draw — 50-move rule",
        DrawReason::SeventyFiveMoveRule => "Draw — 75-move rule",
    }
}

fn square_to_coords(sq: &str) -> Option<(u8, u8)> {
    let bytes = sq.as_bytes();
    if bytes.len() != 2 {
        return None;
    }
    let file = bytes[0].checked_sub(b'a')?;
    let rank = bytes[1].checked_sub(b'1')?;
    if file < 8 && rank < 8 {
        Some((file, rank))
    } else {
        None
    }
}

fn coords_to_square(file: u8, rank: u8) -> String {
    let f = (b'a' + file) as char;
    let r = (b'1' + rank) as char;
    format!("{f}{r}")
}

fn square_rect(board_rect: Rect, sq_size: f32, file: u8, rank: u8) -> Rect {
    let col = f32::from(file);
    let row = f32::from(7 - rank);
    let min = Pos2::new(
        board_rect.left() + col * sq_size,
        board_rect.top() + row * sq_size,
    );
    Rect::from_min_size(min, Vec2::splat(sq_size))
}

fn pos_to_square(pos: Pos2, board_rect: Rect, sq_size: f32) -> Option<String> {
    if !board_rect.contains(pos) || sq_size <= 0.0 {
        return None;
    }
    let col = ((pos.x - board_rect.left()) / sq_size).floor() as i32;
    let row = ((pos.y - board_rect.top()) / sq_size).floor() as i32;
    if !(0..8).contains(&col) || !(0..8).contains(&row) {
        return None;
    }
    let file = col as u8;
    let rank = (7 - row) as u8;
    Some(coords_to_square(file, rank))
}
