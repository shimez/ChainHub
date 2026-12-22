//! Accept compatible builds from the verified Console signing profile.
mod trust;
use super::*;
use std::{
    fs::File,
    io::Read,
    os::windows::{ffi::OsStrExt, fs::OpenOptionsExt, io::AsRawHandle, process::CommandExt},
    process::{Command, Stdio},
    ptr, thread,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Security::{WinTrust::*, *},
        System::{Services::*, Threading::*},
        UI::Shell::*,
    },
    core::w,
};

const UNTRUSTED: &str = "Tools の配布元・署名・配置または権限を確認できません。公式版とインストール先を確認してください。";
pub(super) const MISSING: &str = "Windows MIDI Services Tools が未導入です。";
const FORMAT_ERROR: &str = "Tools の応答形式または列挙結果を確認できません。";
const FAILED: &str = "Tools の処理失敗・期限超過。変更結果は再確認してください。";
pub(super) const NOT_STARTED: &str =
    "Tools の要求は未発行です。開始前の期限超過・中止または起動失敗です。再確認してください。";
const SERVICE: &str = "Windows MIDI Services または LOOP Transport が未準備です。";
pub(super) fn availability(reason: &str) -> &'static str {
    match reason {
        MISSING => "missing",
        UNTRUSTED | SERVICE | FORMAT_ERROR | FAILED | NOT_STARTED => "unavailable",
        _ => "unknown",
    }
}
pub(super) fn diagnostic(reason: &str) -> Option<&'static str> {
    Some(match reason {
        MISSING => "loopback.missing",
        UNTRUSTED => "loopback.trust",
        SERVICE => "loopback.unavailable",
        FORMAT_ERROR => "loopback.invalid_response",
        FAILED => "loopback.timeout",
        NOT_STARTED => "loopback.not_sent",
        _ => return None,
    })
}

