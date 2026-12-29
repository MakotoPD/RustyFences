use super::{interface::Field, *};
use std::io::{self, Read};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::process::{Command as Process, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use windows::Win32::System::{JobObjects::*, Threading::CREATE_NO_WINDOW};
use windows::core::PCWSTR;

const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_OUTPUT: usize = 16_384;

pub(super) struct ScriptRun {
    path: PathBuf,
    cancel: Arc<AtomicBool>,
    output: String,
    receiver: Option<mpsc::Receiver<Result<String, String>>>,
    next: Instant,
}

impl Drop for ScriptRun {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl ScriptRun {
    fn new(path: PathBuf) -> Self {
        Self {
            path,
            cancel: Arc::new(AtomicBool::new(false)),
            output: String::new(),
            receiver: None,
            next: Instant::now(),
        }
    }

    fn start(&mut self, interval: u16, now: Instant) {
        if self.receiver.is_some() {
            return;
        }
        let (sender, receiver) = mpsc::channel();
        let path = self.path.clone();
        let cancel = Arc::clone(&self.cancel);
        std::thread::spawn(move || {
            let _ = sender.send(run(&path, &cancel));
        });
        self.next = now + Duration::from_secs(u64::from(interval) * 60);
        self.receiver = Some(receiver);
    }

    fn collect(&mut self) -> bool {
        let Some(result) = self.receiver.as_ref().map(mpsc::Receiver::try_recv) else {
            return false;
        };
        let text = match result {
            Ok(Ok(text)) if text.trim().is_empty() => "The script produced no output.".into(),
            Ok(Ok(text)) => text,
            Ok(Err(error)) => error,
            Err(mpsc::TryRecvError::Disconnected) => "The script worker stopped.".into(),
            Err(mpsc::TryRecvError::Empty) => return false,
        };
        self.receiver = None;
        self.output = text;
        true
    }
}

impl App {
    pub(super) fn configure_script(&mut self, hwnd: HWND, id: Option<&str>) -> Result<(), String> {
        let current = id
            .and_then(|id| self.layout.zone(id))
            .and_then(|zone| match &zone.content {
                ZoneContent::Script {
                    path,
                    interval_minutes,
                } => Some((path, *interval_minutes)),
                _ => None,
            });
        let interval = current.map_or(5, |(_, interval)| interval);
        let file = current.map_or(String::new(), |(path, _)| {
            path.to_string_lossy().into_owned()
        });
        let Some(values) = interface::fields(
            &self.look,
            "Script fence",
            vec![
                Field {
                    label: "Script file",
                    value: file,
                    hint: "Absolute path to a .ps1, .py, .js, .mjs or .exe",
                },
                Field {
                    label: "Refresh interval",
                    value: interval.to_string(),
                    hint: "1–1440 minutes",
                },
            ],
        ) else {
            return Ok(());
        };
        let path = PathBuf::from(values[0].trim());
        if !path.is_absolute()
            || path.parent().is_none()
            || !path.is_file()
            || command(&path).is_none()
        {
            return Err("Choose an existing, supported script using its absolute path.".into());
        }
        let interval_minutes = values[1]
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|interval| (1..=1440).contains(interval))
            .ok_or("Enter a refresh interval from 1 to 1440 minutes.")?;
        if let Some(id) = id {
            let zone = self.layout.zone_mut(id).expect("current script tab");
            zone.content = ZoneContent::Script {
                path,
                interval_minutes,
            };
            self.scripts.remove(id);
            if let Some(index) = self.index(hwnd) {
                self.draw(index);
            }
            self.save()
        } else {
            let title = path
                .file_stem()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned();
            self.new_zone(
                cursor(),
                None,
                ZoneContent::Script {
                    path,
                    interval_minutes,
                },
                Some(title),
                true,
            )
        }
    }

    pub(super) fn start_script(&mut self, id: &str) -> bool {
        let Some(ZoneContent::Script {
            path,
            interval_minutes,
        }) = self.layout.zone(id).map(|zone| &zone.content)
        else {
            return false;
        };
        let state = self
            .scripts
            .entry(id.to_owned())
            .or_insert_with(|| ScriptRun::new(path.clone()));
        state.start(*interval_minutes, Instant::now());
        true
    }

    pub(super) fn tick_scripts(&mut self, now: Instant) -> bool {
        let mut changed = false;
        self.scripts.retain(|id, state| {
            let Some(ZoneContent::Script {
                path,
                interval_minutes,
            }) = self.layout.zone(id).map(|zone| &zone.content)
            else {
                return false;
            };
            if state.path != *path {
                return false;
            }
            changed |= state.collect();
            if now >= state.next {
                state.start(*interval_minutes, now);
            }
            true
        });
        changed
    }

    pub(super) fn script_text(&self, id: &str) -> String {
        let Some(state) = self.scripts.get(id) else {
            return "Use Run script in the fence menu to enable it for this session.".into();
        };
        if state.output.is_empty() {
            return "Running script…".into();
        }
        state.output.clone()
    }
}

fn command(path: &Path) -> Option<Process> {
    let mut process = match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "ps1" => {
            let mut process = Process::new("powershell.exe");
            process.args(["-NoProfile", "-NonInteractive", "-File"]);
            process
        }
        "py" => {
            let mut process = Process::new("py.exe");
            process.arg("-3").env("PYTHONIOENCODING", "utf-8");
            process
        }
        "js" | "mjs" => Process::new("node.exe"),
        "exe" => return Some(Process::new(path)),
        _ => return None,
    };
    process.arg(path);
    Some(process)
}

