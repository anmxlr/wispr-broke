use crate::preferences::CleanupMode;
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    ffi::c_void,
    net::{Ipv4Addr, TcpListener},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Networking::WinHttp::*,
        Security::Cryptography::{BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom},
        System::Threading::CREATE_NO_WINDOW,
    },
    core::{Error, PCWSTR, w},
};

#[derive(Clone, Default, PartialEq, Eq)]
pub struct Enhancer {
    pub model: PathBuf,
    pub server: PathBuf,
    pub mode: CleanupMode,
    pub cpu_server: Option<PathBuf>,
}

const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;
const STOP_TOKENS: [&str; 8] = [
    "<|im_end|>",
    "<|endoftext|>",
    "<|end|>",
    "</s>",
    "\n\n",
    "<|user|>",
    "<|assistant|>",
    "<|im_start|>",
];

impl Enhancer {
    pub fn configured(settings: &crate::settings::Settings) -> Self {
        let mode = settings.preferences.cleanup_mode;
        let cpu_server = crate::models::runtime::installed(&settings.root, "cpu");
        let mut server = settings.llama_server.clone();
        // A custom executable remains usable in any mode. Prefer the managed
        // Vulkan worker when Auto was saved before the GPU download.
        if mode != CleanupMode::Cpu
            && cpu_server.as_ref() == Some(&server)
            && let Some(gpu) = crate::models::runtime::installed(&settings.root, "gpu")
        {
            server = gpu;
        }
        Self {
            model: settings.enhancer_model.clone(),
            server,
            mode,
            cpu_server,
        }
    }

    fn cpu(&self) -> Self {
        Self {
            server: self
                .cpu_server
                .clone()
                .unwrap_or_else(|| self.server.clone()),
            mode: CleanupMode::Cpu,
            ..self.clone()
        }
    }

    pub fn run(&self, raw: &str, preview: impl FnMut(&str)) -> Result<String> {
        self.start()?.run(raw, preview)
    }

    fn start(&self) -> Result<Ready> {
        crate::settings::validate_file(&self.model, "gguf", "Enhancement model")?;

        // Identifying a large GGUF can take as long as loading it. The server
        // needs the verified prompt format only when the first request runs.
        thread::scope(|scope| {
            let format = scope.spawn(|| crate::models::cleanup_prompt_format(&self.model));
            let try_gpu = || -> Result<_> {
                crate::settings::validate_file(&self.server, "exe", "llama-server")?;
                ensure!(
                    crate::models::runtime::gpu_available(&self.server)?,
                    "GPU unavailable. Download the GPU engine or choose Automatic."
                );
                self.start_server(true)
            };
            let (worker, gpu) = match self.mode {
                CleanupMode::Cpu => (self.start_server(false)?, false),
                CleanupMode::Gpu => (try_gpu()?, true),
                CleanupMode::Auto if self.cpu_server.as_ref() == Some(&self.server) => {
                    (self.start_server(false)?, false)
                }
                CleanupMode::Auto => match try_gpu() {
                    Ok(worker) => (worker, true),
                    Err(_) => (self.cpu().start_server(false)?, false),
                },
            };
            let (server, port, key) = worker;
            let prompt_format = format
                .join()
                .map_err(|_| anyhow::anyhow!("Model identification failed."))??;
            Ok(Ready {
                gpu,
                server,
                port,
                key,
                prompt_format,
            })
        })
    }

