//! Core chess types and rules.

use shakmaty::{CastlingMode, Chess, EnPassantMode, Position, fen::Fen, uci::UciMove};
pub use shakmaty::{Color, Role};

#[derive(Default)]
pub struct Game {
    position: Chess,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PieceView {
    pub square: String,
    pub color: Color,
    pub role: Role,
}

#[derive(Debug, PartialEq, Eq)]
pub struct PositionView {
    pub pieces: Vec<PieceView>,
    pub turn: Color,
    pub fen: String,
    pub legal_moves: Vec<String>,
    pub in_check: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum MoveError {
    InvalidFormat,
    IllegalMove,
    GameOver,
}

impl Game {
    pub fn new() -> Self {
        Self::default()
    }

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
        let legal_moves = if position.is_game_over() {
            Vec::new()
        } else {
            position
                .legal_moves()
                .into_iter()
                .map(|m| UciMove::from_move(m, CastlingMode::Standard).to_string())
                .collect()
        };
        PositionView {
            pieces,
            turn: position.turn(),
            fen: Fen::from_position(position, EnPassantMode::Always).to_string(),
            legal_moves,
            in_check: position.is_check(),
        }
    }

    pub fn try_play(&mut self, uci: &str) -> Result<(), MoveError> {
        if self.position.is_game_over() {
            return Err(MoveError::GameOver);
        }
        let parsed: UciMove = uci.parse().map_err(|_| MoveError::InvalidFormat)?;
        match parsed {
            UciMove::Normal {
                promotion: None | Some(Role::Queen | Role::Rook | Role::Bishop | Role::Knight),
                ..
            } if parsed.to_string() == uci => {}
            _ => return Err(MoveError::InvalidFormat),
        }
        let legal = parsed
            .to_move(&self.position)
            .map_err(|_| MoveError::IllegalMove)?;
        // Only accept the standard UCI spelling of castling (e.g. e1g1).
        if UciMove::from_move(legal, CastlingMode::Standard) != parsed {
            return Err(MoveError::IllegalMove);
        }
        self.position.play_unchecked(legal);
        Ok(())
    }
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
}
