//! Headless game and AI turn coordinator for `chess-app`.
//!
//! Keeps game state, promotion selection, FEN loading, draw claims, opponent mode,
//! and asynchronous AI request lifetimes independent of `eframe`/`egui` so turn
//! rules can be tested deterministically.

use std::sync::mpsc::{self, TryRecvError};
use std::thread;

use chess_ai::{AiDecision, AiError, AiMode, AiRequest, DeepSeekConfig};
use chess_core::{
    ClaimError, Color, DrawClaimReason, FenError, Game, GameStatus, PositionView, Role,
};

/// Preset position entry for quick demonstration and rule verification.
pub struct DemoPreset {
    /// Short label shown on the demo button.
    pub name: &'static str,
    /// Complete six-field FEN loaded by [`GameController::load_fen`].
    pub fen: &'static str,
}

/// Built-in demonstration positions covering standard play and special rules.
pub const DEMO_PRESETS: &[DemoPreset] = &[
    DemoPreset {
        name: "Standard Opening",
        fen: "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1",
    },
    DemoPreset {
        name: "Castling (e1g1)",
        fen: "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
    },
    DemoPreset {
        name: "En Passant (e5d6)",
        fen: "rnbqkbnr/1pp1pppp/p7/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3",
    },
    DemoPreset {
        name: "Promotion (a7a8)",
        fen: "7k/P7/8/8/8/8/8/7K w - - 0 1",
    },
    DemoPreset {
        name: "Stalemate",
        fen: "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1",
    },
    DemoPreset {
        name: "50-Move Claim",
        fen: "4k3/8/8/8/8/8/8/4K2R w - - 100 60",
    },
];

/// Summary of the most recently played move on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastMove {
    /// Origin square in lowercase algebraic coordinates (e.g. `"e2"`).
    pub from: String,
    /// Destination square in lowercase algebraic coordinates (e.g. `"e4"`).
    pub to: String,
    /// Full lowercase UCI string (e.g. `"e2e4"`, `"a7a8n"`).
    pub uci: String,
    /// `true` when played by the AI opponent, `false` when played by the user.
    pub by_ai: bool,
}

/// Pending pawn promotion waiting for the player to pick a piece role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingPromotion {
    /// Origin square of the pawn move.
    pub from: String,
    /// Destination square on the back rank.
    pub to: String,
    /// Available promotion options ordered as Queen, Rook, Bishop, Knight.
    pub choices: Vec<(Role, String)>,
}

/// Result of attempting a human drop from `from` to `to`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HumanMoveOutcome {
    /// Move was legal and immediately applied.
    Played(String),
    /// Multiple promotion suffixes matched; UI must prompt the user.
    NeedsPromotion,
    /// Move was illegal or it was not the human's turn.
    Rejected,
}

struct PendingAi {
    generation: u64,
    mode: AiMode,
    rx: mpsc::Receiver<Result<AiDecision, AiError>>,
}

/// Owns the sole [`Game`] instance and coordinates human moves with background AI turns.
pub struct GameController {
    game: Game,
    snapshot: PositionView,
    ai_mode: AiMode,
    api_key_override: Option<String>,
    model_override: Option<String>,
    simulate_timeout: bool,
    move_counter: u32,
    request_generation: u64,
    pending_ai: Option<PendingAi>,
    retry_local: bool,
    pending_promotion: Option<PendingPromotion>,
    last_move: Option<LastMove>,
    last_ai_decision: Option<AiDecision>,
    status_error: Option<String>,
}

impl Default for GameController {
    fn default() -> Self {
        Self::new()
    }
}

impl GameController {
    /// Create a fresh controller starting from the standard opening position.
    pub fn new() -> Self {
        let game = Game::new();
        let snapshot = game.snapshot();
        Self {
            game,
            snapshot,
            ai_mode: AiMode::Local,
            api_key_override: None,
            model_override: None,
            simulate_timeout: false,
            move_counter: 0,
            request_generation: 0,
            pending_ai: None,
            retry_local: false,
            pending_promotion: None,
            last_move: None,
            last_ai_decision: None,
            status_error: None,
        }
    }

    /// Reset to a new game and invalidate any in-flight AI request.
    pub fn reset(&mut self) {
        self.replace_game(Game::new());
    }