    fn start_server(&self, gpu: bool) -> Result<(Server, u16, String)> {
        crate::settings::validate_file(&self.server, "exe", "llama-server")?;
        let mut nonce = [0u8; 24];
        unsafe { BCryptGenRandom(None, &mut nonce, BCRYPT_USE_SYSTEM_PREFERRED_RNG).ok()? };
        let key = nonce
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let port = TcpListener::bind((LOCAL, 0))?.local_addr()?.port();
        let thread_count = thread::available_parallelism()
            .map_or(4, |count| count.get().saturating_sub(1).clamp(2, 8));
        let job = crate::child::Job::new()?;
        let mut child = Command::new(&self.server)
            .current_dir(self.server.parent().context("Invalid llama-server path.")?)
            .args([
                "--host",
                "127.0.0.1",
                "--port",
                &port.to_string(),
                "--api-key",
                &key,
            ])
            .args(if gpu {
                &["--n-gpu-layers", "99"][..]
            } else {
                &["--device", "none", "--n-gpu-layers", "0"][..]
            })
            .arg("--model")
            .arg(&self.model)
            .args([
                "--ctx-size",
                "2048",
                "--parallel",
                "1",
                "--threads",
                &thread_count.to_string(),
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW.0)
            .spawn()
            .context("Could not start the selected llama-server.")?;
        job.attach(&mut child)?;
        let mut server = Server(child, job);
        let deadline = Instant::now() + Duration::from_secs(45);
        loop {
            if let Some(status) = server.0.try_wait()? {
                bail!("The local enhancement engine exited ({status}).");
            }
            if matches!(
                request(port, &key, w!("GET"), w!("/health"), &[], 450, |_| Ok(())),
                Ok(200)
            ) {
                break;
            }
            ensure!(
                Instant::now() < deadline,
                "The local enhancement model took too long to load."
            );
            thread::sleep(Duration::from_millis(25));
        }
        Ok((server, port, key))
    }
}

struct Ready {
    gpu: bool,
    prompt_format: crate::models::CleanupPrompt,
    server: Server,
    port: u16,
    key: String,
}

// Keep one line per request: a blank line is a model stop sequence.
// Reserve room for the generated text in the server's 2048-token context.
const CHUNK_BYTES: usize = 768;
const RETRY_BYTES: usize = 240;

#[derive(Debug)]
struct Rejected(&'static str);

impl std::fmt::Display for Rejected {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Rejected {}

fn next_piece(text: &str, retry: bool) -> &str {
    let limit = if retry { RETRY_BYTES } else { CHUNK_BYTES };
    let head = &text[..text.floor_char_boundary(limit.min(text.len()))];
    let line = head.split(['\r', '\n']).next().unwrap_or_default();
    if retry {
        // Similar sentences in lists can be collapsed into one by the model.
        if let Some((i, _)) = line.char_indices().find(|&(i, ch)| {
            ch.is_whitespace() && line[..i].ends_with(['.', '?', '!', ';', '\u{0964}'])
        }) {
            return &line[..i];
        }
    }
    if line.len() < head.len() || text.len() <= limit {
        return line.trim_end();
    }
    let end = line
        .char_indices()
        .rev()
        .filter(|(i, ch)| *i > 0 && ch.is_whitespace())
        .map(|(i, _)| i)
        .find(|&i| i >= limit / 3 && line[..i].ends_with(['.', '?', '!', ';', '\u{0964}']))
        .or_else(|| line.rfind(char::is_whitespace));
    // Don't cut a URL or identifier in half.
    let end = end
        .or_else(|| text.find(char::is_whitespace))
        .unwrap_or(text.len());
    text[..end].trim_end()
}

fn rewrite(
    raw: &str,
    mut preview: impl FnMut(&str),
    mut generate: impl FnMut(&str, bool, &mut dyn FnMut(&str)) -> Result<String>,
) -> Result<String> {
    let mut output = String::with_capacity(raw.len());
    let mut rest = raw;
    let mut retry_left: usize = 0;
    while !rest.is_empty() {
        let trimmed = rest.trim_start();
        let spaces = rest.len() - trimmed.len();
        output.push_str(&rest[..spaces]);
        rest = trimmed;
        retry_left = retry_left.saturating_sub(spaces);
        if rest.is_empty() {
            break;
        }
        let retry = retry_left > 0;
        let pending = if retry { &rest[..retry_left] } else { rest };
        let piece = next_piece(pending, retry);
        if piece.len() > CHUNK_BYTES || !piece.contains(char::is_alphanumeric) {
            output.push_str(piece);
        } else {
            let result = generate(piece, retry, &mut |partial| {
                if output.is_empty() {
                    preview(partial);
                } else {
                    preview(&format!("{output}{partial}"));
                }
            });
            match result {
                Ok(cleaned) => output.push_str(&cleaned),
                Err(err) if !retry && err.is::<Rejected>() => {
                    retry_left = piece.len();
                    continue;
                }
                Err(err) => return Err(err),
            }
        }
        rest = &rest[piece.len()..];
        retry_left = retry_left.saturating_sub(piece.len());
    }
    ensure!(!output.trim().is_empty(), "No text available");
    preview(&output);
    Ok(output)
}

impl Ready {
    fn run(&mut self, raw: &str, mut preview: impl FnMut(&str)) -> Result<String> {
        rewrite(raw, &mut preview, |part, retry, publish| {
            self.generate(part, retry, publish, || false)
        })
    }

    fn generate(
        &mut self,
        raw: &str,
        retry: bool,
        mut preview: impl FnMut(&str),
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<String> {
        let body = serde_json::to_vec(&json!({
            "prompt": self.prompt_format.format(raw),
            "stream": true,
            "cache_prompt": false,
            "temperature": if retry { 0.0 } else { 0.1 },
            "repeat_penalty": if retry { 1.0 } else { 1.15 },
            "n_predict": 512,
            "stop": STOP_TOKENS,
        }))?;
        let mut stream = CompletionStream::default();
        let mut last_preview: Option<Instant> = None;
        let status = request(
            self.port,
            &self.key,
            w!("POST"),
            w!("/completion"),
            &body,
            45_000,
            |chunk| {
                ensure!(!cancelled(), "Preview changed.");
                stream.feed(chunk, &mut |text| {
                    if last_preview.is_none_or(|at| at.elapsed() >= Duration::from_millis(33)) {
                        let text = clean_reply(text);
                        if !text.trim().is_empty() {
                            preview(text.trim_start());
                            last_preview = Some(Instant::now());
                        }
                    }
                })
            },
        )?;
        ensure!(
            status == 200,
            "The local enhancement engine returned HTTP {status}."
        );
        stream.finish(raw)
    }
}

// One tentative rewrite per recording. Dropping the sender invalidates a
// superseded draft, including a request already streaming from llama-server.
type PreviewCallback = Box<dyn FnMut(&str) + Send>;
struct Draft {
    raw: String,
    confirm: mpsc::Sender<PreviewCallback>,
    result: mpsc::Receiver<Result<String>>,
}

#[derive(Clone, Default)]
pub struct Lookahead(std::sync::Arc<std::sync::Mutex<Option<Draft>>>);

impl Lookahead {
    pub fn update(&self, service: &Service, config: &Enhancer, raw: String) {
        let Ok(mut slot) = self.0.lock() else { return };
        if slot.as_ref().is_some_and(|draft| draft.raw == raw) {
            return;
        }
        *slot = None;
        // Bound speculative work on long recordings.
        if raw.trim().is_empty()
            || raw.len() > 512
            || raw != raw.trim()
            || raw.contains(['\r', '\n'])
        {
            return;
        }
        let (confirm, gate) = mpsc::channel::<PreviewCallback>();
        let (output, result) = mpsc::channel();
        let config = config.clone();
        let input = raw.clone();
        let task = move |cached: &mut Option<(Enhancer, Ready)>| {
            let Some((loaded, ready)) = cached else {
                return;
            };
            if loaded != &config {
                return;
            }
            // Confirmation skips the debounce. No draft can publish text until
            // recognition has finalized and the expanded input matches exactly.
            let confirmed = match gate.recv_timeout(Duration::from_millis(300)) {
                Ok(callback) => Some(callback),
                Err(mpsc::RecvTimeoutError::Timeout) => None,
                Err(mpsc::RecvTimeoutError::Disconnected) => return,
            };
            let callback = std::cell::RefCell::new(confirmed);
            let res = ready.generate(
                &input,
                false,
                |text| {
                    if let Some(preview) = callback.borrow_mut().as_mut() {
                        preview(text);
                    }
                },
                || {
                    if callback.borrow().is_some() {
                        return false;
                    }
                    match gate.try_recv() {
                        Ok(preview) => {
                            *callback.borrow_mut() = Some(preview);
                            false
                        }
                        Err(mpsc::TryRecvError::Empty) => false,
                        Err(mpsc::TryRecvError::Disconnected) => true,
                    }
                },
            );
            let _ = output.send(res);
        };
        if service.tasks.send(Box::new(task)).is_ok() {
            *slot = Some(Draft {
                raw,
                confirm,
                result,
            });
        }
    }

    pub fn finish(&self, raw: &str, preview: impl FnMut(&str) + Send + 'static) -> Option<String> {
        let draft = self.0.lock().ok()?.take()?;
        if draft.raw != raw {
            return None;
        }
        let _ = draft.confirm.send(Box::new(preview));
        draft.result.recv().ok()?.ok()
    }
}

type CleanupTask = Box<dyn FnOnce(&mut Option<(Enhancer, Ready)>) + Send>;

#[derive(Clone)]
pub struct Service {
    tasks: std::sync::mpsc::Sender<CleanupTask>,
    idle_seconds: std::sync::Arc<std::sync::atomic::AtomicU64>,
}

impl Service {
    pub fn start() -> Result<Self> {
        let (tasks, receiver) = std::sync::mpsc::channel::<CleanupTask>();
        let idle_seconds = std::sync::Arc::new(std::sync::atomic::AtomicU64::new(0));
        let idle = idle_seconds.clone();
        thread::Builder::new()
            .name("cleanup-engine".into())
            .spawn(move || {
                let mut cached = None;
                let mut last_use = Instant::now();
                loop {
                    match receiver.recv_timeout(Duration::from_secs(1)) {
                        Ok(task) => {
                            task(&mut cached);
                            last_use = Instant::now();
                        }
                        Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                            let seconds = idle.load(std::sync::atomic::Ordering::Relaxed);
                            if seconds > 0 && last_use.elapsed().as_secs() >= seconds {
                                cached = None;
                            }
                        }
                    }
                }
            })?;
        Ok(Self {
            tasks,
            idle_seconds,
        })
    }

    pub fn set_idle_minutes(&self, minutes: u32) {
        self.idle_seconds.store(
            u64::from(minutes) * 60,
            std::sync::atomic::Ordering::Relaxed,
        );
    }

    pub fn warm(&self, enhancer: Enhancer) {
        let _ = self.tasks.send(Box::new(move |cached| {
            if enhancer.model.is_file() && enhancer.server.is_file() {
                let _ = prepare(cached, &enhancer);
            } else {
                *cached = None;
            }
        }));
    }

    pub fn run(
        &self,
        enhancer: Enhancer,
        raw: String,
        mut preview: impl FnMut(&str) + Send + 'static,
    ) -> Result<String> {
        let (sender, receiver) = std::sync::mpsc::channel();
        self.tasks
            .send(Box::new(move |cached| {
                let result =
                    prepare(cached, &enhancer).and_then(|ready| ready.run(&raw, &mut preview));
                // A rejected completion is a content problem. Keep the warm
                // server. A broken connection gets one fresh process instead.
                let result = match result {
                    Err(err) if cached.is_some() && !err.is::<Rejected>() => {
                        let fallback = enhancer.mode == CleanupMode::Auto
                            && cached.as_ref().is_some_and(|(_, ready)| ready.gpu);
                        *cached = None;
                        let recovered = (|| {
                            if fallback {
                                // Retain the CPU worker for this automatic session.
                                *cached = Some((enhancer.clone(), enhancer.cpu().start()?));
                            }
                            prepare(cached, &enhancer)?.run(&raw, preview)
                        })();
                        if recovered.as_ref().is_err_and(|err| !err.is::<Rejected>()) {
                            *cached = None;
                        }
                        recovered
                    }
                    result => result,
                };
                let _ = sender.send(result);
            }))
            .map_err(|_| anyhow::anyhow!("Cleanup service stopped."))?;
        receiver.recv().context("Cleanup service stopped.")?
    }
}

fn prepare<'a>(
    cached: &'a mut Option<(Enhancer, Ready)>,
    enhancer: &Enhancer,
) -> Result<&'a mut Ready> {
    let reuse = match cached.as_mut() {
        Some((config, ready)) if config == enhancer => ready.server.0.try_wait()?.is_none(),
        _ => false,
    };
    if !reuse {
        *cached = None;
        *cached = Some((enhancer.clone(), enhancer.start()?));
    }
    Ok(&mut cached.as_mut().expect("prepared cleanup engine").1)
}

#[derive(Default)]
struct CompletionStream {
    line: Vec<u8>,
    reply: String,
    stopped: bool,
}

impl CompletionStream {
    fn feed(&mut self, chunk: &[u8], preview: &mut impl FnMut(&str)) -> Result<()> {
        for part in chunk.split_inclusive(|&byte| byte == b'\n') {
            self.line.extend_from_slice(part);
            if !part.ends_with(b"\n") {
                continue;
            }
            if let Some(data) = self.line.strip_prefix(b"data:") {
                let data = data.trim_ascii();
                if !data.is_empty() && data != b"[DONE]" {
                    let event: Value = serde_json::from_slice(data)?;
                    ensure!(
                        event["stop_type"] != "limit"
                            && event["stopped_limit"] != true
                            && event["truncated"] != true,
                        Rejected("The enhancement was cut short.")
                    );
                    let content = event["content"]
                        .as_str()
                        .context("Invalid cleanup stream event.")?;
                    if !content.is_empty() {
                        self.reply.push_str(content);
                        preview(&self.reply);
                    }
                    self.stopped |= event["stop"] == true;
                }
            }
            self.line.clear();
        }
        Ok(())
    }

