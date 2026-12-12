//! Score every accepted model reply and one independent baseline per position/trial.
use super::engine::{Score, UciEngine};
use super::{AiSource, BENCHMARK_POSITIONS, Game, PromptStyle, SampleRow, prompt_style_label};
use std::{
    collections::{HashMap, HashSet},
    io,
    io::Write,
};

#[derive(Debug)]
pub(super) struct Comparison {
    id: String,
    trial: usize,
    group: &'static str,
    uci: String,
    best: String,
    root: Score,
    chosen: Score,
}

const BASELINE: &str = "RandomLocal";

fn candidates(rows: &[SampleRow]) -> Vec<(&SampleRow, &'static str, &str)> {
    let mut result = Vec::new();
    let mut seen = HashSet::new();
    for row in rows {
        if row.source == AiSource::DeepSeek {
            result.push((row, prompt_style_label(row.prompt_style), row.uci.as_str()));
        }
        if seen.insert((&row.position_id, row.trial)) {
            result.push((row, BASELINE, row.random_uci.as_str()));
        }
    }
    result
}

pub(super) fn compare(
    engine: &mut UciEngine,
    depth: u32,
    rows: &[SampleRow],
    mut csv: impl Write,
) -> io::Result<Vec<Comparison>> {
    writeln!(
        csv,
        "position_id,trial,group,uci,bestmove,root_score,candidate_score,cp_loss,matched_best"
    )?;
    let mut results = Vec::new();
    let candidates = candidates(rows);
    for pos in BENCHMARK_POSITIONS {
        let mut group = candidates
            .iter()
            .filter(|(r, _, _)| r.position_id == pos.id)
            .peekable();
        if group.peek().is_none() {
            continue;
        }
        let (best, root) = engine.analyze(pos.fen, None, depth)?;
        let game = Game::from_fen(pos.fen).map_err(io::Error::other)?;
        if !game.snapshot().legal_moves.contains(&best) {
            return Err(io::Error::other(format!(
                "{}: illegal engine bestmove {best}",
                pos.id
            )));
        }
        let mut cache = HashMap::from([(best.clone(), root)]);
        for &(row, label, uci) in group {
            let chosen = if let Some(score) = cache.get(uci) {
                *score
            } else {
                let (_, score) = engine.analyze(pos.fen, Some(uci), depth)?;
                cache.insert(uci.to_string(), score);
                score
            };
            let loss = root.loss(chosen).map(|v| v.to_string()).unwrap_or_default();
            writeln!(
                csv,
                "{},{},{label},{uci},{best},{root},{chosen},{loss},{}",
                pos.id,
                row.trial,
                uci == best
            )?;
            results.push(Comparison {
                id: pos.id.into(),
                trial: row.trial,
                group: label,
                uci: uci.into(),
                best: best.clone(),
                root,
                chosen,
            });
        }
    }
    Ok(results)
}

pub(super) fn render(md: &mut String, results: &[Comparison]) {
    md.push_str("## Stockfish move quality\n\nOnly accepted model moves enter prompt scores. RandomLocal uses one separate legal move per position and trial. All searches use the same root and depth. Mate scores are excluded from ACPL.\n\n");
    md.push_str("| Group | Best matches | Match rate | CP samples | ACPL | Mate samples |\n| --- | ---: | ---: | ---: | ---: | ---: |\n");
    for group in [
        prompt_style_label(PromptStyle::FenOnly),
        prompt_style_label(PromptStyle::FenAndLegalMoves),
        BASELINE,
    ] {
        let rows: Vec<_> = results.iter().filter(|r| r.group == group).collect();
        let count = rows.len();
        let matched = rows.iter().filter(|r| r.uci == r.best).count();
        let losses: Vec<_> = rows.iter().filter_map(|r| r.root.loss(r.chosen)).collect();
        let n = losses.len();
        let acpl = if n == 0 {
            "—".into()
        } else {
            format!(
                "{:.1}",
                losses.iter().map(|x| f64::from(*x)).sum::<f64>() / n as f64
            )
        };
        let rate = if count == 0 {
            "—".into()
        } else {
            format!("{:.1}%", 100.0 * matched as f64 / count as f64)
        };
        md.push_str(&format!(
            "| {group} | {matched}/{count} | {rate} | {n} | {acpl} | {} |\n",
            count - n
        ));
    }
    md.push_str("\n| Position | Trial | Group | Move | Best | Root | Candidate | CP loss |\n| --- | ---: | --- | --- | --- | --- | --- | ---: |\n");
    for r in results {
        let loss = r
            .root
            .loss(r.chosen)
            .map_or_else(|| "—".into(), |v| v.to_string());
        md.push_str(&format!(
            "| {} | {} | {} | {} | {} | {} | {} | {loss} |\n",
            r.id, r.trial, r.group, r.uci, r.best, r.root, r.chosen
        ));
    }
    md.push('\n');
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counts_every_trial_and_separates_fallback_from_baseline() {
        let mut rows = vec![];
        for trial in 1..=3 {
            for prompt_style in [PromptStyle::FenOnly, PromptStyle::FenAndLegalMoves] {
                rows.push(SampleRow {
                    position_id: "P01".into(),
                    label: "test".into(),
                    fen: String::new(),
                    trial,
                    prompt_style,
                    random_uci: "b8c6".into(),
                    uci: "e7e5".into(),
                    source: if trial == 1 {
                        AiSource::LocalFallback
                    } else {
                        AiSource::DeepSeek
                    },
                    first_try_legal: trial != 1,
                    fallback_reason: None,
                    latency_ms: 1,
                    raw_response: None,
                });
            }
        }
        let list = candidates(&rows);
        assert_eq!(list.len(), 7);
        assert_eq!(
            list.iter()
                .filter(|(_, group, mv)| *group == BASELINE && *mv == "b8c6")
                .count(),
            3
        );
        assert!(
            list.iter()
                .all(|(row, group, _)| *group == BASELINE || row.trial > 1)
        );
    }
}
