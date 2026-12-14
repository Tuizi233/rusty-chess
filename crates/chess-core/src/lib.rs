//! Chess positions, legal moves and draw claims for Rusty Chess.
//!
//! Wraps [shakmaty](https://docs.rs/shakmaty/0.30.3/shakmaty/) to provide a game model
//! for the desktop board and reproducible positions for AI experiments.
//! Two wire formats are shared across the workspace:
//!
//! - **FEN** describes a complete position: side to move, castling rights, en passant target square, and move clocks. See [`PositionView::fen`].
//! - **UCI** describes a single move in lowercase coordinates, such as `e2e4`, kingside castling `e1g1`, or knight promotion `a7a8n`. See [`Game::try_play`].

use std::collections::HashMap;
use std::fmt;

use shakmaty::{
    CastlingMode, Chess, EnPassantMode, Move, Position,
    fen::{Epd, Fen},
    uci::UciMove,
};
pub use shakmaty::{Color, Role};

/// Single source of truth for a chess game, owned by the application layer.
///
/// Tracks the active [`Chess`] position, repetition counts for threefold and
/// fivefold claims, and the terminal game outcome. State can only be mutated
/// through the public methods below.
pub struct Game {
    position: Chess,
    position_counts: HashMap<Epd, u32>,
    status: GameStatus,
}

impl Default for Game {
    fn default() -> Self {
        Self::new()
    }
}

/// UI-ready representation of a single piece on the board, avoiding FEN parsing in the frontend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PieceView {
    /// Lowercase coordinate square name, such as `e4`.
    pub square: String,
    /// Side that owns the piece.
    pub color: Color,
    /// Piece role: pawn, knight, bishop, rook, queen, or king.
    pub role: Role,
}

/// Specific reason a game ended in a draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawReason {
    /// Stalemate: the side to move has no legal moves and is not in check.
    Stalemate,
    /// Neither side has sufficient material to deliver checkmate (e.g. king vs. king or king and bishop vs. king).
    InsufficientMaterial,
    /// Player or AI claimed a draw by threefold repetition.
    ThreefoldRepetition,
    /// Automatic draw triggered by fivefold repetition.
    FivefoldRepetition,
    /// Player or AI claimed a draw under the 50-move rule (100 halfmoves without capture or pawn move).
    FiftyMoveRule,
    /// Automatic draw triggered by the 75-move rule (150 halfmoves without capture or pawn move).
    SeventyFiveMoveRule,
}

/// Current outcome status of a [`Game`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameStatus {
    /// The game is still in progress.
    Ongoing,
    /// Checkmate has been delivered by `winner`.
    Checkmate {
        /// Winning side.
        winner: Color,
    },
    /// The game ended in a draw for the given reason.
    Draw(DrawReason),
}

/// Draw condition that can currently be claimed voluntarily.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawClaimReason {
    /// The same position has occurred at least three times (comparing side to move, piece placement, castling rights, and legal en passant).
    ThreefoldRepetition,
    /// 50 consecutive full moves (halfmove clock >= 100) with no captures and no pawn moves.
    FiftyMoveRule,
}

impl From<DrawClaimReason> for DrawReason {
    fn from(reason: DrawClaimReason) -> Self {
        match reason {
            DrawClaimReason::ThreefoldRepetition => Self::ThreefoldRepetition,
            DrawClaimReason::FiftyMoveRule => Self::FiftyMoveRule,
        }
    }
}

/// Read-only snapshot of a position, produced by [`Game::snapshot`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PositionView {
    /// All pieces currently on the board with their square, color, and role.
    pub pieces: Vec<PieceView>,
    /// Side to move.
    pub turn: Color,
    /// Complete six-field FEN string.
    pub fen: String,
    /// All legal moves in lowercase UCI notation; empty once the game is over.
    pub legal_moves: Vec<String>,
    /// Whether the side to move is currently in check.
    pub in_check: bool,
    /// Current game status (ongoing, checkmate, or draw).
    pub status: GameStatus,
    /// Draw conditions currently satisfied and directly claimable on this position.
    pub claimable_draws: Vec<DrawClaimReason>,
}