    fn finish(self, raw: &str) -> Result<String> {
        ensure!(self.stopped, "The local cleanup stream ended early.");
        usable_reply(raw, &self.reply)
            .context(Rejected("The local model returned an unusable rewrite."))
    }
}

struct Server(Child, #[allow(dead_code)] crate::child::Job);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn clean_reply(reply: &str) -> String {
    STOP_TOKENS
        .iter()
        .filter(|&&token| token != "\n\n")
        .fold(reply.to_owned(), |text, token| text.replace(token, ""))
}

fn usable_reply(raw: &str, reply: &str) -> Option<String> {
    let cleaned = clean_reply(reply);
    let cleaned = cleaned.trim();
    let original = raw.chars().count();
    let rewritten = cleaned.chars().count();
    if rewritten == 0 || rewritten * 5 < original * 2 || rewritten * 5 > original * 11 + 200 {
        return None;
    }
    Some(cleaned.to_owned())
}

struct HttpHandle(*mut c_void);

impl HttpHandle {
    fn new(handle: *mut c_void) -> Result<Self> {
        if handle.is_null() {
            return Err(Error::from_win32().into());
        }
        Ok(Self(handle))
    }
}

impl Drop for HttpHandle {
    fn drop(&mut self) {
        let _ = unsafe { WinHttpCloseHandle(self.0) };
    }
}

fn request(
    port: u16,
    key: &str,
    method: PCWSTR,
    route: PCWSTR,
    body: &[u8],
    timeout: i32,
    mut on_chunk: impl FnMut(&[u8]) -> Result<()>,
) -> Result<u32> {
    unsafe {
        let session = HttpHandle::new(WinHttpOpen(
            w!("Wispr Broke"),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            None,
            None,
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 500, 500, timeout, timeout)?;
        let connection = HttpHandle::new(WinHttpConnect(session.0, w!("127.0.0.1"), port, 0))?;
        let request = HttpHandle::new(WinHttpOpenRequest(
            connection.0,
            method,
            route,
            None,
            None,
            std::ptr::null(),
            WINHTTP_OPEN_REQUEST_FLAGS(0),
        ))?;
        let disabled = WINHTTP_DISABLE_REDIRECTS;
        WinHttpSetOption(
            Some(request.0),
            WINHTTP_OPTION_DISABLE_FEATURE,
            Some(&disabled.to_le_bytes()),
        )?;
        let headers = format!("Content-Type: application/json\r\nAuthorization: Bearer {key}\r\n")
            .encode_utf16()
            .collect::<Vec<_>>();
        let payload = (!body.is_empty()).then(|| body.as_ptr().cast());
        WinHttpSendRequest(
            request.0,
            Some(&headers),
            payload,
            body.len() as u32,
            body.len() as u32,
            0,
        )?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut())?;
        let mut status = 0u32;
        let mut size = 4;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            None,
            Some((&mut status as *mut u32).cast()),
            &mut size,
            std::ptr::null_mut(),
        )?;
        if status != 200 {
            return Ok(status);
        }
        let mut received = 0usize;
        let mut buffer = [0u8; 4096];
        loop {
            // Query the readable size so a short SSE event is delivered without waiting for
            // WinHttpReadData to fill the whole buffer.
            let mut available = 0;
            WinHttpQueryDataAvailable(request.0, &mut available)?;
            let mut read = 0;
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast(),
                available.clamp(1, buffer.len() as u32),
                &mut read,
            )?;
            if read == 0 {
                break;
            }
            received += read as usize;
            ensure!(
                received <= 1024 * 1024,
                "Local engine response was too large."
            );
            on_chunk(&buffer[..read as usize])?;
        }
        Ok(status)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_preserves_layout_and_completed_lines() {
        let raw = "  first line  \r\n\r\n\tsecond line\n";
        let mut calls = Vec::new();
        let mut previews = Vec::new();
        let text = rewrite(
            raw,
            |s| previews.push(s.to_owned()),
            |part, retry, send| {
                calls.push((part.to_owned(), retry));
                if part == "second line" && !retry {
                    return Err(Rejected("empty").into());
                }
                let cleaned = part.to_uppercase();
                send(&cleaned);
                Ok(cleaned)
            },
        )
        .unwrap();
        assert_eq!(text, raw.to_uppercase());
        assert_eq!(calls.len(), 3);
        assert_eq!(calls[2], ("second line".to_owned(), true));
        assert_eq!(previews.last(), Some(&text));
    }

