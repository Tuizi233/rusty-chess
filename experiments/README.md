# Rusty Chess · Stage 4 Experiments

Reproducible CLI benchmark (`chess_bench`) comparing **FEN-only** (`PromptStyle::FenOnly`) against **FEN + legal UCI move list** (`PromptStyle::FenAndLegalMoves`), with optional UCI Stockfish move-quality evaluation.

## Fixed Benchmark Suite (`P01`–`P10`)

| ID | Label | Purpose | FEN |
| --- | --- | --- | --- |
| `P01` | `opening_after_e4` | Standard opening reply | `rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1` |
| `P02` | `sicilian_early` | Early open position | `rnbqkbnr/pp1ppppp/8/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2` |
| `P03` | `italian_middlegame` | Tactical middlegame | `r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4` |
| `P04` | `castling_rights` | Castling notation (`e1g1` vs SAN `O-O`) | `r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1` |
| `P05` | `en_passant_tactic` | En passant availability (`e5d6`) | `rnbqkbnr/1pp1pppp/p7/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3` |
| `P06` | `promotion_endgame` | Promotion suffix (`a7a8q`) | `7k/P7/8/8/8/8/8/7K w - - 0 1` |
| `P07` | `pinned_rook_defense` | Absolute pin constraint | `4r2k/8/8/8/8/8/4R3/4K3 w - - 0 1` |
| `P08` | `in_check_evasion` | In-check constraint (only 3 legal moves) | `rnbqkbnr/pppp1p1p/6p1/4Q3/4P3/8/PPPP1PPP/RNB1KBNR b KQkq - 0 3` |
| `P09` | `mate_in_one` | Forced mate-in-one (`a1a8`) | `6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1` |
| `P10` | `hanging_queen_tactic` | Immediate tactical capture (`c3d5`) | `rnb1kbnr/ppp1pppp/8/3q4/8/2N5/PPPP1PPP/R1BQKBNR w KQkq - 0 4` |

## Run from the repository root

The default mode is now **mock**. Mock samples and baseline moves are deterministic fixtures. Use them only to test the pipeline. If `STOCKFISH_PATH` is set, the CLI also starts that engine. An explicit `--stockfish` overrides the environment.

```powershell
cargo run --locked -p chess-app --bin chess_bench -- --mode mock --trials 3
```

For a live run, configure `DEEPSEEK_API_KEY` in the environment first. The following command sends 60 requests across 10 positions, two prompts and three trials. Prompt order alternates. A missing key stops the run before collection. If every request fails to produce a response, the CLI saves diagnostics and exits with an error.

```powershell
cargo run --locked -p chess-app --bin chess_bench -- --mode live --trials 3
```

To include engine scoring immediately, append `--stockfish "C:\path\to\stockfish.exe" --depth 15`. The CLI checks the UCI handshake before collecting samples. Each handshake, readiness check and search has a separate deadline, configurable with `--engine-timeout-ms 30000`.

## Recover and rescore without calling DeepSeek

Replace the example path with the original run's file. Replay reads the mode, model and trial count from that file. It requires no API key. Omit `--mode` and `--trials` when replaying.

```powershell
cargo run --locked -p chess-app --bin chess_bench -- --replay "experiments/live/run_EXAMPLE/samples.jsonl" --stockfish "C:\path\to\stockfish.exe" --depth 15
```

Each invocation creates its own directory under `experiments/<mode>/run_*`. Use `--out-dir <root>` to change the parent directory. Keep the original run directory for future replays.

| File | Contents |
| --- | --- |
| `samples.jsonl` | Collection only. The header records the run settings. Each completed sample is synced to disk before the next request. Replay accepts complete records from an interrupted run and skips a truncated final line. It never requests missing samples. |
| `prompt_comparison.csv` | All recorded attempts, original responses, fallback reasons, final moves and paired baseline moves. |
| `prompt_comparison.md` | Prompt statistics, P09 mate success, individual samples and any completed engine analysis. |
| `stockfish.csv` | One row per accepted model move plus one independent local baseline per position and trial. Incomplete analysis retains the name `stockfish.partial.csv`. |

## Interpreting results

First-try legality uses every request as the denominator. Conditional legality uses responses with a parsed message, including empty or malformed move text. Response coverage and fallback categories help separate outages from chess errors. Average and median latency include failures.

The engine searches the root once for its best move. It evaluates other moves from the same root at the same depth with `searchmoves`. Repeated candidates reuse their score. Only accepted replies count toward each prompt's chess quality. The random baseline is sampled once per position and trial and reused across prompts. Match rates include mate positions. Average centipawn loss (ACPL) uses only pairs of numeric centipawn scores and clips negative losses to zero. Report sample counts alongside the means. This small fixed suite measures performance on the listed positions.
