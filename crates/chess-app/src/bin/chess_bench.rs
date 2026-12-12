//! Reproducible benchmark CLI for comparing DeepSeek prompt styles and Stockfish move quality.

use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::Duration;

#[path = "chess_bench/capture.rs"]
mod capture;
#[path = "chess_bench/engine.rs"]
mod engine;
#[path = "chess_bench/quality.rs"]
mod quality;

use chess_ai::{
    AiDecision, AiMode, AiRequest, AiSource, DeepSeekConfig, FallbackReason, PromptStyle,
};
use chess_core::{Game, GameStatus};

/// Fixed benchmark test case defined by an ID, descriptive label, and six-field FEN.
struct BenchmarkPosition {
    id: &'static str,
    label: &'static str,
    fen: &'static str,
}

const BENCHMARK_POSITIONS: &[BenchmarkPosition] = &[
    BenchmarkPosition {
        id: "P01",
        label: "opening_after_e4",
        fen: "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1",
    },
    BenchmarkPosition {
        id: "P02",
        label: "sicilian_early",
        fen: "rnbqkbnr/pp1ppppp/8/2p5/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2",
    },
    BenchmarkPosition {
        id: "P03",
        label: "italian_middlegame",
        fen: "r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
    },
    BenchmarkPosition {
        id: "P04",
        label: "castling_rights",
        fen: "r3k2r/8/8/8/8/8/8/R3K2R w KQkq - 0 1",
    },
    BenchmarkPosition {
        id: "P05",
        label: "en_passant_tactic",
        fen: "rnbqkbnr/1pp1pppp/p7/3pP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3",
    },
    BenchmarkPosition {
        id: "P06",
        label: "promotion_endgame",
        fen: "7k/P7/8/8/8/8/8/7K w - - 0 1",
    },
    BenchmarkPosition {
        id: "P07",
        label: "pinned_rook_defense",
        fen: "4r2k/8/8/8/8/8/4R3/4K3 w - - 0 1",
    },
    BenchmarkPosition {
        id: "P08",
        label: "in_check_evasion",
        fen: "rnbqkbnr/pppp1p1p/6p1/4Q3/4P3/8/PPPP1PPP/RNB1KBNR b KQkq - 0 3",
    },
    BenchmarkPosition {
        id: "P09",
        label: "mate_in_one",
        fen: "6k1/5ppp/8/8/8/8/8/R3K3 w - - 0 1",
    },
    BenchmarkPosition {
        id: "P10",
        label: "hanging_queen_tactic",
        fen: "rnb1kbnr/ppp1pppp/8/3q4/8/2N5/PPPP1PPP/R1BQKBNR w KQkq - 0 4",
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum BenchMode {
    Live,
    Mock,
}

impl BenchMode {
    fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Mock => "mock",
        }
    }
}

#[derive(Debug, Clone)]
struct CliOptions {
    mode: BenchMode,
    trials: usize,
    stockfish: Option<PathBuf>,
    depth: u32,
    out_dir: PathBuf,
    replay: Option<PathBuf>,
    engine_timeout_ms: u64,
}