    #[test]
    fn recovery_splits_long_unicode_input_without_losing_text() {
        let raw = "hello \u{0928}\u{092e}\u{0938}\u{094d}\u{0924}\u{0947} world.  ".repeat(150);
        let mut retries = 0;
        let text = rewrite(
            &raw,
            |_| {},
            |part, retry, _| {
                assert!(!part.is_empty() && part.len() <= CHUNK_BYTES);
                if !retry {
                    return Err(Rejected("limit").into());
                }
                retries += 1;
                assert!(part.len() <= RETRY_BYTES);
                Ok(part.to_owned())
            },
        )
        .unwrap();
        assert_eq!(text, raw);
        assert!(retries > 4);
    }

    #[test]
    fn retry_separates_even_short_numbered_sentences() {
        let raw = "Review item 1. Review item 2. Review item 3.";
        let result = rewrite(
            raw,
            |_| {},
            |part, retry, _| {
                if !retry {
                    return Err(Rejected("condensed").into());
                }
                assert_eq!(part.matches("Review").count(), 1);
                Ok(part.to_owned())
            },
        )
        .unwrap();
        assert_eq!(result, raw);
    }

    #[test]
    fn repeated_rejection_never_returns_partial_text() {
        let mut calls = 0;
        let result = rewrite(
            "first\nsecond",
            |_| {},
            |part, _, _| {
                calls += 1;
                if part == "first" {
                    return Ok("First.".into());
                }
                let stream = CompletionStream {
                    stopped: true,
                    ..Default::default()
                };
                stream.finish(part)
            },
        );
        assert!(result.unwrap_err().is::<Rejected>());
        assert_eq!(calls, 3);
    }