fn trusted() -> Fallible<(PathBuf, Vec<File>)> {
    // Shell resolves the machine folder independently of PATH and environment.
    let mut buf = [0u16; 260];
    unsafe {
        if SHGetFolderPathW(
            ptr::null_mut(),
            CSIDL_PROGRAM_FILES as i32,
            ptr::null_mut(),
            0,
            buf.as_mut_ptr(),
        ) != 0
        {
            return Err(UNTRUSTED);
        }
        let mut token = ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(UNTRUSTED);
        }
        let mut elevation = TOKEN_ELEVATION::default();
        let mut size = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut elevation as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut size,
        );
        CloseHandle(token);
        if ok == 0 || elevation.TokenIsElevated != 0 {
            return Err(UNTRUSTED);
        }
    }
    let mut path = PathBuf::from(
        String::from_utf16(&buf[..buf.iter().position(|x| *x == 0).ok_or(UNTRUSTED)?])
            .map_err(|_| UNTRUSTED)?,
    );
    let mut pins = vec![trust::pin(&path, true)?];
    for part in ["Windows MIDI Services", "Tools"] {
        path.push(part);
        pins.push(trust::pin(&path, true)?);
    }
    path.push("midi.exe");
    let file = trust::pin(&path, false)?;
    verify_image(&file, &path)?;
    pins.push(file);
    Ok((path, pins))
}
fn verify_image(file: &File, path: &Path) -> Fallible<()> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: file.as_raw_handle(),
        ..Default::default()
    };
    let mut trust = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let ok = unsafe {
        let status = WinVerifyTrust(
            ptr::null_mut(),
            &mut action,
            (&mut trust as *mut WINTRUST_DATA).cast(),
        );
        let valid = status == 0 && trust::publisher(trust.hWVTStateData);
        trust.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(
            ptr::null_mut(),
            &mut action,
            (&mut trust as *mut WINTRUST_DATA).cast(),
        );
        valid
    };
    if !ok || !trust::console(&wide) {
        return Err(UNTRUSTED);
    }
    Ok(())
}
fn running() -> bool {
    unsafe {
        let scm = OpenSCManagerW(ptr::null(), ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return false;
        }
        let service = OpenServiceW(scm, w!("midisrv"), SERVICE_QUERY_STATUS);
        CloseServiceHandle(scm);
        if service.is_null() {
            return false;
        }
        let mut status = SERVICE_STATUS::default();
        let ok = QueryServiceStatus(service, &mut status);
        CloseServiceHandle(service);
        ok != 0 && status.dwCurrentState == SERVICE_RUNNING
    }
}
pub(super) struct Tools<'a> {
    path: PathBuf,
    _pin: Vec<File>,
    end: Instant,
    stop: &'a std::sync::atomic::AtomicBool,
}
fn supports(text: &str, command: &str, flags: &[&str]) -> bool {
    let Some((_, usage)) = text.split_once("USAGE:") else {
        return false;
    };
    let Some((syntax, options)) = usage.split_once("OPTIONS:") else {
        return false;
    };
    let syntax = syntax
        .split_once("ARGUMENTS:")
        .map_or(syntax, |(usage, _)| usage);
    if syntax.trim() != command {
        return false;
    }
    let lines = options
        .lines()
        .skip_while(|l| l.trim().is_empty())
        .take_while(|l| l.starts_with(' '))
        .collect::<Vec<_>>();
    flags.iter().all(|flag| {
        lines
            .iter()
            .filter(|line| {
                line.split_whitespace()
                    .take_while(|word| word.starts_with('-'))
                    .any(|word| word.trim_end_matches(',') == *flag)
            })
            .count()
            == 1
    })
}
impl<'a> Tools<'a> {
    pub fn detect(stop: &'a std::sync::atomic::AtomicBool) -> Fallible<Self> {
        let (path, _pin) = trusted()?;
        let tools = Self {
            path,
            _pin,
            end: Instant::now() + Duration::from_secs(35),
            stop,
        };
        if !running() {
            return Err(SERVICE);
        }
        for (cmd, syntax, flags) in [
            (
                ["loopback", "create", "--help"],
                "midi loopback create [OPTIONS]",
                &["--name-a", "--name-b", "--unique-identifier"][..],
            ),
            (
                ["loopback", "remove", "--help"],
                "midi loopback remove [OPTIONS]",
                &["--association-id"][..],
            ),
            (
                ["loopback", "list", "--help"],
                "midi loopback list [OPTIONS]",
                &[][..],
            ),
            (
                ["endpoint", "properties", "--help"],
                "midi endpoint properties [OPTIONS] endpoint-id",
                &["--include-raw", "--verbose"][..],
            ),
            (
                ["enum", "endpoints", "--help"],
                "midi enumerate midi-services-endpoints [OPTIONS]",
                &["--all", "--show-endpoint-id"][..],
            ),
            (
                ["enum", "legacy", "--help"],
                "midi enumerate legacy-winrt-api-endpoints [OPTIONS]",
                &["--include-endpoint-id"][..],
            ),
            (
                ["enum", "sessions", "--help"],
                "midi enumerate active-sessions [OPTIONS]",
                &["--all"][..],
            ),
            (
                ["enum", "transport-plugins", "--help"],
                "midi enumerate transport-plugins [OPTIONS]",
                &["--verbose"][..],
            ),
        ] {
            let text = tools.run(&cmd)?;
            if !supports(&text, syntax, flags) {
                return Err(FORMAT_ERROR);
            }
        }
        let text = tools.run(&["enum", "transport-plugins", "--verbose"])?;
        let mut blocks = text.split("\nLOOP ").skip(1);
        let block = blocks.next().ok_or(SERVICE)?;
        if blocks.next().is_some() {
            return Err(SERVICE);
        }
        let mut fields = block
            .lines()
            .skip(1)
            .take_while(|s| s.trim_start().starts_with('>'));
        if !fields.any(|l| {
            l.split_whitespace()
                .eq([">", "Id", &format!("{{{TRANSPORT}}}")])
        }) || !fields.any(|l| {
            l.split_whitespace()
                .eq([">", "Is", "API", "Creatable", "Yes"])
        }) {
            return Err(SERVICE);
        }
        Ok(tools)
    }
    fn run(&self, args: &[&str]) -> Fallible<String> {
        let live =
            || !self.stop.load(std::sync::atomic::Ordering::Acquire) && Instant::now() < self.end;
        if !live() {
            return Err(NOT_STARTED);
        }
        let mut cmd = Command::new(&self.path);
        cmd.current_dir(self.path.parent().unwrap())
            .args(args)
            .creation_flags(CREATE_NO_WINDOW);
        capture(cmd, live)
    }
}

