//! Persist samples before engine analysis, so a retry never needs new API calls.
use super::{
    AiMode, AiRequest, AiSource, BENCHMARK_POSITIONS, BenchMode, CliOptions, DeepSeekConfig, Game,
    GameStatus, PromptStyle, SampleRow, mock_decision,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead, BufReader, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Serialize, Deserialize)]
pub(super) struct Header {
    pub mode: BenchMode,
    pub model: String,
    pub trials: usize,
    pub timeout_ms: u64,
}

pub(super) fn new_dir(root: &Path, mode: BenchMode) -> io::Result<PathBuf> {
    let base = root.join(mode.as_str());
    fs::create_dir_all(&base)?;
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    let path = base.join(format!("run_{stamp}_{}", std::process::id()));
    fs::create_dir(&path)?;
    Ok(path)
}

fn append(file: &mut fs::File, record: &impl Serialize) -> io::Result<()> {
    let mut data = serde_json::to_vec(record)?;
    data.push(b'\n');
    file.write_all(&data)?;
    file.sync_data()
}

pub(super) fn collect(
    opts: &CliOptions,
    config: &DeepSeekConfig,
    path: &Path,
) -> io::Result<(Header, Vec<SampleRow>)> {
    let header = Header {
        mode: opts.mode,
        model: config.model.clone(),
        trials: opts.trials,
        timeout_ms: config.timeout.as_millis() as u64,
    };
    let mut file = fs::File::create_new(path)?;
    append(&mut file, &header)?;
    let mut rows = Vec::new();
    for (idx, pos) in BENCHMARK_POSITIONS.iter().enumerate() {
        let snap = Game::from_fen(pos.fen)
            .map_err(io::Error::other)?
            .snapshot();
        if snap.status != GameStatus::Ongoing {
            return Err(io::Error::other("terminal benchmark position"));
        }
        let request = AiRequest {
            fen: snap.fen,
            legal_moves: snap.legal_moves,
        };
        for trial in 1..=opts.trials {
            let random_uci = match opts.mode {
                BenchMode::Live => {
                    chess_ai::choose_move_with_config(AiMode::Local, &request, config)
                        .map_err(io::Error::other)?
                        .uci
                }
                BenchMode::Mock => {
                    request.legal_moves[(idx + trial) % request.legal_moves.len()].clone()
                }
            };
            let mut styles = [PromptStyle::FenOnly, PromptStyle::FenAndLegalMoves];
            if (idx + trial).is_multiple_of(2) {
                styles.reverse();
            }
            for style in styles {
                let decision = match opts.mode {
                    BenchMode::Mock => mock_decision(pos, style, &request),
                    BenchMode::Live => {
                        let cfg = DeepSeekConfig {
                            prompt_style: style,
                            ..config.clone()
                        };
                        chess_ai::choose_move_with_config(AiMode::DeepSeek, &request, &cfg)
                            .map_err(io::Error::other)?
                    }
                };
                let row = SampleRow {
                    position_id: pos.id.into(),
                    label: pos.label.into(),
                    fen: request.fen.clone(),
                    prompt_style: style,
                    trial,
                    random_uci: random_uci.clone(),
                    uci: decision.uci,
                    source: decision.source,
                    first_try_legal: decision.source == AiSource::DeepSeek,
                    fallback_reason: decision.fallback_reason,
                    raw_response: decision.raw_response,
                    latency_ms: decision.latency_ms,
                };
                append(&mut file, &row)?;
                rows.push(row);
            }
        }
    }
    Ok((header, rows))
}

pub(super) fn replay(path: &Path) -> io::Result<(Header, Vec<SampleRow>)> {
    let file = fs::File::open(path)?;
    read(BufReader::new(file))
}

fn read(mut input: impl BufRead) -> io::Result<(Header, Vec<SampleRow>)> {
    let mut line = String::new();
    input.read_line(&mut line)?;
    let header: Header = serde_json::from_str(&line)?;
    let mut rows = Vec::new();
    let mut trials = HashMap::new();
    loop {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            break;
        }
        if !line.ends_with('\n') && serde_json::from_str::<serde_json::Value>(&line).is_err() {
            eprintln!("Skipping incomplete final record");
            break;
        }
        let row: SampleRow = serde_json::from_str(&line)?;
        let pos = BENCHMARK_POSITIONS
            .iter()
            .find(|p| p.id == row.position_id && p.fen == row.fen && p.label == row.label)
            .ok_or_else(|| io::Error::other("unknown or changed benchmark position"))?;
        let legal = Game::from_fen(pos.fen)
            .map_err(io::Error::other)?
            .snapshot()
            .legal_moves;
        let accepted = row.source == AiSource::DeepSeek;
        if !(1..=header.trials).contains(&row.trial)
            || !legal.contains(&row.uci)
            || !legal.contains(&row.random_uci)
            || row.source == AiSource::Local
            || accepted != row.first_try_legal
            || accepted != row.fallback_reason.is_none()
            || (accepted && row.raw_response.as_deref().map(str::trim) != Some(row.uci.as_str()))
        {
            return Err(io::Error::other("inconsistent benchmark sample"));
        }
        let (baseline, styles) = trials
            .entry((pos.id, row.trial))
            .or_insert_with(|| (row.random_uci.clone(), Vec::new()));
        if *baseline != row.random_uci || styles.contains(&row.prompt_style) {
            return Err(io::Error::other("duplicate or conflicting trial"));
        }
        styles.push(row.prompt_style);
        rows.push(row);
    }
    if rows.is_empty() {
        return Err(io::Error::other("no complete samples to replay"));
    }
    Ok((header, rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn records() -> String {
        let pos = &BENCHMARK_POSITIONS[0];
        let header = Header {
            mode: BenchMode::Mock,
            model: "test".into(),
            trials: 1,
            timeout_ms: 100,
        };
        let row = SampleRow {
            position_id: pos.id.into(),
            label: pos.label.into(),
            fen: pos.fen.into(),
            prompt_style: PromptStyle::FenOnly,
            trial: 1,
            random_uci: "g8f6".into(),
            uci: "e7e5".into(),
            source: AiSource::DeepSeek,
            first_try_legal: true,
            fallback_reason: None,
            raw_response: Some(" e7e5\n".into()),
            latency_ms: 8,
        };
        format!(
            "{}\n{}\n",
            serde_json::to_string(&header).unwrap(),
            serde_json::to_string(&row).unwrap()
        )
    }

    #[test]
    fn partial_tail_preserves_completed_samples() {
        let mut json = records();
        json.push_str("{\"position_id\":");
        let (header, rows) = read(json.as_bytes()).unwrap();
        assert_eq!(header.mode, BenchMode::Mock);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].raw_response.as_deref(), Some(" e7e5\n"));
    }

    #[test]
    fn replay_validates_moves_duplicates_and_interior_corruption() {
        let json = records();
        assert!(read(json.replace("e7e5", "a1a8").as_bytes()).is_err());
        assert!(read(format!("{}{}", json, json.lines().nth(1).unwrap()).as_bytes()).is_err());
        assert!(read(format!("{json}bad\n").as_bytes()).is_err());
    }
}
