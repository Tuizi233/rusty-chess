# Rusty Chess with AI Opponent

**35-380 · Group 4 · Project 4**

## Research question and findings

Can a language model choose a legal chess move more reliably when the prompt includes every legal move? Does that also improve the move it chooses? We tested these questions in a Rust desktop game with a separate command-line benchmark.

On ten positions, adding the legal list produced **28 legal answers in 30 requests**, compared with **27 in 30** for FEN alone. Among accepted replies, the FEN-only prompt matched Stockfish's top choice more often. The list helped with one specific failure in this sample, but the experiment gives little evidence that it improved playing strength.

## Design decisions

A language model can produce plausible text for a move that is impossible on the board. We gave the model one job, proposing a move, and assigned all rule decisions to Rust. This lets a player finish a game when the model fails, and lets the experiment separate model performance from the reliability of the application.

| Component | What it owns | What crosses the boundary |
| --- | --- | --- |
| [chess-core](crates/chess-core/src/lib.rs) | Board, game result, history and draw claims | A snapshot, move validation and state transitions |
| [chess-ai](crates/chess-ai/src/lib.rs) | Local selection, prompt construction, HTTP and validation | FEN and legal moves in, a candidate, source, latency and fallback reason out |
| [chess-app](crates/chess-app/src/controller.rs) | A single game, user input, promotion and turn coordination | The desktop UI reads the snapshot and requests actions |
| [chess_bench](crates/chess-app/src/bin/chess_bench.rs) | Trial order, raw samples, replay and engine scoring | A recorded data set and separate reports for legality and quality |

The two libraries do not depend on the GUI or on each other. The controller calls both. The board uses vector pieces, so the game needs no external image directory. White can drag a piece or select its source and destination. The interface highlights legal destinations and asks for a promotion piece before applying the move.

### From a board to a model request

Forsyth–Edwards Notation (FEN) stores the placement of pieces, side to move, castling rights, en passant target, halfmove clock and fullmove number. After White plays `e2e4`, the position used for P01 is

```text
rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1
```

The side marker `b` gives Black the turn. The controller takes FEN and legal moves from the same snapshot. The model receives instructions to return exactly one lowercase UCI move without any explanation. In the FEN-only condition it receives the board string. In the second condition it also receives the complete legal list and an instruction to choose from that list. Both conditions use the same system message, temperature 0, disabled thinking and a 16-token output limit.

1. Trim surrounding whitespace. Reject extra text, invalid coordinates and promotion suffixes other than `q`, `r`, `b` or `n`.
2. Require an exact match in the original legal list. For example, `e7e5` passes on P01.
3. On timeout, service failure, missing credentials or rejected text, choose a local random legal move and record the cause. The model has no authority to alter the board.
4. Accept a worker response only for the active request. The game checks the move again before committing. Starting a new game discards the earlier reply, even if the new position has the same FEN.

### History and draw claims

FEN cannot reconstruct earlier positions. The game separately counts positions in a hash map keyed by piece placement, turn, castling rights and a legally available en passant capture. Move counters are excluded. A pinned pawn that cannot legally capture en passant therefore does not create a distinct repetition key.

Three occurrences or 100 halfmoves without a pawn move or capture allow a claim. Five occurrences or 150 halfmoves end play automatically. Checkmate takes priority. A player can also declare a move that would enable a claim. The core tests the move on a copy, so successful claims leave the actual pieces and history unchanged. Loading a new FEN begins a new history. Insufficient-material detection relies on shakmaty and does not cover every possible blocked dead position.

## Experiment

The [test suite](experiments/README.md) includes openings, a pin, castling, en passant, promotion, check evasion, mate in one and an exposed queen. Each of the ten positions received three trials for each of two prompts. Prompt order alternated. The run used `deepseek-flash`, an 8-second request timeout and Stockfish 19 at depth 15. The random baseline sampled one independent legal move for each position and trial.