fn capture(mut cmd: Command, live: impl Fn() -> bool) -> Fallible<String> {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut child = cmd
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| NOT_STARTED)?;
    let (tx, rx) = std::sync::mpsc::channel();
    let drain = |mut pipe: Box<dyn Read + Send>, limit| {
        let tx = tx.clone();
        thread::Builder::new()
            .spawn(move || {
                let mut bytes = Vec::new();
                let ok = pipe
                    .by_ref()
                    .take(limit + 1)
                    .read_to_end(&mut bytes)
                    .is_ok()
                    && bytes.len() as u64 <= limit;
                let _ = tx.send((limit, ok, bytes));
            })
            .is_ok()
    };
    let started = drain(Box::new(child.stdout.take().unwrap()), 1 << 20)
        && drain(Box::new(child.stderr.take().unwrap()), 0);
    drop(tx);
    let result = (|| {
        let mut output = None;
        let mut count = 0;
        while started && live() && Instant::now() < deadline {
            while let Ok((limit, ok, bytes)) = rx.try_recv() {
                if !ok {
                    return Err(FAILED);
                }
                count += 1;
                if limit != 0 {
                    output = Some(String::from_utf8(bytes).map_err(|_| FORMAT_ERROR)?)
                }
            }
            if count == 2
                && let Some(status) = child.try_wait().map_err(|_| FAILED)?
            {
                if status.success() {
                    return output.ok_or(FAILED);
                }
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        Err(FAILED)
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn table(text: &str) -> Fallible<Vec<(Uuid, String, String)>> {
    let mut lines = text.lines().filter(|l| !l.is_empty());
    if lines.next() != Some("Windows MIDI Services Console") {
        return Err(FORMAT_ERROR);
    }
    match lines.next() {
        Some("There are no loopback endpoints of this kind.") if lines.next().is_none() => {
            return Ok(vec![]);
        }
        Some("MIDI 2.0 Loopback Endpoint Pairs") => (),
        _ => return Err(FORMAT_ERROR),
    }
    let mut rows = vec![];
    let mut header = false;
    while let Some(l) = lines.next() {
        if l.starts_with('╰') && header && !rows.is_empty() && lines.next().is_none() {
            return Ok(rows);
        }
        if l.starts_with(['╭', '├']) {
            continue;
        }
        let fields = l.split('│').map(str::trim).collect::<Vec<_>>();
        match fields.as_slice() {
            ["", "Association Id", "Endpoint A", "Endpoint B", ""] if !header => header = true,
            ["", id, a, b, ""] if header && !a.is_empty() && !b.is_empty() => {
                let id = Uuid::parse_str(id).map_err(|_| FORMAT_ERROR)?;
                if id.is_nil() || rows.iter().any(|(x, _, _)| *x == id) {
                    return Err(FORMAT_ERROR);
                }
                rows.push((id, a.to_string(), b.to_string()))
            }
            _ => return Err(FORMAT_ERROR),
        }
    }
    Err(FORMAT_ERROR)
}
fn value<'a>(text: &'a str, key: &str) -> Fallible<&'a str> {
    let mut parts = text.split(key);
    parts.next();
    let val = parts
        .next()
        .and_then(|x| x.split_whitespace().next())
        .ok_or(FORMAT_ERROR)?;
    if parts.next().is_some() {
        return Err(FORMAT_ERROR);
    }
    Ok(val)
}
fn ump(side: &str) -> String {
    format!(r"\\?\swd#midisrv#midiu_loop_{side}_chainhub#{{e7cce071-3c03-423f-88d3-f1045d02552b}}")
}
fn property(info: &str, index: u32) -> Fallible<&str> {
    let key = format!("{{3f114a6a-11fa-4bd0-9d2c-6b7780cd80ad}} {index}");
    let mut lines = info.lines().map(str::trim);
    let mut found = None;
    while let Some(line) = lines.next() {
        if line == key {
            if found.is_some() {
                return Err(FORMAT_ERROR);
            }
            found = Some(lines.next().ok_or(FORMAT_ERROR)?);
        }
    }
    found.ok_or(FORMAT_ERROR)
}
fn creation(s: &str) -> Fallible<Uuid> {
    let mut lines = s.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next() != Some("Windows MIDI Services Console")
        || lines.next() != Some("Loopback created.")
    {
        return Err(FORMAT_ERROR);
    }
    let mut field = |key: &str| {
        let v = lines
            .next()?
            .strip_prefix("> ")?
            .strip_prefix(key)?
            .strip_prefix(' ')?
            .trim();
        (!v.contains(char::is_whitespace)).then_some(v)
    };
    let id =
        Uuid::parse_str(field("Association Id").ok_or(FORMAT_ERROR)?).map_err(|_| FORMAT_ERROR)?;
    if id.is_nil()
        || !field("Endpoint A").is_some_and(|v| v.eq_ignore_ascii_case(&ump("a")))
        || !field("Endpoint B").is_some_and(|v| v.eq_ignore_ascii_case(&ump("b")))
        || lines.next().is_some()
    {
        return Err(FORMAT_ERROR);
    }
    Ok(id)
}
fn listings(endpoints: &str, ports: &str) -> Fallible<String> {
    let header = |text: &str, title: &str| {
        text.lines()
            .filter(|l| !l.is_empty())
            .take(2)
            .eq(["windows midi services console", title])
            && text.lines().filter(|l| l.starts_with('╰')).count() == 1
    };
    if !header(endpoints, "ump endpoints for windows midi services") {
        return Err(FORMAT_ERROR);
    }
    let id_count = endpoints
        .lines()
        .filter(|l| l.trim_start().starts_with("> id ") && l.contains(r"\\?\swd#midisrv#"))
        .count();
    let mut totals = endpoints.lines().filter_map(|l| {
        l.strip_suffix(" endpoints")
            .or_else(|| l.strip_suffix(" endpoint"))?
            .parse::<usize>()
            .ok()
    });
    if totals.next() != Some(id_count) || totals.next().is_some() || id_count == 0 {
        return Err(FORMAT_ERROR);
    }
    // An empty legacy inventory has no table. Never skip UMP or pair checks.
    const EMPTY: &str = "No MIDI endpoints were found.";
    if ports
        .lines()
        .eq(["", "Windows MIDI Services Console", "", EMPTY])
    {
        return Ok(String::new());
    }
    let ports = ports.to_ascii_lowercase();
    if !header(&ports, "midi 1.0 ports")
        || ports
            .lines()
            .any(|line| line.trim().eq_ignore_ascii_case(EMPTY))
        || !ports.trim_end().lines().last().is_some_and(|l| {
            l.starts_with("note: this list includes only the ports visible to the midi service.")
        })
    {
        return Err(FORMAT_ERROR);
    }
    let directions = ports
        .lines()
        .filter(|l| {
            l.starts_with('│')
                && (l.contains("message source (midi in)")
                    || l.contains("message destination (midi out)"))
        })
        .count();
    let ids = ports
        .lines()
        .filter(|l| l.starts_with(r"│ \\?\swd#mmdevapi#") && l.ends_with('│'))
        .count();
    if ids == 0
        || directions != ids
        || ports.lines().filter(|l| l.starts_with('│')).count() != 1 + ids * 2
    {
        return Err(FORMAT_ERROR);
    }
    Ok(ports)
}
fn sessions(text: &str) -> Fallible<()> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next() != Some("Windows MIDI Services Console")
        || lines.next() != Some("Active Windows MIDI Services Sessions")
    {
        return Err(FORMAT_ERROR);
    }
    let mut session = lines.next().ok_or(FORMAT_ERROR)?;
    if session == "There are no active Windows MIDI Services sessions." && lines.next().is_none() {
        return Ok(());
    }
    loop {
        let pid = session
            .rsplit_once(" [")
            .and_then(|(_, s)| s.strip_suffix(']'))
            .and_then(|s| s.parse::<u32>().ok());
        if pid.is_none()
            || !lines.next().is_some_and(|l| l.starts_with("> Name"))
            || !lines.next().is_some_and(|l| l.starts_with("> Started "))
        {
            return Err(FORMAT_ERROR);
        }
        let count = lines
            .next()
            .and_then(|l| l.strip_prefix("Connected to "))
            .and_then(|s| {
                s.strip_suffix(" endpoints:")
                    .or_else(|| s.strip_suffix(" endpoint:"))
            })
            .and_then(|n| n.parse::<usize>().ok())
            .ok_or(FORMAT_ERROR)?;
        for _ in 0..count {
            let port = lines.next().ok_or(FORMAT_ERROR)?.to_ascii_lowercase();
            if !port.starts_with(r"\\?\swd#")
                || !port
                    .rsplit_once(" x")
                    .is_some_and(|(_, n)| n.parse::<u32>().is_ok())
            {
                return Err(FORMAT_ERROR);
            }
            if port.contains("_chainhub#")
                || port.contains("_chainhub_")
                || port.contains("chainhubinternal")
                || port.contains("chainhubexternal")
            {
                return Err(CONFLICT);
            }
        }
        let Some(next) = lines.next() else {
            return Ok(());
        };
        session = next;
    }
}
impl Backend for Tools<'_> {
    fn inspect(&self, old: Option<Uuid>) -> Fallible<Snapshot> {
        if !running() {
            return Err(SERVICE);
        }
        let rows = table(&self.run(&["loopback", "list"])?)?;
        let endpoints = self
            .run(&["enum", "endpoints", "--all", "--show-endpoint-id"])?
            .to_ascii_lowercase();
        let ports = listings(
            &endpoints,
            &self.run(&["enum", "legacy", "--include-endpoint-id"])?,
        )?;
        let ids = rows.iter().map(|x| x.0).collect::<Vec<_>>();
        let named = rows
            .iter()
            .filter(|(id, a, b)| {
                Some(*id) == old
                    || [a, b]
                        .iter()
                        .any(|n| NAMES.iter().any(|t| n.eq_ignore_ascii_case(t)))
            })
            .collect::<Vec<_>>();
        if named.is_empty() {
            if [&ports, &endpoints].iter().any(|s| {
                s.contains("chainhubinternal")
                    || s.contains("chainhubexternal")
                    || s.contains("_chainhub#")
                    || s.contains("_chainhub_")
            }) {
                return Err(CONFLICT);
            }
            return Ok(Snapshot { ids, pair: None });
        }
        let [(id, a, b)] = named.as_slice() else {
            return Err(CONFLICT);
        };
        if a != NAMES[0] || b != NAMES[1] {
            return Err(CONFLICT);
        }
        for (index, side) in ["a", "b"].into_iter().enumerate() {
            let u = ump(side);
            if endpoints.matches(&u).count() != 1 {
                return Err(CONFLICT);
            }
            let info = self
                .run(&["endpoint", "properties", "--verbose", "--include-raw", &u])?
                .to_ascii_lowercase();
            if !info
                .lines()
                .any(|l| l.split_whitespace().eq([">", "id", &u]))
                || value(&info, "serial number")? != "chainhub"
                || property(&info, 905)? != id.braced().to_string()
                || property(&info, 1)? != format!("{{{TRANSPORT}}}")
            {
                return Err(CONFLICT);
            }
            for input in [true, false] {
                let key = endpoint(index == 0, input).to_ascii_lowercase();
                if ports.matches(&key).count() != 1 || !info.contains(&key) {
                    return Err(CONFLICT);
                }
            }
        }
        Ok(Snapshot {
            ids,
            pair: Some(*id),
        })
    }
    fn create(&self) -> Fallible<Uuid> {
        let s = self.run(&[
            "loopback",
            "create",
            "--name-a",
            NAMES[0],
            "--name-b",
            NAMES[1],
            "--unique-identifier",
            "ChainHub",
        ])?;
        creation(&s)
    }
    fn idle(&self) -> Fallible<()> {
        let text = self.run(&["enum", "sessions", "--all"])?;
        sessions(&text)
    }
    fn remove(&self, id: Uuid) -> Fallible<()> {
        let text = self.run(&["loopback", "remove", "--association-id", &id.to_string()])?;
        if text.trim() != "Windows MIDI Services Console\r\n\r\nLoopback removed."
            && text.trim() != "Windows MIDI Services Console\n\nLoopback removed."
        {
            return Err(FAILED);
        }
        Ok(())
    }
}