    /// Load a position from a six-field FEN string.
    ///
    /// Preserves the existing game if `fen` is invalid or illegal.
    pub fn load_fen(&mut self, fen: &str) -> Result<(), FenError> {
        let game = Game::from_fen(fen)?;
        self.replace_game(game);
        Ok(())
    }

    fn replace_game(&mut self, game: Game) {
        self.game = game;
        self.snapshot = self.game.snapshot();
        self.move_counter = 0;
        self.retry_local = false;
        self.request_generation = self.request_generation.wrapping_add(1);
        self.pending_ai = None;
        self.pending_promotion = None;
        self.last_move = None;
        self.last_ai_decision = None;
        self.status_error = None;
    }

    /// Current opponent mode (`Local` or `DeepSeek`).
    pub fn ai_mode(&self) -> AiMode {
        self.ai_mode
    }

    /// Switch opponent mode when no AI request is currently in flight.
    pub fn set_ai_mode(&mut self, mode: AiMode) {
        if !self.is_ai_thinking() {
            self.ai_mode = mode;
        }
    }

    /// Whether controllable timeout simulation is enabled for DeepSeek mode.
    pub fn simulate_timeout(&self) -> bool {
        self.simulate_timeout
    }

    /// Toggle controllable timeout simulation for DeepSeek demonstration.
    pub fn set_simulate_timeout(&mut self, enabled: bool) {
        self.simulate_timeout = enabled;
    }

    /// Set or clear an in-memory session API key override for DeepSeek requests.
    ///
    /// Whitespace-only strings clear the override so environment configuration is used instead.
    pub fn set_deepseek_api_key(&mut self, api_key: &str) {
        let trimmed = api_key.trim();
        self.api_key_override = (!trimmed.is_empty()).then(|| trimmed.to_string());
    }

    /// Whether a non-empty API key was entered for the current GUI session.
    pub fn has_session_api_key(&self) -> bool {
        self.api_key_override.is_some()
    }

    /// Whether an API key is available from either the current session or `DEEPSEEK_API_KEY`.
    pub fn has_deepseek_api_key(&self) -> bool {
        self.api_key_override.is_some() || chess_ai::has_deepseek_api_key()
    }

    /// Set or clear an in-memory session model override for DeepSeek requests.
    ///
    /// Whitespace-only strings clear the override so `DEEPSEEK_MODEL` or the default applies.
    pub fn set_deepseek_model(&mut self, model: &str) {
        let trimmed = model.trim();
        self.model_override = (!trimmed.is_empty()).then(|| trimmed.to_string());
    }

    /// Build the effective [`DeepSeekConfig`] combining environment defaults with session overrides.
    pub fn effective_deepseek_config(&self) -> DeepSeekConfig {
        let mut config = DeepSeekConfig::from_env();
        if let Some(key) = &self.api_key_override {
            config.api_key = Some(key.clone());
        }
        if let Some(model) = &self.model_override {
            config.model = model.clone();
        }
        config
    }

    /// Claim an eligible draw (`ThreefoldRepetition` or `FiftyMoveRule`) on the current board.
    pub fn claim_draw(&mut self, reason: DrawClaimReason) -> Result<(), ClaimError> {
        self.claim_human_draw(reason, None)
    }

    /// Legal move declarations that would allow White to claim a draw before playing.
    /// Query once per position, for example when opening the draw dialog.
    pub fn intended_draws(&self) -> Vec<(String, DrawClaimReason)> {
        if self.is_human_turn() {
            self.game.intended_draws()
        } else {
            Vec::new()
        }
    }

    /// Claim a draw without playing the declared move. The board and last move stay unchanged.
    pub fn claim_draw_with_move(
        &mut self,
        reason: DrawClaimReason,
        uci: &str,
    ) -> Result<(), ClaimError> {
        self.claim_human_draw(reason, Some(uci))
    }

    fn claim_human_draw(
        &mut self,
        reason: DrawClaimReason,
        uci: Option<&str>,
    ) -> Result<(), ClaimError> {
        if self.is_game_over() {
            return Err(ClaimError::GameOver);
        }
        if !self.is_human_turn() {
            return Err(ClaimError::ConditionNotMet);
        }
        self.game.claim_draw(reason, uci)?;
        self.snapshot = self.game.snapshot();
        self.request_generation = self.request_generation.wrapping_add(1);
        self.pending_ai = None;
        self.pending_promotion = None;
        self.status_error = None;
        Ok(())
    }