/// Reason [`Game::try_play`] rejected a move.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MoveError {
    /// Input is not well-formed lowercase UCI notation (unknown square, invalid promotion piece, etc.).
    InvalidFormat,
    /// Syntax is valid UCI, but the move is illegal in the current position.
    IllegalMove,
    /// The game has already ended.
    GameOver,
}

/// Reason [`Game::from_fen`] rejected a FEN string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FenError {
    /// FEN string is syntactically invalid (must have 6 standard fields with valid characters).
    InvalidFormat,
    /// Syntactically valid FEN, but the resulting board violates standard chess rules.
    IllegalPosition,
}

impl fmt::Display for FenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidFormat => f.write_str("invalid FEN format (expected 6 standard fields)"),
            Self::IllegalPosition => f.write_str("illegal chess position in FEN"),
        }
    }
}

impl std::error::Error for FenError {}

/// Reason [`Game::claim_draw`] rejected a draw claim.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClaimError {
    /// The game has already ended.
    GameOver,
    /// The declared intended move is not valid lowercase UCI syntax.
    InvalidMoveFormat,
    /// The declared intended move is illegal in the current position.
    IllegalMove,
    /// Neither the current position nor the position after the intended move satisfies the claimed condition, or the intended move delivers checkmate.
    ConditionNotMet,
}

impl fmt::Display for ClaimError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::GameOver => f.write_str("game is already over"),
            Self::InvalidMoveFormat => f.write_str("invalid UCI format for intended move"),
            Self::IllegalMove => f.write_str("intended move is illegal"),
            Self::ConditionNotMet => f.write_str("draw claim condition is not met"),
        }
    }
}

impl std::error::Error for ClaimError {}

impl Game {
    /// Start a new game from the standard opening position with White to move,
    /// recording the starting position in the repetition history.
    pub fn new() -> Self {
        let position = Chess::default();
        let mut position_counts = HashMap::new();
        position_counts.insert(epd_key(&position), 1);
        Self {
            position,
            position_counts,
            status: GameStatus::Ongoing,
        }
    }

    /// Load a position from a standard six-field FEN string for testing, rule checks, and demos.
    ///
    /// Preserves the halfmove and fullmove counters from the FEN and starts repetition
    /// tracking with a count of 1 for the loaded position. Returns [`FenError`] if the
    /// FEN is malformed or illegal in standard chess.
    pub fn from_fen(fen: &str) -> Result<Self, FenError> {
        // shakmaty also accepts chess variant syntax and silently normalizes or clamps counters;
        // enforce a lossless round-trip of standard six-field FEN.
        let fields: Vec<_> = fen.split_whitespace().collect();
        if fields.len() != 6 {
            return Err(FenError::InvalidFormat);
        }
        let normalized = fields.join(" ");
        let parsed: Fen = normalized.parse().map_err(|_| FenError::InvalidFormat)?;
        if parsed.to_string() != normalized
            || !fields[0]
                .bytes()
                .all(|b| b"prnbqkPRNBQK12345678/".contains(&b))
            || !fields[2].bytes().all(|b| b"KQkq-".contains(&b))
        {
            return Err(FenError::InvalidFormat);
        }
        let position: Chess = parsed
            .into_position(CastlingMode::Standard)
            .map_err(|_| FenError::IllegalPosition)?;

        let mut position_counts = HashMap::new();
        position_counts.insert(epd_key(&position), 1);
        let status = evaluate_automatic_status(&position, 1);

        Ok(Self {
            position,
            position_counts,
            status,
        })
    }