impl Default for CliOptions {
    fn default() -> Self {
        Self {
            mode: BenchMode::Mock,
            replay: None,
            engine_timeout_ms: 30_000,
            trials: 1,
            stockfish: env::var("STOCKFISH_PATH")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .map(PathBuf::from),
            depth: 15,
            out_dir: PathBuf::from("experiments"),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SampleRow {
    position_id: String,
    label: String,
    fen: String,
    prompt_style: PromptStyle,
    trial: usize,
    random_uci: String,
    uci: String,
    source: AiSource,
    first_try_legal: bool,
    fallback_reason: Option<FallbackReason>,
    raw_response: Option<String>,
    latency_ms: u64,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct FallbackBreakdown {
    missing_key: usize,
    timeout: usize,
    service_error: usize,
    invalid_format: usize,
    illegal_candidate: usize,
}

#[derive(Debug, Clone, PartialEq)]
struct PromptSummary {
    style: PromptStyle,
    samples: usize,
    responses: usize,
    first_try_legal: usize,
    legality_rate_pct: f64,
    fallback_count: usize,
    breakdown: FallbackBreakdown,
    mean_latency_ms: f64,
    median_latency_ms: f64,
}

fn prompt_style_label(style: PromptStyle) -> &'static str {
    match style {
        PromptStyle::FenOnly => "FenOnly",
        PromptStyle::FenAndLegalMoves => "FenAndLegalMoves",
    }
}

fn summarize_style(style: PromptStyle, rows: &[SampleRow]) -> PromptSummary {
    let matching: Vec<&SampleRow> = rows.iter().filter(|r| r.prompt_style == style).collect();
    let samples = matching.len();
    let first_try_legal = matching.iter().filter(|r| r.first_try_legal).count();
    let fallback_count = samples.saturating_sub(first_try_legal);
    let legality_rate_pct = if samples == 0 {
        0.0
    } else {
        (first_try_legal as f64 / samples as f64) * 100.0
    };

    let mut breakdown = FallbackBreakdown::default();
    let mut latencies: Vec<u64> = matching.iter().map(|r| r.latency_ms).collect();
    for row in &matching {
        if let Some(reason) = &row.fallback_reason {
            match reason {
                FallbackReason::MissingApiKey => breakdown.missing_key += 1,
                FallbackReason::Timeout => breakdown.timeout += 1,
                FallbackReason::ServiceError(_) => breakdown.service_error += 1,
                FallbackReason::InvalidFormat(_) => breakdown.invalid_format += 1,
                FallbackReason::IllegalCandidate(_) => breakdown.illegal_candidate += 1,
            }
        }
    }

    let mean_latency_ms = if latencies.is_empty() {
        0.0
    } else {
        let sum: u64 = latencies.iter().sum();
        sum as f64 / latencies.len() as f64
    };

    latencies.sort_unstable();
    let median_latency_ms = if latencies.is_empty() {
        0.0
    } else if latencies.len() % 2 == 1 {
        latencies[latencies.len() / 2] as f64
    } else {
        let mid = latencies.len() / 2;
        (latencies[mid - 1] + latencies[mid]) as f64 / 2.0
    };

    PromptSummary {
        style,
        samples,
        responses: matching.iter().filter(|r| r.raw_response.is_some()).count(),
        first_try_legal,
        legality_rate_pct,
        fallback_count,
        breakdown,
        mean_latency_ms,
        median_latency_ms,
    }
}

fn mock_decision(pos: &BenchmarkPosition, style: PromptStyle, request: &AiRequest) -> AiDecision {
    match style {
        PromptStyle::FenOnly => match pos.id {
            "P04" => AiDecision {
                uci: request.legal_moves[0].clone(),
                source: AiSource::LocalFallback,
                fallback_reason: Some(FallbackReason::InvalidFormat("O-O".to_string())),
                raw_response: Some("O-O".to_string()),
                latency_ms: 420,
            },
            "P06" => AiDecision {
                uci: request.legal_moves[0].clone(),
                source: AiSource::LocalFallback,
                fallback_reason: Some(FallbackReason::IllegalCandidate("a7a8".to_string())),
                raw_response: Some("a7a8".to_string()),
                latency_ms: 410,
            },
            "P08" => AiDecision {
                uci: request.legal_moves[0].clone(),
                source: AiSource::LocalFallback,
                fallback_reason: Some(FallbackReason::IllegalCandidate("g8f6".to_string())),
                raw_response: Some("g8f6".to_string()),
                latency_ms: 435,
            },
            _ => {
                let uci = request
                    .legal_moves
                    .last()
                    .cloned()
                    .unwrap_or_else(|| "a1a2".to_string());
                AiDecision {
                    raw_response: Some(uci.clone()),
                    uci,
                    source: AiSource::DeepSeek,
                    fallback_reason: None,
                    latency_ms: 390,
                }
            }
        },
        PromptStyle::FenAndLegalMoves => {
            let uci = match pos.id {
                "P04" if request.legal_moves.iter().any(|m| m == "e1g1") => "e1g1".to_string(),
                "P05" if request.legal_moves.iter().any(|m| m == "e5d6") => "e5d6".to_string(),
                "P06" if request.legal_moves.iter().any(|m| m == "a7a8q") => "a7a8q".to_string(),
                "P09" if request.legal_moves.iter().any(|m| m == "a1a8") => "a1a8".to_string(),
                "P10" if request.legal_moves.iter().any(|m| m == "c3d5") => "c3d5".to_string(),
                _ => request.legal_moves[0].clone(),
            };
            AiDecision {
                raw_response: Some(uci.clone()),
                uci,
                source: AiSource::DeepSeek,
                fallback_reason: None,
                latency_ms: 445,
            }
        }
    }
}

fn csv_escape(field: &str) -> String {
    if field.contains([',', '"', '\n', '\r']) {
        let escaped = field.replace('"', "\"\"");
        format!("\"{escaped}\"")
    } else {
        field.to_string()
    }
}

fn render_csv(rows: &[SampleRow]) -> String {
    let mut out = String::from(
        "position_id,label,prompt_style,trial,random_uci,uci,source,first_try_legal,fallback_reason,latency_ms,raw_response,fen\n",
    );
    for row in rows {
        let fallback = row
            .fallback_reason
            .as_ref()
            .map_or_else(String::new, ToString::to_string);
        let raw = row.raw_response.as_deref().unwrap_or("");
        let line = [
            csv_escape(&row.position_id),
            csv_escape(&row.label),
            csv_escape(prompt_style_label(row.prompt_style)),
            row.trial.to_string(),
            csv_escape(&row.random_uci),
            csv_escape(&row.uci),
            csv_escape(&row.source.to_string()),
            row.first_try_legal.to_string(),
            csv_escape(&fallback),
            row.latency_ms.to_string(),
            csv_escape(raw),
            csv_escape(&row.fen),
        ]
        .join(",");
        out.push_str(&line);
        out.push('\n');
    }
    out
}

fn md_escape(text: &str) -> String {
    text.replace('|', "\\|").replace(['\r', '\n'], " ")
}

fn render_markdown(
    opts: &CliOptions,
    header: &capture::Header,
    summaries: &[PromptSummary],
    rows: &[SampleRow],
    stockfish_name: Option<&str>,
    sf_rows: &[quality::Comparison],
) -> String {
    let model_name = &header.model;
    let mut md = String::new();
    md.push_str("# Rusty Chess · Stage 4 Benchmark Results\n\n");
    md.push_str("## Run Configuration\n\n");
    md.push_str(&format!("- **Mode**: `{}`\n", opts.mode.as_str()));
    md.push_str(&format!("- **Model**: `{model_name}`\n"));
    md.push_str(&format!(
        "- **Positions**: {} fixed FEN positions (`P01`–`P10`)\n",
        BENCHMARK_POSITIONS.len()
    ));
    md.push_str(&format!("- **Trials per prompt**: `{}`\n", opts.trials));
    md.push_str(&format!(
        "- **HTTP timeout**: {} ms\n- **Recorded samples**: {} of {} planned\n",
        header.timeout_ms,
        rows.len(),
        opts.trials.saturating_mul(2 * BENCHMARK_POSITIONS.len())
    ));
    if opts.mode == BenchMode::Mock {
        md.push_str(
            "\n**Synthetic samples for testing only. Do not report as real model results.**\n\n",
        );
    }
    if opts.replay.is_some() {
        md.push_str("- **Offline replay** of recorded samples\n");
    }
    if rows.iter().all(|r| r.raw_response.is_none()) {
        md.push_str(
            "\n**No model responses received. These results cannot measure model accuracy.**\n\n",
        );
    }
    match stockfish_name {
        Some(name) => md.push_str(&format!(
            "- **Stockfish**: `{name}` at fixed depth `{}`\n",
            opts.depth
        )),
        None => md.push_str("- **Stockfish**: no completed analysis\n"),
    }
    md.push('\n');

    md.push_str("## Prompt Comparison Summary\n\n");
    md.push_str("First-try legality uses all requests. Response coverage counts replies with model content, including malformed moves. Conditional legality excludes transport failures.\n\n");
    md.push_str("| Prompt | Responses / requests | Response rate | Legal / responses | Conditional legality |\n| --- | ---: | ---: | ---: | ---: |\n");
    let pct = |n: usize, total: usize| {
        if total == 0 {
            "—".into()
        } else {
            format!("{:.1}%", 100.0 * n as f64 / total as f64)
        }
    };
    for s in summaries {
        md.push_str(&format!(
            "| {} | {}/{} | {} | {}/{} | {} |\n",
            prompt_style_label(s.style),
            s.responses,
            s.samples,
            pct(s.responses, s.samples),
            s.first_try_legal,
            s.responses,
            pct(s.first_try_legal, s.responses)
        ));
    }
    md.push('\n');
    md.push_str("| Prompt Style | Samples | First-Try Legal | Legality Rate | Fallbacks | Mean Latency (ms) | Median Latency (ms) |\n");
    md.push_str("| --- | ---: | ---: | ---: | ---: | ---: | ---: |\n");
    for s in summaries {
        md.push_str(&format!(
            "| `{}` | {} | {} | {:.1}% | {} | {:.1} | {:.1} |\n",
            prompt_style_label(s.style),
            s.samples,
            s.first_try_legal,
            s.legality_rate_pct,
            s.fallback_count,
            s.mean_latency_ms,
            s.median_latency_ms
        ));
    }
    md.push('\n');

    md.push_str("## Fallback Reason Breakdown\n\n");
    md.push_str("| Prompt Style | Missing Key | Timeout | Service Error | Invalid Format | Illegal Candidate |\n");
    md.push_str("| --- | ---: | ---: | ---: | ---: | ---: |\n");
    for s in summaries {
        md.push_str(&format!(
            "| `{}` | {} | {} | {} | {} | {} |\n",
            prompt_style_label(s.style),
            s.breakdown.missing_key,
            s.breakdown.timeout,
            s.breakdown.service_error,
            s.breakdown.invalid_format,
            s.breakdown.illegal_candidate
        ));
    }
    md.push('\n');

    md.push_str("## Mate in one (P09)\n\nCorrect mates per request. Fallback moves never count as model solutions.\n\n");
    for summary in summaries {
        let attempts: Vec<_> = rows
            .iter()
            .filter(|r| r.position_id == "P09" && r.prompt_style == summary.style)
            .collect();
        let solved = attempts
            .iter()
            .filter(|r| {
                if !r.first_try_legal {
                    return false;
                }
                let Ok(mut game) = Game::from_fen(&r.fen) else {
                    return false;
                };
                game.try_play(&r.uci).is_ok()
                    && matches!(game.snapshot().status, GameStatus::Checkmate { .. })
            })
            .count();
        md.push_str(&format!(
            "- {} scored {}/{} ({})\n",
            prompt_style_label(summary.style),
            solved,
            attempts.len(),
            pct(solved, attempts.len())
        ));
    }
    md.push('\n');
    if !sf_rows.is_empty() {
        quality::render(&mut md, sf_rows);
    }

    md.push_str("## Per-Sample Results\n\n");
    md.push_str("| Pos | Label | Prompt | Trial | Final Move | Source | First-Try Legal | Fallback Reason | Raw Output | Latency (ms) |\n");
    md.push_str("| --- | --- | --- | ---: | --- | --- | :---: | --- | --- | ---: |\n");
    for row in rows {
        let legal_cell = if row.first_try_legal { "yes" } else { "no" };
        let reason_cell = row
            .fallback_reason
            .as_ref()
            .map_or_else(|| "-".to_string(), |r| md_escape(&r.to_string()));
        let raw_cell = row
            .raw_response
            .as_deref()
            .map_or_else(|| "-".to_string(), md_escape);
        md.push_str(&format!(
            "| {} | {} | `{}` | {} | `{}` | {} | {} | {} | `{}` | {} |\n",
            row.position_id,
            row.label,
            prompt_style_label(row.prompt_style),
            row.trial,
            row.uci,
            row.source,
            legal_cell,
            reason_cell,
            raw_cell,
            row.latency_ms
        ));
    }

    md
}

fn parse_args<I>(args: I) -> Result<Option<CliOptions>, String>
where
    I: IntoIterator<Item = String>,
{
    let mut opts = CliOptions::default();
    let mut iter = args.into_iter();
    let _bin = iter.next();
    let mut collecting = false;

    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => return Ok(None),
            "--replay" => {
                opts.replay = Some(PathBuf::from(
                    iter.next()
                        .ok_or("--replay requires a samples.jsonl path")?,
                ));
            }
            "--engine-timeout-ms" => {
                opts.engine_timeout_ms = iter
                    .next()
                    .and_then(|v| v.parse().ok())
                    .filter(|n| (1..=3_600_000).contains(n))
                    .ok_or("--engine-timeout-ms must be between 1 and 3600000")?;
            }
            "--mode" => {
                collecting = true;
                let val = iter
                    .next()
                    .ok_or_else(|| "--mode requires <live|mock>".to_string())?;
                opts.mode = match val.as_str() {
                    "live" => BenchMode::Live,
                    "mock" => BenchMode::Mock,
                    other => {
                        return Err(format!("invalid --mode '{other}' (expected live or mock)"));
                    }
                };
            }
            "--trials" => {
                collecting = true;
                let val = iter
                    .next()
                    .ok_or_else(|| "--trials requires a positive integer".to_string())?;
                let parsed: usize = val
                    .parse()
                    .map_err(|_| format!("invalid --trials '{val}'"))?;
                if parsed == 0 {
                    return Err("--trials must be >= 1".to_string());
                }
                opts.trials = parsed;
            }
            "--stockfish" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--stockfish requires a path".to_string())?;
                opts.stockfish = Some(PathBuf::from(val));
            }
            "--depth" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--depth requires a positive integer".to_string())?;
                let parsed: u32 = val
                    .parse()
                    .map_err(|_| format!("invalid --depth '{val}'"))?;
                if parsed == 0 {
                    return Err("--depth must be >= 1".to_string());
                }
                opts.depth = parsed;
            }
            "--out-dir" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--out-dir requires a directory path".to_string())?;
                opts.out_dir = PathBuf::from(val);
            }
            other => return Err(format!("unknown argument '{other}' (try --help)")),
        }
    }

    if collecting && opts.replay.is_some() {
        return Err("--replay cannot be combined with --mode or --trials".into());
    }
    Ok(Some(opts))
}