    /// Current read-only snapshot of the board.
    pub fn snapshot(&self) -> &PositionView {
        &self.snapshot
    }

    /// Most recent move played on the board, if any.
    pub fn last_move(&self) -> Option<&LastMove> {
        self.last_move.as_ref()
    }

    /// Most recent decision returned and applied from the AI, if any.
    pub fn last_ai_decision(&self) -> Option<&AiDecision> {
        self.last_ai_decision.as_ref()
    }

    /// Pending promotion choices if the human just moved a pawn to the 8th rank.
    pub fn pending_promotion(&self) -> Option<&PendingPromotion> {
        self.pending_promotion.as_ref()
    }

    /// Current error message blocking or describing an AI failure, if any.
    pub fn status_error(&self) -> Option<&str> {
        self.status_error.as_deref()
    }

    /// Actual mode of the in-flight request. May differ from the selected opponent during a retry.
    pub fn pending_ai_mode(&self) -> Option<AiMode> {
        self.pending_ai.as_ref().map(|pending| pending.mode)
    }

    /// Whether an AI move request is currently running in the background.
    pub fn is_ai_thinking(&self) -> bool {
        self.pending_ai.is_some()
    }

    /// Whether the game has reached a terminal state (checkmate or draw).
    pub fn is_game_over(&self) -> bool {
        self.snapshot.status != GameStatus::Ongoing
    }

    /// Whether the human player (White) can currently pick up and drop a piece.
    pub fn is_human_turn(&self) -> bool {
        self.snapshot.status == GameStatus::Ongoing
            && self.snapshot.turn == Color::White
            && !self.snapshot.legal_moves.is_empty()
            && self.pending_ai.is_none()
            && self.pending_promotion.is_none()
    }

    /// Unique destination squares (`"e4"`, etc.) reachable legally from `from`.
    pub fn legal_destinations_from(&self, from: &str) -> Vec<String> {
        let mut dests = Vec::new();
        for uci in &self.snapshot.legal_moves {
            if uci.len() >= 4 && &uci[0..2] == from {
                let to = &uci[2..4];
                if !dests.iter().any(|existing| existing == to) {
                    dests.push(to.to_string());
                }
            }
        }
        dests
    }

    /// Attempt a human move from `from` to `to`.
    ///
    /// Returns [`HumanMoveOutcome::NeedsPromotion`] without mutating the game if
    /// multiple promotion suffixes match.
    pub fn try_human_drop(&mut self, from: &str, to: &str) -> HumanMoveOutcome {
        if !self.is_human_turn() {
            return HumanMoveOutcome::Rejected;
        }

        let matches: Vec<String> = self
            .snapshot
            .legal_moves
            .iter()
            .filter(|uci| uci.len() >= 4 && &uci[0..2] == from && &uci[2..4] == to)
            .cloned()
            .collect();

        match matches.len() {
            0 => HumanMoveOutcome::Rejected,
            1 => {
                let uci = matches.into_iter().next().expect("checked len == 1");
                if self.game.try_play(&uci).is_ok() {
                    self.move_counter += 1;
                    self.snapshot = self.game.snapshot();
                    self.last_move = Some(LastMove {
                        from: from.to_string(),
                        to: to.to_string(),
                        uci: uci.clone(),
                        by_ai: false,
                    });
                    self.status_error = None;
                    HumanMoveOutcome::Played(uci)
                } else {
                    HumanMoveOutcome::Rejected
                }
            }
            _ => {
                let mut choices = Vec::new();
                for (suffix, role) in [
                    ('q', Role::Queen),
                    ('r', Role::Rook),
                    ('b', Role::Bishop),
                    ('n', Role::Knight),
                ] {
                    if let Some(uci) = matches.iter().find(|m| m.len() == 5 && m.ends_with(suffix))
                    {
                        choices.push((role, uci.clone()));
                    }
                }
                if choices.is_empty() {
                    return HumanMoveOutcome::Rejected;
                }
                self.pending_promotion = Some(PendingPromotion {
                    from: from.to_string(),
                    to: to.to_string(),
                    choices,
                });
                HumanMoveOutcome::NeedsPromotion
            }
        }
    }