#[test]
#[ignore = "Read-only check against installed Windows MIDI Services Tools"]
fn installed_read_only() {
    let stop = AtomicBool::new(false);
    let tools = Tools::detect(&stop).unwrap();
    println!("Boot event: {}", clock().unwrap().1);
    let snapshot = tools.inspect(None).unwrap();
    println!(
        "B01 verified Console profile; pairs={} standard={}",
        snapshot.ids.len(),
        snapshot.pair.is_some()
    );
    tools.idle().unwrap();
    // The sibling tool is legitimately signed, but is not the Console.
    let sibling = tools.path.with_file_name("midi1enum.exe");
    if sibling.is_file() {
        let f = File::open(&sibling).unwrap();
        assert!(verify_image(&f, &sibling).is_err());
    }
}

#[test]
fn u05_u06_unsigned_and_user_writable_images_are_not_candidates() {
    let dir = std::env::temp_dir().join(Uuid::new_v4().to_string());
    fs::create_dir(&dir).unwrap();
    let path = dir.join("midi.exe");
    fs::write(&path, b"not a signed PE").unwrap();
    assert!(verify_image(&File::open(&path).unwrap(), &path).is_err());
    assert!(trust::pin(&path, false).is_err());
    assert!(trust::pin(&dir, true).is_err());
    fs::remove_dir_all(dir).unwrap();
}
#[test]
fn u02_u07_version_independent_exact_options() {
    let usage = "midi loopback create [OPTIONS]";
    let flags = ["--name-a", "--name-b", "--unique-identifier"];
    let help = format!(
        "Console 99.0\nUSAGE:\n {usage}\nOPTIONS:\n -a, --name-a\n -b, --name-b\n -u, --unique-identifier   serial\n"
    );
    assert!(supports(&help, usage, &flags));
    for unsupported in [
        help.replace("--name-a", "--name-alias"),
        help.replace("-b, --name-b", "-x  formerly --name-b"),
        help.replace("create", "create2"),
        help.replace("--unique-identifier", "--id"),
    ] {
        assert!(!supports(&unsupported, usage, &flags));
    }
}
#[test]
fn u08_unrecognized_or_ambiguous_responses_are_not_authority() {
    let id = Uuid::new_v4();
    let ok = format!(
        "Windows MIDI Services Console\nLoopback created.\n > Association Id {{{id}}}\n > Endpoint A {}\n > Endpoint B {}",
        ump("a"),
        ump("b")
    );
    assert_eq!(creation(&ok), Ok(id));
    for changed in [
        ok.replace("Loopback created.", "Not Loopback created."),
        ok.replace(&ump("a"), &ump("b")),
        format!("{ok}\n > Association Id {{{id}}}"),
        ok.replace("Endpoint B", "Port B"),
    ] {
        assert!(creation(&changed).is_err())
    }
    let key = "{3f114a6a-11fa-4bd0-9d2c-6b7780cd80ad} 905";
    assert!(property(&format!("{key}\n{id}\n{key}\n{id}"), 905).is_err());
    assert!(property(&format!("{key}1\n{id}"), 905).is_err());
    let header = "Windows MIDI Services Console\nActive Windows MIDI Services Sessions\n";
    assert!(sessions(&format!("{header}new output")).is_err());
    let used = format!(
        "{header}other.exe [12]\n > Name app\n > Started now\n Connected to 1 endpoint:\n {} x1",
        ump("a")
    );
    assert_eq!(sessions(&used), Err(CONFLICT));
    assert!(
        sessions(
            &used
                .replace("1 endpoint:", "2 endpoints:")
                .replace("_chainhub#", "_other#")
        )
        .is_err()
    );
    assert!(listings("ump endpoints for windows midi services", "midi 1.0 ports").is_err());
}

