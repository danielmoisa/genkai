use std::{
    fs,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    path::Path,
    sync::{
        Arc, Barrier, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use cli::{args::GlobalArgs, config::resolve_model_choices, messages::render_message};
use genkai::domain::config::{Config, ProviderConfig};
use memory::SessionStore;
use serde_json::json;
use uuid::Uuid;

use crate::{app::run_turn, input::visible_messages};

pub const DEFAULT_AGENTS: usize = 128;
pub const DEFAULT_RESPONSE_DELAY_MS: u64 = 25;
pub const DEFAULT_REFRESH_INTERVAL_MS: u64 = 25;
pub const DEFAULT_TIMEOUT_SECS: u64 = 60;

const MAX_REFRESH_P95: Duration = Duration::from_millis(500);
const MAX_REFRESH_MAX: Duration = Duration::from_secs(2);
const BASE_BUDGET: Duration = Duration::from_secs(10);
const PER_AGENT_BUDGET: Duration = Duration::from_millis(150);

#[derive(Debug, Clone)]
pub struct PerfConfig {
    pub agents: usize,
    pub response_delay: Duration,
    pub refresh_interval: Duration,
    pub timeout: Duration,
}

impl Default for PerfConfig {
    fn default() -> Self {
        Self {
            agents: DEFAULT_AGENTS,
            response_delay: Duration::from_millis(DEFAULT_RESPONSE_DELAY_MS),
            refresh_interval: Duration::from_millis(DEFAULT_REFRESH_INTERVAL_MS),
            timeout: Duration::from_secs(DEFAULT_TIMEOUT_SECS),
        }
    }
}

#[derive(Debug)]
pub struct PerfReport {
    pub agents: usize,
    pub session_setup: Duration,
    pub agent_launch: Duration,
    pub agent_wall: Duration,
    pub agent_p50: Duration,
    pub agent_p95: Duration,
    pub agent_max: Duration,
    pub refresh_samples: usize,
    pub refresh_p50: Duration,
    pub refresh_p95: Duration,
    pub refresh_max: Duration,
    pub last_refresh_sessions: usize,
    pub last_refresh_messages: u64,
    pub rendered_chars: u64,
    pub failures: Vec<String>,
}

impl PerfReport {
    pub fn within_budget(&self) -> Result<(), String> {
        if !self.failures.is_empty() {
            return Err(format!("agent failures: {}", self.failures.join("; ")));
        }
        if self.agents == 0 {
            return Err("no agents were started".to_string());
        }
        if self.refresh_samples == 0 {
            return Err("no UI refresh samples were collected".to_string());
        }

        let wall_budget = BASE_BUDGET + PER_AGENT_BUDGET * self.agents as u32;
        if self.agent_wall > wall_budget {
            return Err(format!(
                "agent wall time {:?} exceeded budget {:?}",
                self.agent_wall, wall_budget
            ));
        }
        if self.refresh_p95 > MAX_REFRESH_P95 {
            return Err(format!(
                "UI refresh p95 {:?} exceeded budget {:?}",
                self.refresh_p95, MAX_REFRESH_P95
            ));
        }
        if self.refresh_max > MAX_REFRESH_MAX {
            return Err(format!(
                "UI refresh max {:?} exceeded budget {:?}",
                self.refresh_max, MAX_REFRESH_MAX
            ));
        }
        Ok(())
    }

    pub fn summary(&self) -> String {
        let wall_budget = BASE_BUDGET + PER_AGENT_BUDGET * self.agents as u32;
        let budget = self
            .within_budget()
            .map(|()| "PASS".to_string())
            .unwrap_or_else(|err| format!("FAIL: {err}"));
        let mut lines = vec![
            "Genkai many-agent performance test".to_string(),
            format!("  agents: {}", self.agents),
            format!("  session setup: {:?}", self.session_setup),
            format!("  agent launch: {:?}", self.agent_launch),
            format!(
                "  agent wall: {:?} (budget {:?})",
                self.agent_wall, wall_budget
            ),
            format!(
                "  agent latency: p50={:?} p95={:?} max={:?}",
                self.agent_p50, self.agent_p95, self.agent_max
            ),
            format!(
                "  UI refresh ({} samples): p50={:?} p95={:?} max={:?}",
                self.refresh_samples, self.refresh_p50, self.refresh_p95, self.refresh_max
            ),
            format!(
                "  last refresh: {} sessions, {} messages, {} rendered chars",
                self.last_refresh_sessions, self.last_refresh_messages, self.rendered_chars
            ),
            format!("  result: {budget}"),
        ];
        if !self.failures.is_empty() {
            lines.push(format!("  failures: {}", self.failures.join("; ")));
        }
        lines.join("\n")
    }
}

pub fn run(config: PerfConfig) -> Result<PerfReport, String> {
    if config.agents == 0 {
        return Err("agents must be greater than zero".to_string());
    }
    if config.refresh_interval.is_zero() {
        return Err("refresh interval must be greater than zero".to_string());
    }

    let temp_dir = std::env::temp_dir().join(format!("genkai-perf-{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).map_err(|err| format!("failed to create temp dir: {err}"))?;
    let result = run_in_dir(&temp_dir, config);
    cleanup_dir(&temp_dir);
    result
}

fn run_in_dir(temp_dir: &Path, config: PerfConfig) -> Result<PerfReport, String> {
    let server = MockServer::start(config.response_delay)?;
    let base_url = format!("http://{}/v1", server.addr);

    let provider = ProviderConfig {
        id: "perf-local".to_string(),
        name: Some("Perf Local".to_string()),
        api_key: "perf-key".to_string(),
        base_url: Some(base_url),
        models: vec!["perf-model".to_string()],
    };
    let app_config = Config {
        providers: vec![provider],
        ..Config::default()
    };
    let config_path = temp_dir.join("genkai.json");
    fs::write(
        &config_path,
        serde_json::to_string_pretty(&app_config)
            .map_err(|err| format!("failed to serialize config: {err}"))?,
    )
    .map_err(|err| format!("failed to write config: {err}"))?;
    let db_path = temp_dir.join("store.db");
    let global = GlobalArgs {
        config: Some(config_path.clone()),
        api_key: None,
        base_url: None,
        model: None,
        project: None,
        db: Some(db_path.clone()),
    };
    let choices = resolve_model_choices(&app_config, None, &global)
        .map_err(|err| format!("failed to resolve model choices: {err}"))?;
    let choice = choices
        .into_iter()
        .next()
        .ok_or_else(|| "no model choice resolved".to_string())?;

    let setup_started = Instant::now();
    let mut store =
        SessionStore::open(&db_path).map_err(|err| format!("failed to open store: {err}"))?;
    let mut session_ids = Vec::with_capacity(config.agents);
    for _ in 0..config.agents {
        let session = store
            .create_session(Some("perf agent"))
            .map_err(|err| format!("failed to create session: {err}"))?;
        session_ids.push(session.id);
    }
    drop(store);
    let session_setup = setup_started.elapsed();

    let stop_monitor = Arc::new(AtomicBool::new(false));
    let monitor_stop = stop_monitor.clone();
    let monitor_db = db_path.clone();
    let monitor_interval = config.refresh_interval;
    let monitor =
        thread::spawn(move || monitor_refreshes(&monitor_db, monitor_interval, &monitor_stop));

    let barrier = Arc::new(Barrier::new(config.agents + 1));
    let (tx, rx) = mpsc::channel::<AgentOutcome>();
    let launch_started = Instant::now();
    for session_id in &session_ids {
        let tx = tx.clone();
        let barrier = barrier.clone();
        let api_key = choice.api_key.clone();
        let base_url = choice.base_url.clone();
        let model = choice.model.clone();
        let working_dir = temp_dir.to_path_buf();
        let db_path = db_path.clone();
        let session_id = *session_id;
        thread::spawn(move || {
            barrier.wait();
            let started = Instant::now();
            let result = run_turn(
                api_key,
                base_url,
                model,
                working_dir,
                None,
                db_path,
                session_id,
                "run the performance test turn".to_string(),
            );
            let _ = tx.send(AgentOutcome {
                session_id,
                elapsed: started.elapsed(),
                result,
            });
        });
    }
    barrier.wait();
    let agent_launch = launch_started.elapsed();
    drop(tx);

    let run_started = Instant::now();
    let deadline = run_started + config.timeout;
    let mut outcomes = Vec::with_capacity(config.agents);
    let mut failures = Vec::new();
    while outcomes.len() < config.agents {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            failures.push(format!(
                "timed out after {:?} with {} agents still running",
                config.timeout,
                config.agents - outcomes.len()
            ));
            break;
        }
        match rx.recv_timeout(remaining) {
            Ok(outcome) => {
                if let Err(err) = &outcome.result {
                    failures.push(format!("{}: {err}", outcome.session_id));
                }
                outcomes.push(outcome);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                failures.push(format!(
                    "timed out after {:?} with {} agents still running",
                    config.timeout,
                    config.agents - outcomes.len()
                ));
                break;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                failures.push("agent result channel disconnected".to_string());
                break;
            }
        }
    }
    let agent_wall = run_started.elapsed();
    stop_monitor.store(true, Ordering::Release);
    let monitor_result = monitor
        .join()
        .map_err(|_| "UI refresh monitor thread panicked".to_string())?;
    server.shutdown()?;

    let monitor = monitor_result?;
    if outcomes.len() == config.agents {
        let store =
            SessionStore::open(&db_path).map_err(|err| format!("failed to reopen store: {err}"))?;
        for session_id in &session_ids {
            match store.message_count(*session_id) {
                Ok(3) => {}
                Ok(count) => failures.push(format!(
                    "{session_id}: expected 3 persisted messages, found {count}"
                )),
                Err(err) => failures.push(format!("{session_id}: failed to count messages: {err}")),
            }
        }
    }

    let latencies: Vec<Duration> = outcomes.iter().map(|outcome| outcome.elapsed).collect();
    let (agent_p50, agent_p95, agent_max) = latency_stats(&latencies);
    let (refresh_p50, refresh_p95, refresh_max) = latency_stats(&monitor.samples);

    Ok(PerfReport {
        agents: config.agents,
        session_setup,
        agent_launch,
        agent_wall,
        agent_p50,
        agent_p95,
        agent_max,
        refresh_samples: monitor.samples.len(),
        refresh_p50,
        refresh_p95,
        refresh_max,
        last_refresh_sessions: monitor.last_sessions,
        last_refresh_messages: monitor.last_messages,
        rendered_chars: monitor.rendered_chars,
        failures,
    })
}

struct AgentOutcome {
    session_id: Uuid,
    elapsed: Duration,
    result: Result<String, String>,
}

struct MonitorReport {
    samples: Vec<Duration>,
    last_sessions: usize,
    last_messages: u64,
    rendered_chars: u64,
}

/// Mirrors the app's refresh loop: list sessions, reload every running session,
/// and prepare visible transcript text for rendering.
fn monitor_refreshes(
    db_path: &Path,
    interval: Duration,
    stop: &AtomicBool,
) -> Result<MonitorReport, String> {
    let store = SessionStore::open(db_path)
        .map_err(|err| format!("monitor failed to open store: {err}"))?;
    let mut samples = Vec::new();

    loop {
        let started = Instant::now();
        let sessions = store
            .list_sessions()
            .map_err(|err| format!("monitor failed to list sessions: {err}"))?;
        let mut messages = 0u64;
        let mut chars = 0u64;
        for session in &sessions {
            let loaded = store
                .load_messages(session.id)
                .map_err(|err| format!("monitor failed to load messages: {err}"))?;
            messages += loaded.len() as u64;
            for message in visible_messages(&loaded) {
                chars += render_message(message).chars().count() as u64;
            }
        }
        let elapsed = started.elapsed();
        samples.push(elapsed);
        let last_sessions = sessions.len();
        let last_messages = messages;
        let rendered_chars = chars;

        if stop.load(Ordering::Acquire) {
            return Ok(MonitorReport {
                samples,
                last_sessions,
                last_messages,
                rendered_chars,
            });
        }
        thread::sleep(interval);
    }
}

fn latency_stats(samples: &[Duration]) -> (Duration, Duration, Duration) {
    if samples.is_empty() {
        return (Duration::ZERO, Duration::ZERO, Duration::ZERO);
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let percentile = |p: usize| {
        let index = (sorted.len().saturating_sub(1) * p) / 100;
        sorted[index]
    };
    let max = sorted[sorted.len() - 1];
    (percentile(50), percentile(95), max)
}

fn cleanup_dir(path: &Path) {
    for suffix in ["", "-wal", "-shm"] {
        let mut sidecar = path.join("store.db").into_os_string();
        sidecar.push(suffix);
        let _ = fs::remove_file(sidecar);
    }
    let _ = fs::remove_file(path.join("genkai.json"));
    let _ = fs::remove_dir_all(path);
}

struct MockServer {
    addr: SocketAddr,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
    handler_errors: Arc<Mutex<Vec<String>>>,
}

impl MockServer {
    fn start(response_delay: Duration) -> Result<Self, String> {
        let listener =
            TcpListener::bind("127.0.0.1:0").map_err(|err| format!("bind mock server: {err}"))?;
        listener
            .set_nonblocking(true)
            .map_err(|err| format!("set mock server nonblocking: {err}"))?;
        let addr = listener
            .local_addr()
            .map_err(|err| format!("mock server local_addr: {err}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = stop.clone();
        let handler_errors = Arc::new(Mutex::new(Vec::new()));
        let thread_errors = handler_errors.clone();
        let handle = thread::spawn(move || {
            let mut handlers = Vec::new();
            while !thread_stop.load(Ordering::Acquire) {
                match listener.accept() {
                    Ok((stream, _)) => {
                        let errors = thread_errors.clone();
                        handlers.push(thread::spawn(move || {
                            if let Err(err) = handle_connection(stream, response_delay) {
                                if let Ok(mut errors) = errors.lock() {
                                    errors.push(err);
                                }
                            }
                        }));
                    }
                    Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(1));
                    }
                    Err(err) => {
                        if let Ok(mut errors) = thread_errors.lock() {
                            errors.push(format!("accept failed: {err}"));
                        }
                        break;
                    }
                }
            }
            for handler in handlers {
                let _ = handler.join();
            }
        });
        Ok(Self {
            addr,
            stop,
            handle: Some(handle),
            handler_errors,
        })
    }

    fn shutdown(mut self) -> Result<(), String> {
        self.stop.store(true, Ordering::Release);
        if let Some(handle) = self.handle.take() {
            handle
                .join()
                .map_err(|_| "mock server thread panicked".to_string())?;
        }
        let errors = self
            .handler_errors
            .lock()
            .map_err(|_| "mock server error lock poisoned".to_string())?;
        if errors.is_empty() {
            Ok(())
        } else {
            Err(format!("mock server errors: {}", errors.join("; ")))
        }
    }
}

fn handle_connection(mut stream: TcpStream, response_delay: Duration) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .map_err(|err| format!("set read timeout: {err}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(10)))
        .map_err(|err| format!("set write timeout: {err}"))?;

    let request = read_http_request(&mut stream)?;
    if request.is_empty() {
        return Ok(());
    }
    let _ = request;
    thread::sleep(response_delay);

    let body = json!({
        "id": "perf-completion",
        "object": "chat.completion",
        "choices": [{
            "index": 0,
            "message": {
                "role": "assistant",
                "content": "done"
            },
            "finish_reason": "stop"
        }]
    })
    .to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    stream
        .write_all(response.as_bytes())
        .map_err(|err| format!("write response: {err}"))?;
    stream
        .flush()
        .map_err(|err| format!("flush response: {err}"))
}

fn read_http_request(stream: &mut TcpStream) -> Result<Vec<u8>, String> {
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let read = stream
            .read(&mut buffer)
            .map_err(|err| format!("read request: {err}"))?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&buffer[..read]);
        if let Some(headers_end) = find_headers_end(&data) {
            let headers = String::from_utf8_lossy(&data[..headers_end]);
            let content_length = headers
                .lines()
                .find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                })
                .unwrap_or(0);
            let body_start = headers_end + 4;
            if data.len() >= body_start + content_length {
                break;
            }
        }
    }
    Ok(data)
}

fn find_headers_end(data: &[u8]) -> Option<usize> {
    data.windows(4).position(|window| window == b"\r\n\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_running_agents_performance() {
        let report = run(PerfConfig {
            agents: 64,
            response_delay: Duration::from_millis(20),
            refresh_interval: Duration::from_millis(10),
            timeout: Duration::from_secs(60),
        })
        .expect("performance run should complete");
        println!("{}", report.summary());
        if let Err(err) = report.within_budget() {
            panic!("performance budget failed: {err}\n{}", report.summary());
        }
    }
}