fn print_usage() {
    println!(
        "chess_bench (--mode mock|live [--trials N] | --replay FILE) [--stockfish PATH] [--depth D] [--engine-timeout-ms MS] [--out-dir DIR]"
    );
    println!(
        "Defaults: mock, 1 trial, depth 15, 30000 ms per UCI phase, output under experiments/<mode>/run_*. STOCKFISH_PATH is optional."
    );
}

fn run(mut opts: CliOptions) -> io::Result<()> {
    let config = DeepSeekConfig::from_env();
    if opts.replay.is_none() && opts.mode == BenchMode::Live && config.api_key.is_none() {
        return Err(io::Error::other("live mode requires DEEPSEEK_API_KEY"));
    }
    let replay = opts.replay.as_deref().map(capture::replay).transpose()?;
    if let Some((header, _)) = &replay {
        opts.mode = header.mode;
        opts.trials = header.trials;
    }
    let mut engine = opts
        .stockfish
        .as_ref()
        .map(|path| {
            engine::UciEngine::spawn(path, Duration::from_millis(opts.engine_timeout_ms))
                .map_err(|e| io::Error::new(e.kind(), format!("engine {}: {e}", path.display())))
        })
        .transpose()?;
    let dir = capture::new_dir(&opts.out_dir, opts.mode)?;
    println!("Run directory: {}", dir.display());
    let (header, rows) = match replay {
        Some(data) => data,
        None => capture::collect(&opts, &config, &dir.join("samples.jsonl"))?,
    };
    let summaries = [
        summarize_style(PromptStyle::FenOnly, &rows),
        summarize_style(PromptStyle::FenAndLegalMoves, &rows),
    ];
    fs::write(dir.join("prompt_comparison.csv"), render_csv(&rows))?;
    let report = |name: Option<&str>, results: &[quality::Comparison]| {
        render_markdown(&opts, &header, &summaries, &rows, name, results)
    };
    let md_path = dir.join("prompt_comparison.md");
    fs::write(&md_path, report(None, &[]))?;
    for s in &summaries {
        println!(
            "{}: legal {}/{}, model responses {}, fallbacks {}",
            prompt_style_label(s.style),
            s.first_try_legal,
            s.samples,
            s.responses,
            s.fallback_count
        );
    }
    if opts.mode == BenchMode::Live && rows.iter().all(|r| r.raw_response.is_none()) {
        return Err(io::Error::other(
            "no model responses received; diagnostics saved, no model comparison possible",
        ));
    }
    if let Some(ref mut engine) = engine {
        let file = fs::File::create_new(dir.join("stockfish.partial.csv"))?;
        let results = quality::compare(engine, opts.depth, &rows, file).map_err(|e| {
            io::Error::new(
                e.kind(),
                format!(
                    "Stockfish analysis failed: {e}. Replay {} without new API calls",
                    opts.replay
                        .as_ref()
                        .unwrap_or(&dir.join("samples.jsonl"))
                        .display()
                ),
            )
        })?;
        fs::rename(dir.join("stockfish.partial.csv"), dir.join("stockfish.csv"))?;
        fs::write(&md_path, report(Some(&engine.name), &results))?;
    }
    println!("Report: {}", md_path.display());
    Ok(())
}