#[test]
fn lb01_to_lb06_lb08_legacy_inventory() {
    let ump = "windows midi services console\nump endpoints for windows midi services\n╰─╯\n1 endpoint\n > id \\\\?\\swd#midisrv#test";
    let empty = "\r\nWindows MIDI Services Console\r\n\r\nNo MIDI endpoints were found.\r\n";
    assert_eq!(listings(ump, empty).unwrap(), "");
    assert!(listings("", empty).is_err());
    assert!(listings(&ump.replace("1 endpoint", "2 endpoints"), empty).is_err());

    let head = "Windows MIDI Services Console\nMIDI 1.0 Ports\n╭─╮\n│ Name │ Direction │\n├─┤";
    let input = "│ A │ Message Source (MIDI In) │\n│ \\\\?\\swd#mmdevapi#input │";
    let output = "│ B │ Message Destination (MIDI Out) │\n│ \\\\?\\swd#mmdevapi#output │";
    let foot = "╰─╯\nNote: This list includes only the ports visible to the MIDI service.";
    for rows in [input.to_owned(), format!("{input}\n{output}")] {
        let table = format!("{head}\n{rows}\n{foot}");
        assert_eq!(listings(ump, &table).unwrap(), table.to_ascii_lowercase());
    }
    for invalid in [
        String::new(),
        "No MIDI endpoints were found.".into(),
        empty.replace("No MIDI", "Unknown MIDI"),
        format!("{head}\n{input}"),
        format!("{head}\n{foot}"),
        format!("{head}\n│ A │ Message Source (MIDI In) │\n{foot}"),
        format!("{empty}{input}"),
        format!("warning\n{empty}"),
        format!("{empty}{empty}"),
        format!("{head}\n{input}\nNo MIDI endpoints were found.\n{foot}"),
    ] {
        assert_eq!(listings(ump, &invalid), Err(FORMAT_ERROR));
    }
}