    #[test]
    #[ignore = "Requires both downloaded runtimes, a Vulkan GPU and the 230M model"]
    fn cleanup_mode_switch_and_recovery() {
        let path = |name| PathBuf::from(std::env::var_os(name).unwrap());
        let mut config = Enhancer {
            server: path("TEST_GPU_SERVER"),
            cpu_server: Some(path("TEST_CPU_SERVER")),
            model: path("TEST_CLEANUP_MODEL"),
            mode: CleanupMode::Auto,
        };
        let service = Service::start().unwrap();
        let check = |config: &Enhancer, gpu: bool, interrupt: bool| {
            let text = service
                .run(
                    config.clone(),
                    "please move our meeting to friday".into(),
                    |_| {},
                )
                .unwrap();
            assert!(text.to_lowercase().contains("friday"));
            let (tx, rx) = mpsc::channel();
            service
                .tasks
                .send(Box::new(move |cached| {
                    let worker = &mut cached.as_mut().unwrap().1;
                    if interrupt {
                        worker.port = 0;
                    }
                    tx.send(worker.gpu).unwrap();
                }))
                .unwrap();
            assert_eq!(rx.recv().unwrap(), gpu);
        };
        check(&config, true, true);
        check(&config, false, false);
        config.mode = CleanupMode::Gpu;
        check(&config, true, false);
        config.mode = CleanupMode::Cpu;
        config.server = config.cpu_server.clone().unwrap();
        check(&config, false, false);
        config.mode = CleanupMode::Auto;
        config.server = config.model.with_file_name("missing-gpu.exe");
        check(&config, false, false);
    }

