# Rusty Chess

**35-380 · Group 4 · Project 4**

See [Windows build and run instructions](BUILD.md) and the [project report](REPORT.md).

A Rust 2024 desktop chess application and reproducible LLM benchmark exploring how large language models (DeepSeek) interact with deterministic chess rules (`shakmaty`) via **FEN** snapshots and **UCI** move validation.

## Workspace Architecture

```mermaid
flowchart LR
    UI["chess-app (eframe / egui GUI + GameController)"] --> Core["chess-core (shakmaty rules, FEN, draw claims)"]
    UI --> AI["chess-ai (Local & DeepSeek UCI opponent)"]
    Bench["chess_bench CLI (P01-P10 + Stockfish)"] --> Core
    Bench --> AI
```

| Crate / Binary | Responsibility |
| --- | --- |
| [`chess-core`](crates/chess-core/src/lib.rs) | Pure rule engine wrapping `shakmaty`: strict six-field FEN validation, move execution, repetition tracking, draw claims (including intended-move claims), and FIDE automatic termination. |
| [`chess-ai`](crates/chess-ai/src/lib.rs) | Unified `choose_move` entry point supporting `AiMode::Local` and `AiMode::DeepSeek` with strict UCI validation and automatic fallback to `AiSource::LocalFallback`. |
| [`chess-app`](crates/chess-app/src/main.rs) | Vector-rendered `eframe`/`egui` chessboard, drag-and-drop and click-to-move interaction, `GameController` turn coordinator, promotion overlay, intended-move draw dialog, and demo presets. |
| [`chess_bench`](crates/chess-app/src/bin/chess_bench.rs) | Reproducible CLI benchmark comparing `PromptStyle::FenOnly` vs. `PromptStyle::FenAndLegalMoves` across 10 fixed positions (`P01`–`P10`) with optional UCI Stockfish move-quality scoring. |

## Key Features

### `chess-core`: Rules & FEN Integrity
- **Lossless Six-Field Standard FEN**: `Game::from_fen` enforces exact six-field standard FEN syntax, rejecting non-standard variants, overflowed counters, duplicate castling flags, and fullmove numbers below 1.
- **Supported rules**: Castling (including blocking castling through check), en passant capture and expiration, all four pawn promotions (`q`/`r`/`b`/`n`), checkmate, stalemate, and insufficient material.
- **FIDE Draw Handling**:
  - Voluntary claims for **Threefold Repetition** and the **50-Move Rule**—both on the current position and **before playing an intended move** (`Claim by Intended Move…`) without executing that move or altering board history.
  - Automatic termination for **Fivefold Repetition** and the **75-Move Rule**, with checkmate taking priority over draw rules.

### `chess-ai`: LLM Opponent & Safety Gate
- **Local & Online Modes**: `AiMode::Local` selects uniformly/randomly from `legal_moves`; `AiMode::DeepSeek` queries DeepSeek Chat Completions with `thinking` disabled (`{ "type": "disabled" }`) and `temperature = 0.0`.
- **Strict Output Validation**: Replies must trim to a valid 4- or 5-character lowercase UCI move present in the snapshot's `legal_moves`.
- **Automatic Fallback (`AiSource::LocalFallback`)**: Missing API key (`MissingApiKey`), header/body timeouts (`Timeout`), HTTP errors (`ServiceError`), malformed text (`InvalidFormat`), and illegal suggestions (`IllegalCandidate`) cleanly fall back to a legal local move and preserve the `FallbackReason`.
- **Credential Hygiene**: `DeepSeekConfig`'s `Debug` implementation redacts API keys and omits endpoint URLs.

### `chess-app`: Desktop GUI & Turn Coordinator
- **Pure Vector Rendering**: Procedural chess pieces drawn via `egui::Painter` with no external image or font dependencies.
- **Responsive Async Turns**: Background worker thread for AI requests with generation tracking (`request_generation`) so resetting or loading a FEN mid-turn discards stale AI responses.
- **Demo & Inspection Controls**: Built-in presets (`Standard Opening`, `Castling (e1g1)`, `En Passant (e5d6)`, `Promotion (a7a8)`, `Stalemate`, `50-Move Claim`), custom FEN input, masked in-memory **API key** and optional **Model** inputs under **DeepSeek API** (never persisted to disk), `Simulate timeout (demo)` for loopback demonstrations, and one-shot `Retry Local Move` without changing the selected opponent mode.