#[test]
fn lb07_nonzero_exit_rejects_even_a_valid_empty_inventory() {
    let run = |code| {
        let mut cmd = Command::new("cmd.exe");
        cmd.args(["/d", "/c"]).raw_arg(format!(
            "echo.&echo Windows MIDI Services Console&echo.&echo No MIDI endpoints were found.&exit /b {code}"
        ));
        capture(cmd, || true)
    };
    assert_eq!(
        run(0).unwrap(),
        "\r\nWindows MIDI Services Console\r\n\r\nNo MIDI endpoints were found.\r\n"
    );
    assert_eq!(run(1), Err(FAILED));
}

#[test]
fn b14_cancel_child_and_reject_overflow() {
    let image = std::env::current_exe().unwrap();
    let command = |mode: &str| {
        let mut cmd = Command::new(&image);
        cmd.args(["--ignored", "--nocapture", "loopback::cli::child_fixture"])
            .env("CHAINHUB_TEST_CAPTURE", mode);
        cmd
    };
    let start = Instant::now();
    assert!(
        capture(command("stall"), || start.elapsed()
            < Duration::from_millis(150))
        .is_err()
    );
    assert!(start.elapsed() < Duration::from_secs(2));
    assert!(capture(command("oversize"), || true).is_err());
    let start = Instant::now();
    assert!(capture(command("stall"), || true).is_err());
    assert!(start.elapsed() >= Duration::from_secs(5));
}
#[test]
#[ignore = "Only executed in the bounded capture test's child"]
fn child_fixture() {
    match std::env::var("CHAINHUB_TEST_CAPTURE").as_deref() {
        Ok("stall") => thread::sleep(Duration::from_secs(10)),
        Ok("oversize") => println!("{}", "x".repeat(1 << 20)),
        _ => (),
    }
}

#[test]
fn b03_reject_partial_and_duplicate_associations() {
    let id = Uuid::new_v4();
    let head = "Windows MIDI Services Console\nMIDI 2.0 Loopback Endpoint Pairs\n│ Association Id │ Endpoint A │ Endpoint B │";
    let row = format!("│ {{{id}}} │ ChainHubInternal │ ChainHubExternal │");
    assert_eq!(table(&format!("{head}\n{row}\n╰─╯")).unwrap().len(), 1);
    assert!(table(&format!("{head}\n{row}")).is_err());
    assert!(table(&format!("{head}\n{row}\n{row}\n╰─╯")).is_err());
    assert!(table("").is_err());
}