    #[test]
    #[ignore = "Requires the locally configured cleanup model and llama-server"]
    fn local_cleanup_paragraphs_and_long_selection() {
        let settings = crate::settings::Settings::load().unwrap();
        let mut ready = Enhancer::configured(&settings).start().unwrap();
        let raw = "  um please move the meeting to friday\r\n\r\n\tand send a copy to alex  \n";
        let cleaned = ready.run(raw, |_| {}).unwrap();
        assert!(
            cleaned.starts_with("  ")
                && cleaned.contains("\r\n\r\n\t")
                && cleaned.ends_with("  \n")
        );
        assert!(cleaned.to_lowercase().contains("friday"));
        assert!(cleaned.to_lowercase().contains("alex"));
        let long = (1..=35)
            .map(|n| format!("Please review item {n} before the next planning meeting. "))
            .collect::<String>();
        let cleaned = ready.run(&long, |_| {}).unwrap();
        assert!(cleaned.contains("35"), "{cleaned}");
    }

    #[test]
    #[ignore = "Requires the locally configured cleanup model and llama-server"]
    fn local_cleanup_recovers_broken_connection() {
        let settings = crate::settings::Settings::load().unwrap();
        let enhancer = Enhancer::configured(&settings);
        let service = Service::start().unwrap();
        service.warm(enhancer.clone());
        let (tx, rx) = mpsc::channel();
        service
            .tasks
            .send(Box::new(move |cached| {
                let ready = &mut cached.as_mut().unwrap().1;
                ready.port = 0;
                tx.send(ready.server.0.id()).unwrap();
            }))
            .unwrap();
        let old = rx.recv().unwrap();
        let cleaned = service
            .run(
                enhancer,
                "please schedule our call on friday".into(),
                |_| {},
            )
            .unwrap();
        assert!(cleaned.to_lowercase().contains("friday"));
        let (tx, rx) = mpsc::channel();
        service
            .tasks
            .send(Box::new(move |cached| {
                tx.send(cached.as_ref().unwrap().1.server.0.id()).unwrap();
            }))
            .unwrap();
        assert_ne!(old, rx.recv().unwrap());
    }