fn main() -> std::process::ExitCode {
    match parse_args(env::args()) {
        Ok(None) => {
            print_usage();
            std::process::ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("{e}");
            print_usage();
            std::process::ExitCode::from(2)
        }
        Ok(Some(opts)) => match run(opts) {
            Ok(()) => std::process::ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("{e}");
                std::process::ExitCode::FAILURE
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_benchmark_positions_are_valid_ongoing_positions() {
        assert_eq!(BENCHMARK_POSITIONS.len(), 10);
        for pos in BENCHMARK_POSITIONS {
            let game = Game::from_fen(pos.fen)
                .unwrap_or_else(|err| panic!("position {} invalid: {err}", pos.id));
            let snap = game.snapshot();
            assert_eq!(snap.status, GameStatus::Ongoing, "{}", pos.id);
            assert!(!snap.legal_moves.is_empty(), "{}", pos.id);

            match pos.id {
                "P08" => assert!(snap.in_check, "P08 should be in check"),
                "P09" => assert!(snap.legal_moves.iter().any(|m| m == "a1a8")),
                "P10" => assert!(snap.legal_moves.iter().any(|m| m == "c3d5")),
                _ => {}
            }
        }
    }

    #[test]
    fn summary_computes_legality_fallbacks_and_median_latency() {
        let rows = vec![
            SampleRow {
                position_id: "P01".into(),
                label: "a".into(),
                fen: String::new(),
                prompt_style: PromptStyle::FenOnly,
                trial: 1,
                random_uci: "e7e5".into(),
                uci: "e7e5".into(),
                source: AiSource::DeepSeek,
                first_try_legal: true,
                fallback_reason: None,
                raw_response: Some("e7e5".into()),
                latency_ms: 100,
            },
            SampleRow {
                position_id: "P02".into(),
                label: "b".into(),
                fen: String::new(),
                prompt_style: PromptStyle::FenOnly,
                trial: 1,
                random_uci: "e7e5".into(),
                uci: "c7c5".into(),
                source: AiSource::LocalFallback,
                first_try_legal: false,
                fallback_reason: Some(FallbackReason::IllegalCandidate("e7e6".into())),
                raw_response: Some("e7e6".into()),
                latency_ms: 300,
            },
            SampleRow {
                position_id: "P03".into(),
                label: "c".into(),
                fen: String::new(),
                prompt_style: PromptStyle::FenOnly,
                trial: 1,
                random_uci: "e7e5".into(),
                uci: "g1f3".into(),
                source: AiSource::LocalFallback,
                first_try_legal: false,
                fallback_reason: Some(FallbackReason::Timeout),
                raw_response: None,
                latency_ms: 200,
            },
        ];

        let summary = summarize_style(PromptStyle::FenOnly, &rows);
        assert_eq!(summary.samples, 3);
        assert_eq!(summary.responses, 2);
        assert_eq!(summary.first_try_legal, 1);
        assert_eq!(summary.fallback_count, 2);
        assert_eq!(summary.breakdown.illegal_candidate, 1);
        assert_eq!(summary.breakdown.timeout, 1);
        assert!((summary.mean_latency_ms - 200.0).abs() < 1e-6);
        assert!((summary.median_latency_ms - 200.0).abs() < 1e-6);
    }

    #[test]
    fn replay_cannot_accidentally_request_new_samples() {
        let args = |args: &[&str]| parse_args(args.iter().map(|v| v.to_string()));
        assert!(args(&["bench", "--mode", "live", "--replay", "f"]).is_err());
        assert!(args(&["bench", "--engine-timeout-ms", "0"]).is_err());
        assert_eq!(args(&["bench"]).unwrap().unwrap().mode, BenchMode::Mock);
    }

    #[test]
    fn csv_escaping_quotes_commas_and_newlines() {
        assert_eq!(csv_escape("e7e5"), "e7e5");
        assert_eq!(csv_escape("a, b"), "\"a, b\"");
        assert_eq!(csv_escape("say \"hi\"\nnow"), "\"say \"\"hi\"\"\nnow\"");
    }
}