## Quick Start & Verification

### Run the Desktop App

```powershell
cargo run --locked -p chess-app
```

Start in **Local AI** for offline play. For live moves, choose **DeepSeek API** in the desktop sidebar and enter a key before moving. The masked key and optional model override environment settings until cleared or the app closes. **New Game** preserves both. **Clear key** restores any environment key. See the [desktop instructions](BUILD.md#optional-online-opponent) for online and simulated turns. The live benchmark CLI requires its own environment key.

Optional environment variables for `chess-ai`:
- `DEEPSEEK_API_KEY`: API token for DeepSeek Chat Completions.
- `DEEPSEEK_MODEL`: Override model name (default: `deepseek-flash`).
- `DEEPSEEK_TIMEOUT_MS`: Override end-to-end request timeout in milliseconds (default: `8000`).
- `DEEPSEEK_API_URL`: Override chat completions endpoint URL.

### Build, Lint, Test, and Docs

```powershell
cargo fmt --all -- --check
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked --workspace
cargo doc --locked --workspace --no-deps
```

## Stage 4 Benchmark (`chess_bench`)

`chess_bench` evaluates whether providing the legal UCI move list alongside the FEN (`PromptStyle::FenAndLegalMoves`) improves first-try legality and move quality over `PromptStyle::FenOnly` on 10 curated positions (`P01`–`P10`), and optionally scores accepted moves against a UCI Stockfish engine (match rate and average centipawn loss, ACPL).

```powershell
# Deterministic offline pipeline check (default mode is mock)
cargo run --locked -p chess-app --bin chess_bench -- --mode mock --trials 3

# Live DeepSeek collection + Stockfish depth-15 evaluation
cargo run --locked -p chess-app --bin chess_bench -- --mode live --trials 3 --stockfish "C:\path\to\stockfish.exe" --depth 15

# Rescore an existing samples.jsonl offline without re-calling DeepSeek
cargo run --locked -p chess-app --bin chess_bench -- --replay "experiments/live/run_EXAMPLE/samples.jsonl" --stockfish "C:\path\to\stockfish.exe" --depth 15
```

See [experiments/README.md](experiments/README.md) for suite details and output schemas (`samples.jsonl`, `prompt_comparison.csv`, `prompt_comparison.md`, and `stockfish.csv`).

### Live Results (`deepseek-flash` vs. `Stockfish 19`, Depth 15)

Recorded across 60 live requests (`P01`–`P10`, 3 trials per prompt, 8000 ms timeout) in [experiments/live/run_1797095026391944200_17016/prompt_comparison.md](experiments/live/run_1797095026391944200_17016/prompt_comparison.md):

| Group | First-Try Legal | Conditional Legality | Fallbacks | Median Latency | Best Matches | ACPL (CP Samples) |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| `FenOnly` | 27/30 (90.0%) | 27/29 (93.1%) | 3 (1 service, 2 illegal `b1c3`) | 675.0 ms (mean 864.2 ms) | 18/27 (66.7%) | 93.2 (24) |
| `FenAndLegalMoves` | 28/30 (93.3%) | 28/28 (100.0%) | 2 (2 service, 0 invalid/illegal) | 721.0 ms (mean 1013.2 ms) | 15/28 (53.6%) | 198.8 (25) |
| `RandomLocal` | — | — | — | — | 1/30 (3.3%) | 417.9 (26) |

Both prompts found the mate on P09 (`a1a8`) in 3/3 trials. With the legal move list, all 28 model replies were legal and two requests failed. FEN alone produced two illegal moves but agreed with Stockfish more often among accepted replies. These results describe this ten-position sample.

## Documentation & Specifications

- **Project Site & Rustdoc (GitHub Pages)**: <https://tuizi233.github.io/rusty-chess/>
  - [`chess_core`](https://tuizi233.github.io/rusty-chess/chess_core/index.html)
  - [`chess_ai`](https://tuizi233.github.io/rusty-chess/chess_ai/index.html)
  - [`chess_app`](https://tuizi233.github.io/rusty-chess/chess_app/index.html)
  - [`chess_bench`](https://tuizi233.github.io/rusty-chess/chess_bench/index.html)
- **Architecture & Acceptance Spec**: [ARCHITECTURE.md](https://github.com/Tuizi233/rusty-chess/blob/main/ARCHITECTURE.md)