    /// Complete a pending pawn promotion with the chosen piece `role`.
    pub fn choose_promotion(&mut self, role: Role) -> bool {
        let Some(pending) = self.pending_promotion.take() else {
            return false;
        };
        let Some((_, uci)) = pending.choices.into_iter().find(|(r, _)| *r == role) else {
            return false;
        };

        if self.game.try_play(&uci).is_ok() {
            self.move_counter += 1;
            self.snapshot = self.game.snapshot();
            self.last_move = Some(LastMove {
                from: pending.from,
                to: pending.to,
                uci,
                by_ai: false,
            });
            self.status_error = None;
            true
        } else {
            false
        }
    }

    /// Cancel a pending pawn promotion without modifying the board.
    pub fn cancel_promotion(&mut self) {
        self.pending_promotion = None;
    }

    /// Spawn an AI request using `spawn` if it is Black's turn and no request is in flight.
    ///
    /// If a claimable draw is already available on Black's turn, the AI claims it
    /// immediately without launching a background move request.
    pub fn maybe_start_ai_with<F>(&mut self, spawn: F) -> bool
    where
        F: FnOnce(u64, AiMode, AiRequest) -> mpsc::Receiver<Result<AiDecision, AiError>>,
    {
        self.start_turn(|_, generation, mode, request| spawn(generation, mode, request))
    }

    fn start_turn<F>(&mut self, spawn: F) -> bool
    where
        F: FnOnce(&Self, u64, AiMode, AiRequest) -> mpsc::Receiver<Result<AiDecision, AiError>>,
    {
        if self.snapshot.status != GameStatus::Ongoing
            || self.snapshot.turn != Color::Black
            || self.snapshot.legal_moves.is_empty()
            || self.pending_ai.is_some()
            || self.status_error.is_some()
        {
            return false;
        }

        if let Some(&reason) = self.snapshot.claimable_draws.first() {
            let _ = self.game.claim_draw(reason, None);
            self.snapshot = self.game.snapshot();
            return false;
        }

        self.request_generation = self.request_generation.wrapping_add(1);
        let generation = self.request_generation;
        let request = AiRequest {
            fen: self.snapshot.fen.clone(),
            legal_moves: self.snapshot.legal_moves.clone(),
        };
        let mode = if std::mem::take(&mut self.retry_local) {
            AiMode::Local
        } else {
            self.ai_mode
        };
        let rx = spawn(self, generation, mode, request);
        self.pending_ai = Some(PendingAi {
            generation,
            mode,
            rx,
        });
        true
    }

    /// Dispatch a background thread for the active AI mode and invoke `on_done` when finished.
    pub fn maybe_start_ai(&mut self, on_done: impl FnOnce() + Send + 'static) -> bool {
        self.start_turn(move |controller, _gen, mode, request| {
            let simulate_timeout = mode == AiMode::DeepSeek && controller.simulate_timeout;
            // Only copy session credentials when dispatching an actual online turn.
            let config = if mode == AiMode::DeepSeek && !simulate_timeout {
                controller.effective_deepseek_config()
            } else {
                DeepSeekConfig::default()
            };
            let (tx, rx) = mpsc::channel();
            thread::spawn(move || {
                let result = if simulate_timeout {
                    chess_ai::simulate_timeout(&request)
                } else {
                    chess_ai::choose_move_with_config(mode, &request, &config)
                };
                let _ = tx.send(result);
                on_done();
            });
            rx
        })
    }

    /// Poll the active background AI channel without blocking.
    ///
    /// Returns `true` if controller state changed.
    pub fn poll_ai(&mut self) -> bool {
        let Some(pending) = self.pending_ai.as_ref() else {
            return false;
        };
        let generation = pending.generation;
        match pending.rx.try_recv() {
            Ok(result) => self.apply_ai_response(generation, result),
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => {
                self.pending_ai = None;
                self.status_error = Some("AI worker disconnected before returning a move".into());
                true
            }
        }
    }

