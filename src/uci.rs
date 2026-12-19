use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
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
    fn diff_commands(&self, applied: &EngineSettings) -> Vec<String> {
        let mut commands = Vec::new();
        if self.elo != applied.elo {
            match self.elo {
                Some(elo) => {
                    commands.push("setoption name UCI_LimitStrength value true".to_owned());
                    commands.push(format!("setoption name UCI_Elo value {elo}"));
                }
                None => commands.push("setoption name UCI_LimitStrength value false".to_owned()),
            }
        }
        if self.threads != applied.threads {
            commands.push(format!("setoption name Threads value {}", self.threads));
        }
        if self.hash_mb != applied.hash_mb {
            commands.push(format!("setoption name Hash value {}", self.hash_mb));
        }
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
struct QueuedSearch {
    id: u64,
    position: String,
    go: String,
}
pub struct Engine {
    child: Option<Child>,
    stdin: Option<Box<dyn Write + Send>>,
    rx: Receiver<ReaderMsg>,
    name: String,
    searching: Option<u64>,
    queued_search: Option<QueuedSearch>,
    last_bound: Option<(u64, SearchInfo)>,
    stop_sent: bool,
    next_search: u64,
    settings: EngineSettings,
    applied_settings: Option<EngineSettings>,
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
            stdin: Some(Box::new(stdin)),
            rx,
            name: String::new(),
            searching: None,
            queued_search: None,
            last_bound: None,
            stop_sent: false,
            next_search: 0,
            settings: EngineSettings::default(),
            applied_settings: None,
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
            let _ = self.flush_idle();
        }
    }
    pub fn new_game(&mut self) {
        self.new_game_pending = true;
        let _ = self.flush_idle();
    }
    pub fn start_search(&mut self, position: &str, go: &str) -> Result<u64, String> {
        self.next_search += 1;
        let id = self.next_search;
        self.queued_search = Some(QueuedSearch {
            id,
            position: position.to_owned(),
            go: go.to_owned(),
        });
        if self.searching.is_some() {
            if !self.stop_sent {
                self.send("stop")?;
                self.stop_sent = true;
            }
            Ok(id)
        } else {
            self.flush_idle()?;
            Ok(id)
        }
    }
    pub fn stop(&mut self) -> Result<(), String> {
        self.queued_search = None;
        if self.searching.is_some() && !self.stop_sent {
            self.send("stop")?;
            self.stop_sent = true;
        }
        Ok(())
    }
    pub fn is_searching(&self) -> bool {
        self.searching.is_some() || self.queued_search.is_some()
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
        self.searching = None;
        self.queued_search = None;
        self.last_bound = None;
        self.stop_sent = false;
    }
    pub fn take_last_bound(&mut self, search: u64) -> Option<SearchInfo> {
        if self.last_bound.as_ref().is_some_and(|(id, _)| *id == search) {
            self.last_bound.take().map(|(_, info)| info)
        } else {
            None
        }
    }
    fn apply_pending(&mut self) -> Result<(), String> {
        if self.searching.is_some() || !self.ready {
            return Ok(());
        }
        let mut commands = Vec::new();
        if self.new_game_pending {
            self.new_game_pending = false;
            commands.push("ucinewgame".to_owned());
        }
        if self.settings_dirty {
            self.settings_dirty = false;
            let diff = match self.applied_settings {
                Some(prev) => self.settings.diff_commands(&prev),
                None => self.settings.commands(),
            };
            commands.extend(diff);
            self.applied_settings = Some(self.settings);
        }
        if !commands.is_empty() {
            commands.push("isready".to_owned());
        }
        for command in commands {
            self.send(&command)?;
        }
        Ok(())
    }
    fn flush_idle(&mut self) -> Result<(), String> {
        if self.searching.is_some() || !self.ready {
            return Ok(());
        }
        self.apply_pending()?;
        if let Some(next) = self.queued_search.take() {
            self.send(&format!("position {}", next.position))?;
            self.send(&format!("go {}", next.go))?;
            self.searching = Some(next.id);
            self.last_bound = None;
            self.stop_sent = false;
        }
        Ok(())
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
                self.applied_settings = None;
                self.settings_dirty = true;
                let _ = self.flush_idle();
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
                let search = self.searching.take().unwrap_or(0);
                self.stop_sent = false;
                let _ = self.flush_idle();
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
        if info.pv.is_empty() {
            None
        } else if is_bound {
            self.last_bound = Some((self.searching.unwrap_or(0), info));
            None
        } else {
            self.last_bound = None;
            Some(EngineEvent::Info {
                search: self.searching.unwrap_or(0),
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
    use std::sync::{Arc, Mutex};
    #[derive(Clone, Default)]
    struct RecordingWriter(Arc<Mutex<Vec<u8>>>);
    impl RecordingWriter {
        fn lines(&self) -> Vec<String> {
            let bytes = self.0.lock().unwrap();
            String::from_utf8(bytes.clone())
                .unwrap()
                .lines()
                .map(str::to_owned)
                .collect()
        }
        fn clear(&self) {
            self.0.lock().unwrap().clear();
        }
    }
    impl Write for RecordingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0.lock().unwrap().extend_from_slice(buf);
            Ok(buf.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    fn engine() -> Engine {
        let (_tx, rx) = mpsc::channel();
        Engine {
            child: None,
            stdin: None,
            rx,
            name: String::new(),
            searching: None,
            queued_search: None,
            last_bound: None,
            stop_sent: false,
            next_search: 0,
            settings: EngineSettings::default(),
            applied_settings: None,
            settings_dirty: false,
            new_game_pending: false,
            failed: None,
            dead: false,
            ready: true,
        }
    }
    fn recorded_engine() -> (Engine, RecordingWriter) {
        let writer = RecordingWriter::default();
        let mut engine = engine();
        engine.stdin = Some(Box::new(writer.clone()));
        (engine, writer)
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
        engine.searching = Some(7);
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
    #[test]
    fn settings_and_rapid_searches_wait_for_bestmove() {
        let (mut engine, writer) = recorded_engine();
        let id1 = engine.start_search("startpos", "movetime 500").unwrap();
        assert_eq!(id1, 1);
        assert_eq!(writer.lines(), ["position startpos", "go movetime 500"]);
        writer.clear();

        engine.set_settings(EngineSettings {
            elo: Some(1800),
            threads: 2,
            hash_mb: 128,
        });
        let id2 = engine
            .start_search("startpos moves e2e4", "movetime 800")
            .unwrap();
        engine.set_settings(EngineSettings {
            elo: None,
            threads: 4,
            hash_mb: 256,
        });
        let id3 = engine
            .start_search("startpos moves e2e4 e7e5", "movetime 1200")
            .unwrap();
        assert_eq!((id2, id3), (2, 3));
        assert_eq!(writer.lines(), ["stop"]);
        writer.clear();

        assert_eq!(
            engine.handle_line("bestmove e2e4"),
            Some(EngineEvent::BestMove {
                search: 1,
                best: Some("e2e4".into()),
            })
        );
        assert_eq!(
            writer.lines(),
            [
                "setoption name UCI_LimitStrength value false",
                "setoption name Threads value 4",
                "setoption name Hash value 256",
                "isready",
                "position startpos moves e2e4 e7e5",
                "go movetime 1200",
            ]
        );
        assert!(engine.is_searching());
    }
    #[test]
    fn stop_cancels_queued_search_but_applies_pending_settings() {
        let (mut engine, writer) = recorded_engine();
        engine.start_search("startpos", "movetime 500").unwrap();
        writer.clear();

        engine.set_settings(EngineSettings {
            elo: None,
            threads: 4,
            hash_mb: 256,
        });
        engine
            .start_search("startpos moves d2d4", "movetime 1000")
            .unwrap();
        engine.stop().unwrap();
        assert_eq!(writer.lines(), ["stop"]);
        writer.clear();

        engine.handle_line("bestmove e2e4");
        assert_eq!(
            writer.lines(),
            [
                "setoption name UCI_LimitStrength value false",
                "setoption name Threads value 4",
                "setoption name Hash value 256",
                "isready",
            ]
        );
        assert!(!engine.is_searching());
    }
    #[test]
    fn changing_only_elo_does_not_resend_threads_or_hash() {
        let (mut engine, writer) = recorded_engine();
        engine.ready = false;
        assert_eq!(
            engine.handle_line("uciok"),
            Some(EngineEvent::Ready {
                name: String::new(),
            })
        );
        assert_eq!(
            writer.lines(),
            [
                "setoption name UCI_LimitStrength value true",
                "setoption name UCI_Elo value 1500",
                "setoption name Threads value 1",
                "setoption name Hash value 256",
                "isready",
            ]
        );
        writer.clear();

        engine.set_settings(EngineSettings {
            elo: None,
            threads: 1,
            hash_mb: 256,
        });
        assert_eq!(
            writer.lines(),
            ["setoption name UCI_LimitStrength value false", "isready"]
        );
        writer.clear();

        engine.set_settings(EngineSettings {
            elo: Some(1500),
            threads: 1,
            hash_mb: 256,
        });
        assert_eq!(
            writer.lines(),
            [
                "setoption name UCI_LimitStrength value true",
                "setoption name UCI_Elo value 1500",
                "isready",
            ]
        );
    }
    #[test]
    fn bound_info_is_saved_for_bestmove_reconciliation() {
        let mut engine = engine();
        engine.searching = Some(42);
        assert!(engine
            .handle_line(
                "info depth 20 seldepth 31 multipv 1 score cp 65 upperbound nodes 8000000 nps 4000000 time 2001 pv b7h7 b2b1"
            )
            .is_none());
        assert_eq!(engine.take_last_bound(99), None);
        let saved = engine
            .take_last_bound(42)
            .expect("bound info should be saved for search 42");
        assert_eq!(saved.depth, 20);
        assert_eq!(saved.time_ms, 2001);
        assert_eq!(saved.pv, ["b7h7", "b2b1"]);
        assert_eq!(engine.take_last_bound(42), None);

        // Bound followed by exact line clears last_bound
        assert!(engine
            .handle_line("info depth 20 score cp 50 lowerbound nodes 100 time 1500 pv e2e4")
            .is_none());
        assert!(engine
            .handle_line("info depth 20 score cp 55 nodes 120 time 1600 pv e2e4 e7e5")
            .is_some());
        assert_eq!(engine.take_last_bound(42), None);
    }
}