    #[test]
    fn speculative_cleanup_only_accepts_an_exact_match_once() {
        for input in ["hello", "Hello", "hello!", "hello ", ""] {
            let lookahead = Lookahead::default();
            let (confirm, gate) = mpsc::channel();
            let (output, result) = mpsc::channel();
            *lookahead.0.lock().unwrap() = Some(Draft {
                raw: "hello".into(),
                confirm,
                result,
            });
            output.send(Ok("Hello!".into())).unwrap();
            let matched = input == "hello";
            assert_eq!(
                lookahead.finish(input, |_| {}),
                matched.then(|| "Hello!".into())
            );
            assert_eq!(gate.try_recv().is_ok(), matched);
            assert!(lookahead.finish(input, |_| {}).is_none());
        }
    }

    #[test]
    #[ignore = "Requires the locally configured cleanup model and llama-server"]
    fn local_cleanup_lookahead() {
        let settings = crate::settings::Settings::load().unwrap();
        let enhancer = Enhancer::configured(&settings);
        let service = Service::start().unwrap();
        let raw = "um we should move the meeting to friday afternoon";
        let normal = service
            .run(enhancer.clone(), raw.to_owned(), |_| {})
            .unwrap();
        assert!(!normal.is_empty());
        let draft = Lookahead::default();
        draft.update(&service, &enhancer, "wrong words".into());
        draft.update(&service, &enhancer, raw.into());
        // A FIFO barrier confirms that this draft has finished before finalization.
        let (tx, rx) = mpsc::channel();
        service
            .tasks
            .send(Box::new(move |_| tx.send(()).unwrap()))
            .unwrap();
        rx.recv_timeout(Duration::from_secs(50)).unwrap();
        let start = Instant::now();
        let done = draft
            .finish(raw, |_| panic!("completed draft replayed"))
            .unwrap();
        eprintln!("Completed draft handoff: {:?}", start.elapsed());
        assert!(!done.is_empty());
        draft.update(&service, &enhancer, raw.into());
        assert!(
            draft
                .finish("different", |_| panic!("stale draft published"))
                .is_none()
        );
        draft.update(&service, &enhancer, raw.into());
        let start = Instant::now();
        assert!(draft.finish(raw, |_| {}).is_some());
        eprintln!("Immediate confirmation: {:?}", start.elapsed());
    }