    /// Apply a completed AI response if its `generation` still matches the active request.
    pub fn apply_ai_response(
        &mut self,
        generation: u64,
        result: Result<AiDecision, AiError>,
    ) -> bool {
        let Some(pending) = self.pending_ai.as_ref() else {
            return false;
        };
        if generation != self.request_generation || generation != pending.generation {
            return false;
        }
        let mode = pending.mode;
        self.pending_ai = None;
        match result {
            Ok(decision) => match self.game.try_play(&decision.uci) {
                Ok(()) => {
                    self.move_counter += 1;
                    let fallback_note = decision
                        .fallback_reason
                        .as_ref()
                        .map_or_else(|| "none".to_string(), ToString::to_string);
                    eprintln!(
                        "[AI] ply={} mode={} source={} uci={} latency_ms={} fallback={}",
                        self.move_counter,
                        mode,
                        decision.source,
                        decision.uci,
                        decision.latency_ms,
                        fallback_note
                    );

                    let from = decision.uci.get(0..2).unwrap_or("").to_string();
                    let to = decision.uci.get(2..4).unwrap_or("").to_string();
                    self.snapshot = self.game.snapshot();
                    self.last_move = Some(LastMove {
                        from,
                        to,
                        uci: decision.uci.clone(),
                        by_ai: true,
                    });
                    self.last_ai_decision = Some(decision);
                    self.status_error = None;
                    true
                }
                Err(err) => {
                    self.status_error = Some(format!(
                        "AI suggested invalid move '{}': {err:?}",
                        decision.uci
                    ));
                    true
                }
            },
            Err(err) => {
                self.status_error = Some(format!("AI failed to choose a move: {err}"));
                true
            }
        }
    }