struct Job(HANDLE);

impl Job {
    fn with_cleanup() -> windows::core::Result<Self> {
        // SAFETY: An anonymous job has no external name or inherited handle.
        let job = Self(unsafe { CreateJobObjectW(None, PCWSTR::null())? });
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        // SAFETY: The job is valid and Windows reads exactly the configured limit structure.
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of_val(&limits) as u32,
            )?;
        }
        Ok(job)
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        // SAFETY: The job has a single owned handle. Closing it terminates its processes.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn run(path: &Path, cancel: &AtomicBool) -> Result<String, String> {
    let mut process = command(path).ok_or("Unsupported script type.")?;
    let job = Job::with_cleanup().map_err(|error| error.to_string())?;
    let parent = path.parent().ok_or("The script must be in a folder.")?;
    let mut child = process
        .current_dir(parent)
        .creation_flags(CREATE_NO_WINDOW.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("Could not start the script. {error}"))?;
    // SAFETY: The child and job handles stay valid for the duration of this call.
    if let Err(error) = unsafe { AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())) } {
        let _ = child.kill();
        let _ = child.wait();
        return Err(format!("Could not manage the script process. {error}"));
    }
    let stdout = read(child.stdout.take().expect("piped standard output"));
    let stderr = read(child.stderr.take().expect("piped standard error"));
    let start = Instant::now();
    let status = loop {
        if cancel.load(Ordering::Relaxed) {
            return Err("Script stopped.".into());
        }
        if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
            break status;
        }
        if start.elapsed() >= TIMEOUT {
            return Err("The script exceeded its 10-second limit.".into());
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    drop(job);
    let text = |reader: mpsc::Receiver<Vec<u8>>| {
        String::from_utf8_lossy(
            &reader
                .recv_timeout(Duration::from_secs(1))
                .unwrap_or_default(),
        )
        .trim_end()
        .to_owned()
    };
    let stdout = text(stdout);
    if status.success() {
        Ok(stdout)
    } else {
        let error = text(stderr);
        Err(format!("Script exited with {status}.\n{error}\n{stdout}"))
    }
}

fn read(mut pipe: impl Read + Send + 'static) -> mpsc::Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = (&mut pipe).take(MAX_OUTPUT as u64).read_to_end(&mut bytes);
        let _ = sender.send(bytes);
        // Drain output beyond the display limit so the child's writes never block on our cap.
        let _ = io::copy(&mut pipe, &mut io::sink());
    });
    receiver
}