    /// Build a read-only snapshot of the current position.
    ///
    /// Once the game has ended, `legal_moves` and `claimable_draws` are both empty
    /// so callers can lock board interaction directly.
    pub fn snapshot(&self) -> PositionView {
        let position = &self.position;
        let pieces = position
            .board()
            .iter()
            .map(|(square, piece)| PieceView {
                square: square.to_string(),
                color: piece.color,
                role: piece.role,
            })
            .collect();

        let (legal_moves, claimable_draws) = if self.status != GameStatus::Ongoing {
            (Vec::new(), Vec::new())
        } else {
            let moves = position
                .legal_moves()
                .into_iter()
                .map(|m| UciMove::from_move(m, CastlingMode::Standard).to_string())
                .collect();
            let count = self
                .position_counts
                .get(&epd_key(position))
                .copied()
                .unwrap_or(0);
            let mut claims = Vec::new();
            if can_claim_draw(position, count, DrawClaimReason::ThreefoldRepetition) {
                claims.push(DrawClaimReason::ThreefoldRepetition);
            }
            if can_claim_draw(position, count, DrawClaimReason::FiftyMoveRule) {
                claims.push(DrawClaimReason::FiftyMoveRule);
            }
            (moves, claims)
        };

        PositionView {
            pieces,
            turn: position.turn(),
            fen: Fen::from_position(position, EnPassantMode::Always).to_string(),
            legal_moves,
            in_check: position.is_check(),
            status: self.status,
            claimable_draws,
        }
    }

    /// Play a single UCI move, updating the board, repetition history, and automatic terminal status only on success.
    ///
    /// Distinguishes finished games ([`MoveError::GameOver`]), malformed UCI strings
    /// ([`MoveError::InvalidFormat`]), and syntactically valid illegal moves
    /// ([`MoveError::IllegalMove`]). On any error, the position and repetition history
    /// remain untouched so callers can compare before/after snapshots.
    pub fn try_play(&mut self, uci: &str) -> Result<(), MoveError> {
        if self.status != GameStatus::Ongoing {
            return Err(MoveError::GameOver);
        }
        let legal = parse_legal_move(&self.position, uci)?;
        self.position.play_unchecked(legal);

        let key = epd_key(&self.position);
        let count = {
            let entry = self.position_counts.entry(key).or_insert(0);
            *entry += 1;
            *entry
        };
        self.status = evaluate_automatic_status(&self.position, count);
        Ok(())
    }

    /// Return all `(uci, reason)` pairs eligible for an intended-move draw claim without modifying history.
    pub fn intended_draws(&self) -> Vec<(String, DrawClaimReason)> {
        if self.status != GameStatus::Ongoing
            || (self.position.halfmoves() < 99 && !self.position_counts.values().any(|&n| n >= 2))
        {
            return Vec::new();
        }
        let mut options = Vec::new();
        for legal in self.position.legal_moves() {
            let mut next = self.position.clone();
            next.play_unchecked(legal);
            for reason in [
                DrawClaimReason::ThreefoldRepetition,
                DrawClaimReason::FiftyMoveRule,
            ] {
                if self.can_claim_after(&next, reason) {
                    options.push((
                        UciMove::from_move(legal, CastlingMode::Standard).to_string(),
                        reason,
                    ));
                }
            }
        }
        options
    }

    fn can_claim_after(&self, next: &Chess, reason: DrawClaimReason) -> bool {
        let count = self
            .position_counts
            .get(&epd_key(next))
            .copied()
            .unwrap_or(0)
            + 1;
        can_claim_draw(next, count, reason) && !next.is_checkmate()
    }

