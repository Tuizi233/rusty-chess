//! Deadline-bound UCI driver. Searches always start at the original position.
use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Score {
    Cp(i32),
    Mate(i32),
}

impl std::fmt::Display for Score {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cp(n) => write!(f, "{n:+} cp"),
            Self::Mate(n) => write!(f, "mate {n:+}"),
        }
    }
}

impl Score {
    pub(super) fn loss(self, candidate: Self) -> Option<i32> {
        match (self, candidate) {
            (Self::Cp(a), Self::Cp(b)) => Some(a.saturating_sub(b).max(0)),
            _ => None,
        }
    }
}

fn parse_score(line: &str) -> Option<Score> {
    let tokens: Vec<_> = line.split_whitespace().collect();
    if tokens.first() != Some(&"info")
        || tokens.get(1) == Some(&"string")
        || tokens.contains(&"lowerbound")
        || tokens.contains(&"upperbound")
        || tokens.windows(2).any(|w| w[0] == "multipv" && w[1] != "1")
    {
        return None;
    }
    let score = tokens.windows(3).find(|w| w[0] == "score")?;
    let n = score[2].parse().ok()?;
    match score[1] {
        "cp" => Some(Score::Cp(n)),
        "mate" => Some(Score::Mate(n)),
        _ => None,
    }
}

// All callers search ongoing positions. A null bestmove terminates the search with an error.
fn bestmove(line: &str) -> io::Result<Option<&str>> {
    let mut parts = line.split_whitespace();
    if parts.next() != Some("bestmove") {
        return Ok(None);
    }
    match parts.next() {
        None | Some("(none)" | "0000") => Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "no bestmove for ongoing position",
        )),
        mv => Ok(mv),
    }
}

pub(super) struct UciEngine {
    child: Child,
    stdin: ChildStdin,
    lines: Receiver<io::Result<String>>,
    timeout: Duration,
    pub(super) name: String,
}

impl UciEngine {
    pub(super) fn spawn(path: &Path, timeout: Duration) -> io::Result<Self> {
        let mut child = Command::new(path)
            .env_remove("DEEPSEEK_API_KEY")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let stdin = child.stdin.take().expect("piped stdin");
        let stdout = child.stdout.take().expect("piped stdout");
        let (tx, lines) = mpsc::sync_channel(256);
        let mut engine = Self {
            child,
            stdin,
            lines,
            timeout,
            name: "unknown".into(),
        };
        thread::Builder::new()
            .name("uci-stdout".into())
            .spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            })?;
        writeln!(engine.stdin, "uci")?;
        let deadline = Instant::now() + timeout;
        loop {
            let line = engine.next_line(deadline, "uciok")?;
            if let Some(name) = line.strip_prefix("id name ") {
                engine.name = name.trim().into();
            }
            if line.trim() == "uciok" {
                break;
            }
        }
        engine.ready()?;
        Ok(engine)
    }

    fn next_line(&self, deadline: Instant, phase: &str) -> io::Result<String> {
        let timed_out = || {
            io::Error::new(
                io::ErrorKind::TimedOut,
                format!("UCI timeout waiting for {phase}"),
            )
        };
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or_else(timed_out)?;
        match self.lines.recv_timeout(remaining) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => Err(timed_out()),
            Err(RecvTimeoutError::Disconnected) => Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                format!("engine exited before {phase}"),
            )),
        }
    }

    fn ready(&mut self) -> io::Result<()> {
        writeln!(self.stdin, "isready")?;
        let deadline = Instant::now() + self.timeout;
        while self.next_line(deadline, "readyok")?.trim() != "readyok" {}
        Ok(())
    }

    pub(super) fn analyze(
        &mut self,
        fen: &str,
        only: Option<&str>,
        depth: u32,
    ) -> io::Result<(String, Score)> {
        writeln!(self.stdin, "ucinewgame")?;
        self.ready()?;
        writeln!(self.stdin, "position fen {fen}")?;
        if let Some(uci) = only {
            writeln!(self.stdin, "go depth {depth} searchmoves {uci}")?;
        } else {
            writeln!(self.stdin, "go depth {depth}")?;
        }
        let deadline = Instant::now() + self.timeout;
        let mut latest = None;
        loop {
            let line = self.next_line(deadline, "bestmove")?;
            if let Some(score) = parse_score(&line) {
                latest = Some(score);
            }
            if let Some(mv) = bestmove(&line)? {
                if only.is_some_and(|expected| mv != expected) {
                    return Err(io::Error::other("engine ignored searchmoves"));
                }
                return Ok((
                    mv.into(),
                    latest.ok_or_else(|| io::Error::other("missing UCI score"))?,
                ));
            }
        }
    }
}

impl Drop for UciEngine {
    fn drop(&mut self) {
        let _ = writeln!(self.stdin, "quit");
        let deadline = Instant::now() + Duration::from_millis(300);
        while Instant::now() < deadline {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            thread::sleep(Duration::from_millis(10));
        }
        if self.child.kill().is_ok() {
            let _ = self.child.wait();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn terminal_response_ends_wait() {
        assert_eq!(bestmove("bestmove e7e5 ponder d2d4").unwrap(), Some("e7e5"));
        for token in ["bestmove", "bestmove (none)", "bestmove 0000"] {
            assert!(bestmove(token).is_err());
        }
        assert_eq!(bestmove("info depth 1").unwrap(), None);
    }
    #[test]
    fn exact_main_line_scores_only() {
        assert_eq!(
            parse_score("info depth 15 multipv 1 score cp 42 pv e7e5"),
            Some(Score::Cp(42))
        );
        assert_eq!(
            parse_score("info depth 12 score mate -3"),
            Some(Score::Mate(-3))
        );
        assert_eq!(parse_score("info depth 12 score cp 64 lowerbound"), None);
        assert_eq!(parse_score("info multipv 2 score cp 29"), None);
        assert_eq!(parse_score("info string score cp 63"), None);
    }
    #[test]
    fn cp_loss_uses_root_perspective_and_excludes_mates() {
        assert_eq!(Score::Cp(900).loss(Score::Cp(-150)), Some(1050));
        assert_eq!(Score::Cp(-5).loss(Score::Cp(3)), Some(0));
        assert_eq!(Score::Mate(1).loss(Score::Cp(0)), None);
        assert_eq!(Score::Cp(5).loss(Score::Mate(-2)), None);
    }
}