    #[test]
    #[ignore = "Requires the locally configured cleanup model and llama-server"]
    fn local_cleanup_reuses_server_between_requests() {
        let settings = crate::settings::Settings::load().unwrap();
        let enhancer = Enhancer::configured(&settings);
        let mut cached = None;
        let raw = "um we should move the meeting to friday afternoon";
        let started = Instant::now();
        let ready = prepare(&mut cached, &enhancer).unwrap();
        let pid = ready.server.0.id();
        assert!(!ready.run(raw, |_| {}).unwrap().is_empty());
        eprintln!("Cleanup cold load and generation: {:?}", started.elapsed());
        let ready = prepare(&mut cached, &enhancer).unwrap();
        assert_eq!(ready.server.0.id(), pid);
        for _ in 0..5 {
            let started = Instant::now();
            let mut first = None;
            let result = ready
                .run(raw, |_| {
                    first.get_or_insert_with(|| started.elapsed());
                })
                .unwrap();
            assert!(!result.is_empty());
            eprintln!(
                "Cleanup warm first preview {:?}, total {:?}",
                first.unwrap(),
                started.elapsed()
            );
        }
        ready.server.0.kill().unwrap();
        ready.server.0.wait().unwrap();
        let ready = prepare(&mut cached, &enhancer).unwrap();
        assert_ne!(ready.server.0.id(), pid);
    }

    #[test]
    fn previews_split_stream_events_before_completion() {
        let mut stream = CompletionStream::default();
        let mut previews = Vec::new();
        let events =
            "data: {\"content\":\"Café\",\"stop\":false}\r\n\r\ndata: {\"content\":\" time\"}\n\n";
        for byte in events.as_bytes().chunks(1) {
            stream
                .feed(byte, &mut |text| previews.push(text.to_owned()))
                .unwrap();
        }
        assert_eq!(previews, ["Café", "Café time"]);
        stream
            .feed(b"data: {\"content\":\"\",\"stop\":true}\n\n", &mut |_| {})
            .unwrap();
        assert_eq!(stream.finish("cafe time").unwrap(), "Café time");
    }

    #[test]
    fn interrupted_or_token_limited_cleanup_cannot_be_inserted() {
        for terminal in [
            "",
            "data: {\"content\":\"\",\"stop\":true,\"stop_type\":\"limit\"}\n\n",
        ] {
            let mut stream = CompletionStream::default();
            stream
                .feed(b"data: {\"content\":\"Hello\"}\n\n", &mut |_| {})
                .unwrap();
            let result = stream
                .feed(terminal.as_bytes(), &mut |_| {})
                .and_then(|_| stream.finish("hello"));
            assert!(result.is_err());
        }
    }
}