| Prompt | Replies | Legal / requests | Legal / replies | Fallbacks | Median latency |
| --- | ---: | ---: | ---: | ---: | ---: |
| FEN only | 29/30 | 27/30 (90.0%) | 27/29 (93.1%) | 3 | 675 ms |
| FEN + legal moves | 28/30 | 28/30 (93.3%) | 28/28 (100%) | 2 | 721 ms |

The first legality measure includes transport failures. The second conditions on receiving a reply. The FEN-only run had one service error and two illegal suggestions. The list condition had two service errors. Neither prompt returned a malformed move in this run.

| Group | Best move matches | Average centipawn loss | Numeric score pairs |
| --- | ---: | ---: | ---: |
| FEN only | 18/27 (66.7%) | 93.2 | 24 |
| FEN + legal moves | 15/28 (53.6%) | 198.8 | 25 |
| Random legal move | 1/30 (3.3%) | 417.9 | 26 |

Only accepted model moves receive model scores. The engine searches the original position for its best move, then restricts the same root search to the candidate at the same depth. For numeric scores, loss is the greater of zero and the best score minus the candidate score, measured in centipawns. Smaller values indicate a closer evaluation. Mate scores count for exact matches and are excluded from the mean loss.

**A paired check.** The two prompts succeeded on different sets of requests. Restricting the comparison to the 25 position-and-trial pairs where both returned legal moves, FEN alone matched Stockfish 17 times and the list condition matched 15 times. This smaller gap is worth reporting alongside the full results.

**Two instructive positions.** On P10 the FEN-only prompt proposed `b1c3` twice, even though the knight was already on c3. The response passed the format check and failed the position check. On P09 both prompts found `a1a8` in all three trials. A single repeated mating pattern cannot establish general tactical strength.

The trials reuse ten hand-picked positions, and repeated answers at temperature zero may be correlated. Finite-depth engine choices are also imperfect. A larger study could sample unseen positions by phase and difficulty, randomize legal-list order, and compare full games at matched time budgets.

## Project management and verification

We organized work around the interfaces above. The repository history records an initial workspace and legal-move prototype on November 28, followed by rule extensions, AI integration, desktop UI, the benchmark and documentation on December 13. The release step packages the workspace with its lockfile, build instructions and a Windows executable. This division enabled testing of rules and worker lifetimes without opening a window.

The main integration risks were stale replies after a reset, confusing an illegal model reply with a network outage, and losing collected samples if an engine stopped responding. Request identifiers, distinct fallback reasons and a synchronized JSONL record after each sample address these risks. The engine client sets deadlines and permits offline replay.

The desktop app now accepts a masked session key and an optional model name. Both settings survive a board reset. Clearing an override restores the environment setting. The benchmark is a separate process and uses its own configuration. The experiment above reports the original 60 requests. The regular test run passed 51 tests, including a check of session settings across a reset, a FEN load and clearing the fields. Two opt-in tests cover loopback timeouts and an authenticated live request. The [build guide](BUILD.md) describes independent Windows verification.

## Evidence and references

- [Recorded benchmark report](experiments/live/run_1797095026391944200_17016/prompt_comparison.md), [request records](experiments/live/run_1797095026391944200_17016/prompt_comparison.csv) and [engine scores](experiments/live/run_1797095026391944200_17016/stockfish.csv)
- [FIDE Laws of Chess, Articles 5 and 9](https://handbook.fide.com/chapter/E012023) and [shakmaty 0.30.3](https://docs.rs/shakmaty/0.30.3/shakmaty/) for chess rules and position handling
- [DeepSeek Chat Completions](https://api-docs.deepseek.com/api/create-chat-completion/) and [Stockfish UCI commands](https://official-stockfish.github.io/docs/stockfish-wiki/UCI-&-Commands.html) for the external interfaces
- [Source repository](https://github.com/Tuizi233/rusty-chess) and [online Rustdoc](https://tuizi233.github.io/rusty-chess/chess_core/index.html)