    /// Claim a draw by threefold repetition or the 50-move rule.
    ///
    /// - When `intended_move` is `None`, validates the claim against the current position.
    /// - When `intended_move` is `Some(uci)`, simulates the move on a clone first to verify
    ///   it is legal, does not deliver checkmate, and satisfies the claimed draw condition.
    ///
    /// On success, only updates the terminal status; any declared intended move is not
    /// played on the board. On error, all game state remains unchanged.
    pub fn claim_draw(
        &mut self,
        reason: DrawClaimReason,
        intended_move: Option<&str>,
    ) -> Result<(), ClaimError> {
        if self.status != GameStatus::Ongoing {
            return Err(ClaimError::GameOver);
        }

        match intended_move {
            None => {
                let count = self
                    .position_counts
                    .get(&epd_key(&self.position))
                    .copied()
                    .unwrap_or(0);
                if can_claim_draw(&self.position, count, reason) {
                    self.status = GameStatus::Draw(reason.into());
                    Ok(())
                } else {
                    Err(ClaimError::ConditionNotMet)
                }
            }
            Some(uci) => {
                let legal = parse_legal_move(&self.position, uci).map_err(|err| match err {
                    MoveError::InvalidFormat => ClaimError::InvalidMoveFormat,
                    MoveError::IllegalMove => ClaimError::IllegalMove,
                    MoveError::GameOver => ClaimError::GameOver,
                })?;

                let mut next_pos = self.position.clone();
                next_pos.play_unchecked(legal);
                if !self.can_claim_after(&next_pos, reason) {
                    return Err(ClaimError::ConditionNotMet);
                }

                self.status = GameStatus::Draw(reason.into());
                Ok(())
            }
        }
    }
}

/// Build a canonical EPD key for FIDE repetition detection (ignores move clocks, keeps only legal en passant rights).
fn epd_key(position: &Chess) -> Epd {
    Epd::from_position(position, EnPassantMode::Legal)
}

fn can_claim_draw(position: &Chess, repetition_count: u32, reason: DrawClaimReason) -> bool {
    match reason {
        DrawClaimReason::ThreefoldRepetition => repetition_count >= 3,
        DrawClaimReason::FiftyMoveRule => position.halfmoves() >= 100,
    }
}

/// Evaluate automatic terminal status by FIDE precedence (checkmate takes priority over fivefold repetition and the 75-move rule).
fn evaluate_automatic_status(position: &Chess, repetition_count: u32) -> GameStatus {
    if position.is_checkmate() {
        return GameStatus::Checkmate {
            winner: position.turn().other(),
        };
    }
    if position.is_stalemate() {
        return GameStatus::Draw(DrawReason::Stalemate);
    }
    if position.is_insufficient_material() {
        return GameStatus::Draw(DrawReason::InsufficientMaterial);
    }
    if repetition_count >= 5 {
        return GameStatus::Draw(DrawReason::FivefoldRepetition);
    }
    if position.halfmoves() >= 150 {
        return GameStatus::Draw(DrawReason::SeventyFiveMoveRule);
    }
    GameStatus::Ongoing
}

