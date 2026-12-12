use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SearchInfo {
    pub depth: u32,
    pub seldepth: u32,
    pub cp: Option<i32>,
    pub mate: Option<i32>,
    pub nodes: u64,
    pub nps: u64,
    pub time_ms: u64,
    pub pv: Vec<String>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineSettings {
    pub elo: Option<u32>,
    pub threads: u32,
    pub hash_mb: u32,
}
impl Default for EngineSettings {
    fn default() -> Self {
        EngineSettings {
            elo: Some(1500),
            threads: 1,
            hash_mb: 256,
        }
    }
}
impl EngineSettings {
    fn commands(&self) -> Vec<String> {
        let mut commands = Vec::new();
        match self.elo {
            Some(elo) => {
                commands.push("setoption name UCI_LimitStrength value true".to_owned());
                commands.push(format!("setoption name UCI_Elo value {elo}"));
            }
            None => commands.push("setoption name UCI_LimitStrength value false".to_owned()),
        }
        commands.push(format!("setoption name Threads value {}", self.threads));
        commands.push(format!("setoption name Hash value {}", self.hash_mb));
        commands
    }
}
#[derive(Debug, PartialEq)]
pub enum EngineEvent {
    Ready { name: String },
    Info { search: u64, info: SearchInfo },
    BestMove { search: u64, best: Option<String> },
    Failed(String),
}
enum ReaderMsg {
    Line(String),
    Eof,
}
fn number<T: std::str::FromStr>(tokens: &mut std::str::SplitWhitespace<'_>) -> Option<T> {
    tokens.next().and_then(|value| value.parse().ok())
}
pub struct Engine {
    child: Option<Child>,
    stdin: Option<ChildStdin>,
    rx: Receiver<ReaderMsg>,
    name: String,
    pending: VecDeque<u64>,
    next_search: u64,
    settings: EngineSettings,
    settings_dirty: bool,
    new_game_pending: bool,
    failed: Option<String>,
    dead: bool,
    pub ready: bool,
}
impl Engine {
    pub fn spawn(path: &Path) -> Result<Engine, String> {
        let mut command = Command::new(path);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x0800_0000);
        }
        let mut child = command
            .spawn()
            .map_err(|e| format!("{}: {e}", path.display()))?;
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                if tx.send(ReaderMsg::Line(line)).is_err() {
                    break;
                }
            }
            let _ = tx.send(ReaderMsg::Eof);
        });
        let mut engine = Engine {
            child: Some(child),
            stdin: Some(stdin),
            rx,
            name: String::new(),
            pending: VecDeque::new(),
            next_search: 0,
            settings: EngineSettings::default(),
            settings_dirty: false,
            new_game_pending: false,
            failed: None,
            dead: false,
            ready: false,
        };
        engine.send("uci")?;
        Ok(engine)
    }
    pub fn set_settings(&mut self, settings: EngineSettings) {
        if settings != self.settings {
            self.settings = settings;
            self.settings_dirty = true;
            self.apply_pending();
        }
    }
    pub fn new_game(&mut self) {
        self.new_game_pending = true;
        self.apply_pending();
    }
    pub fn start_search(&mut self, position: &str, go: &str) -> Result<u64, String> {
        self.stop()?;
        self.send(&format!("position {position}"))?;
        self.send(&format!("go {go}"))?;
        self.next_search += 1;
        self.pending.push_back(self.next_search);
        Ok(self.next_search)
    }
    pub fn stop(&mut self) -> Result<(), String> {
        if self.is_searching() {
            self.send("stop")?;
        }
        Ok(())
    }
    pub fn is_searching(&self) -> bool {
        !self.pending.is_empty()
    }
    pub fn poll(&mut self) -> Option<EngineEvent> {
        loop {
            match self.rx.try_recv() {
                Ok(ReaderMsg::Line(line)) => {
                    if let Some(event) = self.handle_line(&line) {
                        return Some(event);
                    }
                }
                Ok(ReaderMsg::Eof) | Err(TryRecvError::Disconnected) => {
                    if !self.dead {
                        self.dead = true;
                        self.failed = Some("the engine exited unexpectedly".to_owned());
                        self.quit();
                    }
                    break;
                }
                Err(TryRecvError::Empty) => break,
            }
        }
        self.failed.take().map(EngineEvent::Failed)
    }
    pub fn quit(&mut self) {
        let _ = self.write_line("quit");
        let deadline = Instant::now() + Duration::from_millis(800);
        let running = |child: &mut Child| child.try_wait().ok().flatten().is_none();
        while self.child.as_mut().is_some_and(running) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(25));
        }
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.stdin = None;
        self.pending.clear();
    }
    fn apply_pending(&mut self) {
        if self.is_searching() || !self.ready {
            return;
        }
        let mut commands = Vec::new();
        if self.new_game_pending {
            self.new_game_pending = false;
            commands.push("ucinewgame".to_owned());
        }
        if self.settings_dirty {
            self.settings_dirty = false;
            commands.extend(self.settings.commands());
        }
        if !commands.is_empty() {
            commands.push("isready".to_owned());
        }
        for command in commands {
            if self.send(&command).is_err() {
                return;
            }
        }
    }
    fn handle_line(&mut self, line: &str) -> Option<EngineEvent> {
        let mut tokens = line.split_whitespace();
        match tokens.next()? {
            "id" => {
                if tokens.next() == Some("name") {
                    self.name = tokens.collect::<Vec<_>>().join(" ");
                }
                None
            }
            "uciok" => {
                self.ready = true;
                self.settings_dirty = true;
                self.apply_pending();
                Some(EngineEvent::Ready {
                    name: self.name.clone(),
                })
            }
            "info" => self.parse_info(tokens),
            "bestmove" => {
                let best = tokens
                    .next()
                    .filter(|token| *token != "(none)" && *token != "0000")
                    .map(str::to_owned);
                let search = self.pending.pop_front().unwrap_or(0);
                self.apply_pending();
                Some(EngineEvent::BestMove { search, best })
            }
            _ => None,
        }
    }
    fn parse_info(&mut self, mut tokens: std::str::SplitWhitespace<'_>) -> Option<EngineEvent> {
        let mut info = SearchInfo::default();
        let mut is_bound = false;
        while let Some(token) = tokens.next() {
            match token {
                "depth" => info.depth = number(&mut tokens).unwrap_or(0),
                "seldepth" => info.seldepth = number(&mut tokens).unwrap_or(0),
                "score" => {
                    let kind = tokens.next();
                    let value = number::<i32>(&mut tokens);
                    match (kind, value) {
                        (Some("cp"), Some(cp)) => info.cp = Some(cp),
                        (Some("mate"), Some(mate)) => info.mate = Some(mate),
                        _ => {}
                    }
                }
                "lowerbound" | "upperbound" => is_bound = true,
                "nodes" => info.nodes = number(&mut tokens).unwrap_or(0),
                "nps" => info.nps = number(&mut tokens).unwrap_or(0),
                "time" => info.time_ms = number(&mut tokens).unwrap_or(0),
                "pv" => info.pv = tokens.by_ref().map(str::to_owned).collect(),
                _ => {}
            }
        }
        if is_bound || info.pv.is_empty() {
            None
        } else {
            Some(EngineEvent::Info {
                search: *self.pending.front().unwrap_or(&0),
                info,
            })
        }
    }
    fn send(&mut self, line: &str) -> Result<(), String> {
        self.write_line(line).map_err(|e| {
            let reason = format!("cannot talk to the engine: {e}");
            self.failed.get_or_insert_with(|| reason.clone());
            reason
        })
    }
    fn write_line(&mut self, line: &str) -> std::io::Result<()> {
        let Some(stdin) = self.stdin.as_mut() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotConnected,
                "the engine is not running",
            ));
        };
        writeln!(stdin, "{line}")?;
        stdin.flush()
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.quit();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn engine() -> Engine {
        let (_tx, rx) = mpsc::channel();
        Engine {
            child: None,
            stdin: None,
            rx,
            name: String::new(),
            pending: VecDeque::new(),
            next_search: 0,
            settings: EngineSettings::default(),
            settings_dirty: false,
            new_game_pending: false,
            failed: None,
            dead: false,
            ready: true,
        }
    }
    #[test]
    fn settings_become_setoption_commands() {
        let limited = EngineSettings {
            elo: Some(1700),
            threads: 4,
            hash_mb: 128,
        };
        assert_eq!(
            limited.commands(),
            [
                "setoption name UCI_LimitStrength value true",
                "setoption name UCI_Elo value 1700",
                "setoption name Threads value 4",
                "setoption name Hash value 128",
            ]
        );
        let full = EngineSettings {
            elo: None,
            ..limited
        };
        assert_eq!(
            full.commands()[0],
            "setoption name UCI_LimitStrength value false"
        );
    }
    #[test]
    fn engine_lines_are_parsed() {
        let mut engine = engine();
        assert_eq!(engine.handle_line("id name Stockfish 19"), None);
        assert_eq!(
            engine.handle_line("id author the Stockfish developers"),
            None
        );
        assert_eq!(engine.name, "Stockfish 19");
        engine.pending.push_back(7);
        let event = engine.handle_line(
            "info depth 20 seldepth 28 multipv 1 score cp 34 nodes 123456 nps 900000 hashfull 40 time 137 pv e2e4 e7e5 g1f3",
        );
        assert_eq!(
            event,
            Some(EngineEvent::Info {
                search: 7,
                info: SearchInfo {
                    depth: 20,
                    seldepth: 28,
                    cp: Some(34),
                    mate: None,
                    nodes: 123456,
                    nps: 900000,
                    time_ms: 137,
                    pv: vec!["e2e4".into(), "e7e5".into(), "g1f3".into()],
                },
            })
        );
        let mate = engine.handle_line("info depth 5 score mate -3 nodes 10 pv h7h8q");
        assert!(
            matches!(mate, Some(EngineEvent::Info { info, .. }) if info.mate == Some(-3) && info.cp.is_none())
        );
        assert!(engine
            .handle_line("info depth 9 score cp 12 lowerbound nodes 1 pv a1a2")
            .is_none());
        assert!(engine
            .handle_line("info depth 9 currmove e2e4 currmovenumber 1")
            .is_none());
        assert!(engine
            .handle_line("info string NNUE evaluation using nn-1c0000000000.nnue")
            .is_none());
        assert_eq!(
            engine.handle_line("bestmove e2e4 e7e5"),
            Some(EngineEvent::BestMove {
                search: 7,
                best: Some("e2e4".into()),
            })
        );
        assert_eq!(
            engine.handle_line("bestmove (none)"),
            Some(EngineEvent::BestMove {
                search: 0,
                best: None,
            })
        );
    }
}