    /// Retry the failed turn locally once, preserving the selected opponent.
    pub fn retry_ai_local(&mut self) {
        if self.status_error.take().is_some() {
            self.retry_local = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chess_ai::{AiSource, FallbackReason};
    use chess_core::DrawReason;

    #[test]
    fn opening_round_e2e4_and_fixed_e7e5() {
        let mut controller = GameController::new();
        assert_eq!(controller.snapshot().legal_moves.len(), 20);
        assert_eq!(controller.snapshot().turn, Color::White);

        assert_eq!(
            controller.try_human_drop("e2", "e4"),
            HumanMoveOutcome::Played("e2e4".to_string())
        );
        assert_eq!(controller.snapshot().turn, Color::Black);

        let started = controller.maybe_start_ai_with(|_gen, _mode, req| {
            assert!(req.legal_moves.iter().any(|m| m == "e7e5"));
            let (tx, rx) = mpsc::channel();
            tx.send(Ok(AiDecision {
                uci: "e7e5".to_string(),
                source: AiSource::Local,
                fallback_reason: None,
                raw_response: None,
                latency_ms: 0,
            }))
            .unwrap();
            rx
        });
        assert!(started);
        assert!(controller.poll_ai());

        assert_eq!(controller.snapshot().turn, Color::White);
        assert_eq!(
            controller.snapshot().fen,
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq e6 0 2"
        );
        assert_eq!(controller.last_move().map(|m| m.uci.as_str()), Some("e7e5"));
        assert_eq!(
            controller.last_ai_decision().map(|d| d.source),
            Some(AiSource::Local)
        );
    }

    #[test]
    fn illegal_drop_and_wrong_color_preserve_position() {
        let mut controller = GameController::new();
        let expected = Game::new().snapshot();

        assert_eq!(
            controller.try_human_drop("e2", "e5"),
            HumanMoveOutcome::Rejected
        );
        assert_eq!(controller.snapshot(), &expected);

        assert_eq!(
            controller.try_human_drop("e7", "e5"),
            HumanMoveOutcome::Rejected
        );
        assert_eq!(controller.snapshot(), &expected);
    }

    #[test]
    fn thinking_redraws_issue_single_request() {
        let mut controller = GameController::new();
        assert_eq!(
            controller.try_human_drop("e2", "e4"),
            HumanMoveOutcome::Played("e2e4".to_string())
        );

        let mut spawn_count = 0;
        let mut held_tx = None;

        for _ in 0..5 {
            controller.maybe_start_ai_with(|_gen, _mode, _req| {
                spawn_count += 1;
                let (tx, rx) = mpsc::channel();
                held_tx = Some(tx);
                rx
            });
            assert!(!controller.poll_ai());
        }

        assert_eq!(spawn_count, 1);
        assert!(controller.is_ai_thinking());
        drop(held_tx);
    }

    #[test]
    fn reset_during_thinking_discards_stale_response() {
        let mut controller = GameController::new();
        assert_eq!(
            controller.try_human_drop("e2", "e4"),
            HumanMoveOutcome::Played("e2e4".to_string())
        );

        let mut captured_gen = None;
        let started = controller.maybe_start_ai_with(|gen_id, _mode, _req| {
            captured_gen = Some(gen_id);
            let (_tx, rx) = mpsc::channel();
            rx
        });
        assert!(started);
        let stale_gen = captured_gen.unwrap();

        controller.reset();
        let applied = controller.apply_ai_response(
            stale_gen,
            Ok(AiDecision {
                uci: "e7e5".to_string(),
                source: AiSource::Local,
                fallback_reason: None,
                raw_response: None,
                latency_ms: 0,
            }),
        );
        assert!(!applied);
        assert_eq!(controller.snapshot().turn, Color::White);
        assert_eq!(controller.snapshot().pieces.len(), 32);
        assert_eq!(controller.last_ai_decision(), None);
        assert_eq!(controller.last_move(), None);
    }

    #[test]
    fn load_fen_updates_game_and_discards_stale_ai() {
        let mut controller = GameController::new();
        assert_eq!(
            controller.try_human_drop("e2", "e4"),
            HumanMoveOutcome::Played("e2e4".to_string())
        );

        let mut captured_gen = None;
        assert!(controller.maybe_start_ai_with(|gen_id, _mode, _req| {
            captured_gen = Some(gen_id);
            let (_tx, rx) = mpsc::channel();
            rx
        }));
        let stale_gen = captured_gen.unwrap();

        controller
            .load_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1")
            .unwrap();
        assert!(!controller.apply_ai_response(
            stale_gen,
            Ok(AiDecision {
                uci: "e7e5".to_string(),
                source: AiSource::Local,
                fallback_reason: None,
                raw_response: None,
                latency_ms: 0,
            }),
        ));

        assert_eq!(
            controller.try_human_drop("e1", "g1"),
            HumanMoveOutcome::Played("e1g1".to_string())
        );
        assert!(
            controller
                .snapshot()
                .pieces
                .iter()
                .any(|p| p.square == "g1" && p.role == Role::King && p.color == Color::White)
        );
        assert!(
            controller
                .snapshot()
                .pieces
                .iter()
                .any(|p| p.square == "f1" && p.role == Role::Rook && p.color == Color::White)
        );
    }

    #[test]
    fn load_invalid_fen_preserves_existing_game() {
        let mut controller = GameController::new();
        assert_eq!(
            controller.try_human_drop("e2", "e4"),
            HumanMoveOutcome::Played("e2e4".to_string())
        );
        let expected = controller.snapshot().clone();

        assert_eq!(
            controller.load_fen("invalid fen"),
            Err(FenError::InvalidFormat)
        );
        assert_eq!(controller.snapshot(), &expected);
    }

    #[test]
    fn stalemate_and_checkmate_lock_board_and_stop_ai() {
        let mut controller = GameController::new();
        controller
            .load_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1")
            .unwrap();
        assert!(controller.is_game_over());
        assert_eq!(
            controller.snapshot().status,
            GameStatus::Draw(DrawReason::Stalemate)
        );
        assert!(!controller.is_human_turn());
        assert!(!controller.maybe_start_ai_with(|_, _, _| panic!("AI must not run at stalemate")));

        controller
            .load_fen("6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1")
            .unwrap();
        assert_eq!(
            controller.try_human_drop("a1", "a8"),
            HumanMoveOutcome::Played("a1a8".to_string())
        );
        assert!(controller.is_game_over());
        assert_eq!(
            controller.snapshot().status,
            GameStatus::Checkmate {
                winner: Color::White
            }
        );
        assert!(!controller.maybe_start_ai_with(|_, _, _| panic!("AI must not run at checkmate")));
    }

    #[test]
    fn promotion_flow_and_cancel_via_from_fen() {
        let mut controller = GameController::new();
        controller.load_fen("7k/P7/8/8/8/8/8/7K w - - 0 1").unwrap();

        assert_eq!(
            controller.try_human_drop("a7", "a8"),
            HumanMoveOutcome::NeedsPromotion
        );
        assert_eq!(controller.pending_promotion().unwrap().choices.len(), 4);
        assert!(!controller.is_human_turn());

        controller.cancel_promotion();
        assert!(controller.pending_promotion().is_none());
        assert!(
            controller
                .snapshot()
                .pieces
                .iter()
                .any(|p| p.square == "a7" && p.role == Role::Pawn && p.color == Color::White)
        );

        assert_eq!(
            controller.try_human_drop("a7", "a8"),
            HumanMoveOutcome::NeedsPromotion
        );
        assert!(controller.choose_promotion(Role::Knight));
        assert_eq!(
            controller.last_move().map(|m| m.uci.as_str()),
            Some("a7a8n")
        );
        assert!(
            controller
                .snapshot()
                .pieces
                .iter()
                .any(|p| p.square == "a8" && p.role == Role::Knight && p.color == Color::White)
        );
    }

    #[test]
    fn human_and_ai_draw_claims() {
        let mut white_claim = GameController::new();
        white_claim
            .load_fen("4k3/8/8/8/8/8/8/4K2R w - - 100 60")
            .unwrap();
        assert_eq!(
            white_claim.snapshot().claimable_draws,
            vec![DrawClaimReason::FiftyMoveRule]
        );
        white_claim
            .claim_draw(DrawClaimReason::FiftyMoveRule)
            .unwrap();
        assert_eq!(
            white_claim.snapshot().status,
            GameStatus::Draw(DrawReason::FiftyMoveRule)
        );
        assert!(white_claim.is_game_over());

        let mut ai_claim = GameController::new();
        ai_claim
            .load_fen("4k3/8/8/8/8/8/8/4K2R b - - 100 60")
            .unwrap();
        assert!(!ai_claim.maybe_start_ai_with(|_, _, _| panic!("AI should claim draw directly")));
        assert_eq!(
            ai_claim.snapshot().status,
            GameStatus::Draw(DrawReason::FiftyMoveRule)
        );
        assert!(ai_claim.is_game_over());
    }

    #[test]
    fn all_demo_presets_load_and_expose_expected_moves() {
        let mut controller = GameController::new();
        for preset in DEMO_PRESETS {
            controller
                .load_fen(preset.fen)
                .unwrap_or_else(|err| panic!("preset '{}' failed to load: {err}", preset.name));
        }

        let en_passant = DEMO_PRESETS
            .iter()
            .find(|p| p.name == "En Passant (e5d6)")
            .expect("En Passant preset exists");
        controller.load_fen(en_passant.fen).unwrap();
        assert!(
            controller
                .snapshot()
                .legal_moves
                .iter()
                .any(|m| m == "e5d6")
        );
        assert_eq!(
            controller.try_human_drop("e5", "d6"),
            HumanMoveOutcome::Played("e5d6".to_string())
        );
        assert!(
            controller
                .snapshot()
                .pieces
                .iter()
                .any(|p| p.square == "d6" && p.color == Color::White && p.role == Role::Pawn)
        );
        assert!(
            !controller
                .snapshot()
                .pieces
                .iter()
                .any(|p| p.square == "d5")
        );
    }

    #[test]
    fn deepseek_mode_and_timeout_fallback_allow_continued_play() {
        let mut controller = GameController::new();
        controller.set_ai_mode(AiMode::DeepSeek);
        assert_eq!(controller.ai_mode(), AiMode::DeepSeek);

        assert_eq!(
            controller.try_human_drop("e2", "e4"),
            HumanMoveOutcome::Played("e2e4".to_string())
        );

        let started = controller.maybe_start_ai_with(|_gen, mode, _req| {
            assert_eq!(mode, AiMode::DeepSeek);
            let (tx, rx) = mpsc::channel();
            tx.send(Ok(AiDecision {
                uci: "e7e5".to_string(),
                source: AiSource::LocalFallback,
                fallback_reason: Some(FallbackReason::Timeout),
                raw_response: None,
                latency_ms: 42,
            }))
            .unwrap();
            rx
        });
        assert!(started);
        assert!(controller.poll_ai());

        let decision = controller.last_ai_decision().unwrap();
        assert_eq!(decision.source, AiSource::LocalFallback);
        assert_eq!(decision.fallback_reason, Some(FallbackReason::Timeout));
        assert_eq!(
            controller.try_human_drop("d2", "d4"),
            HumanMoveOutcome::Played("d2d4".to_string())
        );
    }

    #[test]
    fn deepseek_valid_reply_records_deepseek_source() {
        let mut controller = GameController::new();
        controller.set_ai_mode(AiMode::DeepSeek);

        assert_eq!(
            controller.try_human_drop("e2", "e4"),
            HumanMoveOutcome::Played("e2e4".to_string())
        );

        let started = controller.maybe_start_ai_with(|_gen, mode, _req| {
            assert_eq!(mode, AiMode::DeepSeek);
            let (tx, rx) = mpsc::channel();
            tx.send(Ok(AiDecision {
                uci: "c7c5".to_string(),
                source: AiSource::DeepSeek,
                fallback_reason: None,
                raw_response: Some("c7c5".to_string()),
                latency_ms: 310,
            }))
            .unwrap();
            rx
        });
        assert!(started);
        assert!(controller.poll_ai());

        let decision = controller.last_ai_decision().unwrap();
        assert_eq!(decision.uci, "c7c5");
        assert_eq!(decision.source, AiSource::DeepSeek);
        assert_eq!(decision.fallback_reason, None);
    }

    #[test]
    fn local_retry_is_one_shot_and_reply_cannot_be_reused() {
        let mut c = GameController::new();
        c.set_ai_mode(AiMode::DeepSeek);
        c.try_human_drop("e2", "e4");
        c.maybe_start_ai_with(|_, _, _| mpsc::channel().1);
        assert!(c.poll_ai());
        assert!(c.status_error().is_some());
        c.retry_ai_local();
        let mut token = 0;
        assert!(c.maybe_start_ai_with(|generation, mode, _| {
            token = generation;
            assert_eq!(mode, AiMode::Local);
            mpsc::channel().1
        }));
        assert_eq!(c.pending_ai_mode(), Some(AiMode::Local));
        assert_eq!(c.ai_mode(), AiMode::DeepSeek);
        let reply = |uci: &str| {
            Ok(AiDecision {
                uci: uci.into(),
                source: AiSource::Local,
                fallback_reason: None,
                raw_response: None,
                latency_ms: 0,
            })
        };
        assert!(c.apply_ai_response(token, reply("e7e5")));
        assert!(!c.apply_ai_response(token, reply("d2d4")));
        c.try_human_drop("d2", "d4");
        assert!(c.maybe_start_ai_with(|_, mode, _| {
            assert_eq!(mode, AiMode::DeepSeek);
            mpsc::channel().1
        }));
    }

    #[test]
    fn declared_draw_is_checked_before_drop() {
        let mut c = GameController::new();
        c.load_fen("4k3/8/8/8/8/8/4P3/4K2R w - - 99 60").unwrap();
        let before = c.snapshot().clone();
        let reason = DrawClaimReason::FiftyMoveRule;
        assert!(c.intended_draws().contains(&("h1g1".into(), reason)));
        assert!(!c.intended_draws().contains(&("e2e4".into(), reason)));
        assert_eq!(
            c.claim_draw_with_move(reason, "e2e4"),
            Err(ClaimError::ConditionNotMet)
        );
        assert_eq!(c.snapshot(), &before);
        c.claim_draw_with_move(reason, "h1g1").unwrap();
        assert!(c.is_game_over());
        assert!(c.intended_draws().is_empty());
        assert_eq!(c.snapshot().fen, before.fen);
        assert!(c.last_move().is_none());
    }

    #[test]
    fn session_api_key_and_model_override_survive_reset_and_clear_on_blank() {
        let mut c = GameController::new();
        assert!(!c.has_session_api_key());

        c.set_deepseek_api_key("  test-session-key  ");
        c.set_deepseek_model("  deepseek-chat  ");
        assert!(c.has_session_api_key());
        assert!(c.has_deepseek_api_key());
        let cfg = c.effective_deepseek_config();
        assert_eq!(cfg.api_key.as_deref(), Some("test-session-key"));
        assert_eq!(cfg.model, "deepseek-chat");

        c.reset();
        assert!(c.has_session_api_key());
        assert_eq!(
            c.effective_deepseek_config().api_key.as_deref(),
            Some("test-session-key")
        );
        assert_eq!(c.effective_deepseek_config().model, "deepseek-chat");

        c.load_fen("rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1")
            .unwrap();
        assert!(c.has_session_api_key());
        assert_eq!(
            c.effective_deepseek_config().api_key.as_deref(),
            Some("test-session-key")
        );
        assert_eq!(c.effective_deepseek_config().model, "deepseek-chat");

        c.set_deepseek_api_key("   ");
        c.set_deepseek_model("   ");
        assert!(!c.has_session_api_key());
        assert_eq!(c.effective_deepseek_config(), DeepSeekConfig::from_env());
    }
}