fn parse_legal_move(position: &Chess, uci: &str) -> Result<Move, MoveError> {
    let parsed: UciMove = uci.parse().map_err(|_| MoveError::InvalidFormat)?;
    // Accept only standard moves (excluding drops, null moves, etc.) with q/r/b/n
    // promotions whose normalized string matches the raw input byte-for-byte,
    // rejecting case mismatches or trailing characters as `InvalidFormat`.
    match parsed {
        UciMove::Normal {
            promotion: None | Some(Role::Queen | Role::Rook | Role::Bishop | Role::Knight),
            ..
        } if parsed.to_string() == uci => {}
        _ => return Err(MoveError::InvalidFormat),
    }
    let legal = parsed
        .to_move(position)
        .map_err(|_| MoveError::IllegalMove)?;
    // Accept only standard UCI castling notation (such as e1g1).
    if UciMove::from_move(legal, CastlingMode::Standard) != parsed {
        return Err(MoveError::IllegalMove);
    }
    Ok(legal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opening_round() {
        let mut game = Game::new();
        let start = game.snapshot();
        assert_eq!(start.turn, Color::White);
        assert_eq!(start.pieces.len(), 32);
        assert_eq!(start.legal_moves.len(), 20);
        assert_eq!(start.status, GameStatus::Ongoing);
        assert!(start.claimable_draws.is_empty());
        assert!(start.legal_moves.iter().any(|m| m == "e2e4"));

        game.try_play("e2e4").unwrap();
        let reply = game.snapshot();
        assert_eq!(reply.turn, Color::Black);
        assert!(reply.legal_moves.iter().any(|m| m == "e7e5"));
        game.try_play("e7e5").unwrap();
        let next = game.snapshot();
        assert_eq!(next.turn, Color::White);
        assert_eq!(
            next.fen,
            "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq e6 0 2"
        );
    }

    #[test]
    fn rejected_moves_preserve_position() {
        let mut game = Game::new();
        let start = game.snapshot();
        for (input, error) in [
            ("e9e4", MoveError::InvalidFormat),
            ("e7e5", MoveError::IllegalMove),
            ("e2e5", MoveError::IllegalMove),
        ] {
            assert_eq!(game.try_play(input), Err(error));
            assert_eq!(game.snapshot(), start);
        }
    }

    #[test]
    fn from_fen_accepts_valid_and_rejects_invalid() {
        let fen = "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 12 34";
        let game = Game::from_fen(fen).unwrap();
        let snap = game.snapshot();
        assert_eq!(snap.fen, fen);
        assert_eq!(snap.status, GameStatus::Ongoing);
        assert_eq!(snap.turn, Color::White);

        assert_eq!(
            Game::from_fen("rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq -").err(),
            Some(FenError::InvalidFormat)
        );
        assert_eq!(
            Game::from_fen("not-a-fen 1 2 3 4 5").err(),
            Some(FenError::InvalidFormat)
        );
        // Illegal position missing the Black king.
        assert_eq!(
            Game::from_fen("8/8/8/8/8/8/8/4K3 w - - 0 1").err(),
            Some(FenError::IllegalPosition)
        );
    }

    #[test]
    fn normal_capture_resets_halfmoves_and_wrong_turn_rejected() {
        // White bishop on d3 captures Black pawn on f5 with prior halfmove clock at 15.
        let mut game = Game::from_fen("4k3/8/8/5p2/8/3B4/8/4K3 w - - 15 20").unwrap();
        let before = game.snapshot();
        assert_eq!(game.try_play("e8d8"), Err(MoveError::IllegalMove));
        assert_eq!(game.snapshot(), before);

        game.try_play("d3f5").unwrap();
        let after = game.snapshot();
        assert_eq!(after.turn, Color::Black);
        assert_eq!(after.fen, "4k3/8/8/5B2/8/8/8/4K3 b - - 0 20");
        assert!(
            !after
                .pieces
                .iter()
                .any(|p| p.square == "f5" && p.color == Color::Black)
        );
    }

    #[test]
    fn pinned_piece_cannot_expose_own_king() {
        // Black rook on e8 pins White rook on e2 along the e-file; it cannot leave the file.
        let mut game = Game::from_fen("4r2k/8/8/8/8/8/4R3/4K3 w - - 0 1").unwrap();
        let before = game.snapshot();
        assert_eq!(game.try_play("e2d2"), Err(MoveError::IllegalMove));
        assert_eq!(game.snapshot(), before);
        // Moving along the pin ray to e4 is legal.
        assert_eq!(game.try_play("e2e4"), Ok(()));
    }

    #[test]
    fn castling_short_long_and_through_attacked_square() {
        let mut game = Game::from_fen("r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1").unwrap();
        game.try_play("e1g1").unwrap();
        let after_short = game.snapshot();
        assert!(
            after_short
                .pieces
                .iter()
                .any(|p| p.square == "g1" && p.color == Color::White && p.role == Role::King)
        );
        assert!(
            after_short
                .pieces
                .iter()
                .any(|p| p.square == "f1" && p.color == Color::White && p.role == Role::Rook)
        );
        assert_eq!(after_short.fen, "r3k2r/8/8/8/8/8/8/R4RK1 b kq - 1 1");

        // Black queenside castling.
        game.try_play("e8c8").unwrap();
        let after_long = game.snapshot();
        assert!(
            after_long
                .pieces
                .iter()
                .any(|p| p.square == "c8" && p.color == Color::Black && p.role == Role::King)
        );
        assert!(
            after_long
                .pieces
                .iter()
                .any(|p| p.square == "d8" && p.color == Color::Black && p.role == Role::Rook)
        );

        // Black bishop on c4 attacks f1, blocking White kingside castling through check.
        let mut blocked = Game::from_fen("4k3/8/8/8/2b5/8/8/R3K2R w KQ - 0 1").unwrap();
        assert_eq!(blocked.try_play("e1g1"), Err(MoveError::IllegalMove));
        assert_eq!(blocked.try_play("e1c1"), Ok(()));
    }

    #[test]
    fn en_passant_capture_and_expiration() {
        let mut game = Game::new();
        for uci in ["e2e4", "a7a6", "e4e5", "d7d5"] {
            game.try_play(uci).unwrap();
        }
        assert!(game.snapshot().legal_moves.iter().any(|m| m == "e5d6"));

        // Branch 1: immediate en passant capture.
        let mut capture_branch = Game::from_fen(&game.snapshot().fen).unwrap();
        capture_branch.try_play("e5d6").unwrap();
        let cap_snap = capture_branch.snapshot();
        assert!(
            cap_snap
                .pieces
                .iter()
                .any(|p| p.square == "d6" && p.color == Color::White && p.role == Role::Pawn)
        );
        assert!(!cap_snap.pieces.iter().any(|p| p.square == "d5"));

        // Branch 2: en passant right expires after playing another move.
        game.try_play("a2a3").unwrap();
        game.try_play("h7h6").unwrap();
        assert!(!game.snapshot().legal_moves.iter().any(|m| m == "e5d6"));
        assert_eq!(game.try_play("e5d6"), Err(MoveError::IllegalMove));
    }

    #[test]
    fn all_four_promotions() {
        let base_fen = "7k/P7/8/8/8/8/8/7K w - - 0 1";
        for (suffix, role) in [
            ("q", Role::Queen),
            ("r", Role::Rook),
            ("b", Role::Bishop),
            ("n", Role::Knight),
        ] {
            let mut game = Game::from_fen(base_fen).unwrap();
            let uci = format!("a7a8{suffix}");
            game.try_play(&uci).unwrap();
            let snap = game.snapshot();
            assert!(
                snap.pieces
                    .iter()
                    .any(|p| p.square == "a8" && p.color == Color::White && p.role == role)
            );
        }

        let mut invalid = Game::from_fen(base_fen).unwrap();
        assert_eq!(invalid.try_play("a7a8"), Err(MoveError::IllegalMove));
        assert_eq!(invalid.try_play("a7a8k"), Err(MoveError::InvalidFormat));
    }

    #[test]
    fn checkmate_stalemate_and_insufficient_material() {
        // Fool's mate: Black checkmates White on move 2.
        let mut mate = Game::new();
        for uci in ["f2f3", "e7e5", "g2g4", "d8h4"] {
            mate.try_play(uci).unwrap();
        }
        let mate_snap = mate.snapshot();
        assert_eq!(
            mate_snap.status,
            GameStatus::Checkmate {
                winner: Color::Black
            }
        );
        assert!(mate_snap.in_check);
        assert!(mate_snap.legal_moves.is_empty());
        assert_eq!(mate.try_play("e2e4"), Err(MoveError::GameOver));

        // Stalemate.
        let mut stalemate = Game::from_fen("7k/5Q2/6K1/8/8/8/8/8 b - - 0 1").unwrap();
        let stale_snap = stalemate.snapshot();
        assert_eq!(stale_snap.status, GameStatus::Draw(DrawReason::Stalemate));
        assert!(!stale_snap.in_check);
        assert!(stale_snap.legal_moves.is_empty());
        assert_eq!(stalemate.try_play("h8g8"), Err(MoveError::GameOver));

        // Insufficient material (king vs. king).
        let insufficient = Game::from_fen("4k3/8/8/8/8/8/8/4K3 w - - 0 1").unwrap();
        assert_eq!(
            insufficient.snapshot().status,
            GameStatus::Draw(DrawReason::InsufficientMaterial)
        );
        assert!(insufficient.snapshot().legal_moves.is_empty());
    }

    #[test]
    fn threefold_claimable_intended_move_and_fivefold_automatic() {
        let mut game = Game::new();
        let cycle = ["g1f3", "g8f6", "f3g1", "f6g8"];

        // First cycle -> 2nd occurrence of the starting position.
        for uci in cycle {
            game.try_play(uci).unwrap();
        }
        assert!(game.snapshot().claimable_draws.is_empty());
        assert_eq!(
            game.claim_draw(DrawClaimReason::ThreefoldRepetition, None),
            Err(ClaimError::ConditionNotMet)
        );

        // First three plies of the second cycle -> test intended-move draw claim.
        for uci in ["g1f3", "g8f6", "f3g1"] {
            game.try_play(uci).unwrap();
        }
        // An invalid intended move does not satisfy threefold repetition and leaves state untouched.
        let before_bad_claim = game.snapshot();
        assert_eq!(
            game.claim_draw(DrawClaimReason::ThreefoldRepetition, Some("a7a6")),
            Err(ClaimError::ConditionNotMet)
        );
        assert_eq!(game.snapshot(), before_bad_claim);

        // Complete the 2nd cycle -> 3rd occurrence, threefold repetition is claimable.
        game.try_play("f6g8").unwrap();
        assert_eq!(
            game.snapshot().claimable_draws,
            vec![DrawClaimReason::ThreefoldRepetition]
        );

        // Demonstrate claiming via an intended move one ply earlier.
        let mut intended = Game::new();
        for uci in ["g1f3", "g8f6", "f3g1", "f6g8", "g1f3", "g8f6", "f3g1"] {
            intended.try_play(uci).unwrap();
        }
        let before = intended.snapshot();
        let history = intended.position_counts.clone();
        assert!(
            intended
                .intended_draws()
                .contains(&("f6g8".into(), DrawClaimReason::ThreefoldRepetition))
        );
        intended
            .claim_draw(DrawClaimReason::ThreefoldRepetition, Some("f6g8"))
            .unwrap();
        assert_eq!(intended.snapshot().fen, before.fen);
        assert_eq!(intended.position_counts, history);
        assert!(intended.intended_draws().is_empty());
        assert_eq!(
            intended.snapshot().status,
            GameStatus::Draw(DrawReason::ThreefoldRepetition)
        );
        assert!(intended.snapshot().legal_moves.is_empty());

        // Decline the claim and repeat twice more -> 5th occurrence triggers automatic draw.
        for _ in 0..2 {
            for uci in cycle {
                game.try_play(uci).unwrap();
            }
        }
        assert_eq!(
            game.snapshot().status,
            GameStatus::Draw(DrawReason::FivefoldRepetition)
        );
        assert!(game.snapshot().legal_moves.is_empty());
    }

    #[test]
    fn fifty_move_claimable_seventy_five_automatic_and_pawn_reset() {
        let mut game = Game::from_fen("4k3/8/8/8/8/8/4P3/4K2R w - - 99 50").unwrap();
        assert!(game.snapshot().claimable_draws.is_empty());
        assert_eq!(
            game.claim_draw(DrawClaimReason::FiftyMoveRule, None),
            Err(ClaimError::ConditionNotMet)
        );

        // Claim directly via an intended move reaching 100 halfmoves.
        let mut intended = Game::from_fen("4k3/8/8/8/8/8/4P3/4K2R w - - 99 50").unwrap();
        let before = intended.snapshot();
        let history = intended.position_counts.clone();
        assert!(
            intended
                .intended_draws()
                .contains(&("h1g1".into(), DrawClaimReason::FiftyMoveRule))
        );
        intended
            .claim_draw(DrawClaimReason::FiftyMoveRule, Some("h1g1"))
            .unwrap();
        assert_eq!(intended.snapshot().fen, before.fen);
        assert_eq!(intended.position_counts, history);
        assert!(intended.intended_draws().is_empty());
        assert_eq!(
            intended.snapshot().status,
            GameStatus::Draw(DrawReason::FiftyMoveRule)
        );

        // Reach 100 halfmoves normally to enable the claim; a pawn push then resets the clock.
        game.try_play("h1g1").unwrap();
        assert_eq!(
            game.snapshot().claimable_draws,
            vec![DrawClaimReason::FiftyMoveRule]
        );
        game.try_play("e8d8").unwrap();
        game.try_play("e2e4").unwrap();
        assert!(game.snapshot().fen.ends_with(" 0 51"));
        assert!(game.snapshot().claimable_draws.is_empty());

        // 149 -> 150 halfmoves triggers an automatic 75-move rule draw.
        let mut auto_draw = Game::from_fen("4k3/8/8/8/8/8/8/4K2R w - - 149 85").unwrap();
        auto_draw.try_play("h1g1").unwrap();
        assert_eq!(
            auto_draw.snapshot().status,
            GameStatus::Draw(DrawReason::SeventyFiveMoveRule)
        );
        assert!(auto_draw.snapshot().legal_moves.is_empty());
    }

    #[test]
    fn checkmate_takes_priority_over_seventy_five_move_rule() {
        let mut game = Game::from_fen("6k1/5ppp/8/8/8/8/8/R3K3 w - - 149 85").unwrap();
        game.try_play("a1a8").unwrap();
        assert_eq!(
            game.snapshot().status,
            GameStatus::Checkmate {
                winner: Color::White
            }
        );
    }

    #[test]
    fn rejected_move_does_not_pollute_repetition_history() {
        let mut game = Game::new();
        for uci in ["g1f3", "g8f6", "f3g1", "f6g8"] {
            game.try_play(uci).unwrap();
        }
        // Inject multiple illegal moves on the 2nd occurrence; must not count toward a 3rd.
        for bad in ["e2e5", "bad", "e7e5"] {
            assert!(game.try_play(bad).is_err());
        }
        assert!(game.snapshot().claimable_draws.is_empty());
        assert_eq!(
            game.claim_draw(DrawClaimReason::ThreefoldRepetition, None),
            Err(ClaimError::ConditionNotMet)
        );
    }

    #[test]
    fn strict_fen_rejects_lossy_and_variant_inputs() {
        for tail in [
            "R w - - 0 0",
            "R w - - 0 99999999999999",
            "R w - - 4294967296 1",
            "R w H - 0 1",
            "R w KK - 0 1",
            "R~ w - - 0 1",
            "R w - - 3+3 0",
        ] {
            let fen = format!("4k3/8/8/8/8/8/8/4K2{tail}");
            assert_eq!(
                Game::from_fen(&fen).err(),
                Some(FenError::InvalidFormat),
                "{fen}"
            );
        }
    }

    #[test]
    fn repetition_keys_use_actual_castling_and_en_passant_rights() {
        let knights = ["g1f3", "g8f6", "f3g1", "f6g8"];
        for (fen, cycle, expected) in [
            ("4k1n1/8/8/3p4/8/8/8/4K1N1 w - d6 0 2", knights, true),
            ("4k1n1/8/8/3pP3/8/8/8/4K1N1 w - d6 0 2", knights, false),
            ("k3r1n1/8/8/3pP3/8/8/8/4K1N1 w - d6 0 2", knights, true),
            (
                "4k1n1/8/8/8/8/8/8/4K2R w K - 0 2",
                ["h1h2", "g8f6", "h2h1", "f6g8"],
                false,
            ),
        ] {
            let mut game = Game::from_fen(fen).unwrap();
            for _ in 0..2 {
                for u in cycle {
                    game.try_play(u).unwrap();
                }
            }
            assert_eq!(
                game.snapshot()
                    .claimable_draws
                    .contains(&DrawClaimReason::ThreefoldRepetition),
                expected,
                "{fen}"
            );
        }
    }
}
