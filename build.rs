use std::{env, fs, path::PathBuf, process::Command};

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("--no-optional-locks")
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

fn revision() -> Option<(String, bool)> {
    // An exported source tree might itself be inside an unrelated repository.
    if !git(&["rev-parse", "--show-prefix"])?.is_empty() {
        return None;
    }
    let head = git(&["rev-parse", "--verify", "HEAD"])?;
    if !matches!(head.len(), 40 | 64) || !head.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let dirty = !git(&["status", "--porcelain=v1", "--untracked-files=normal"])?.is_empty();
    Some((head, dirty))
}

fn resource_compiler() -> PathBuf {
    if let Some(path) = env::var_os("CHAINHUB_RC") {
        return path.into();
    }
    let kits = PathBuf::from(env::var_os("ProgramFiles(x86)").expect("Windows SDK required"))
        .join("Windows Kits/10/bin");
    fs::read_dir(kits)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let v = e
                .file_name()
                .to_str()?
                .split('.')
                .map(str::parse::<u32>)
                .collect::<Result<Vec<_>, _>>()
                .ok()?;
            let rc = e.path().join("x64/rc.exe");
            rc.is_file().then_some((v, rc))
        })
        .max()
        .map_or_else(|| "rc.exe".into(), |(_, rc)| rc)
}

fn main() {
    // Deliberately missing: rerun even for ref-only commits, packed refs,
    // untracked files, dirty -> clean, and changes in Git availability.
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    // The editor dictionaries are flat JSON, one entry per line. Only the
    // three bootstrap labels are needed before session authentication.
    let mut labels = String::from("const entryLabels={");
    for lang in ["ja", "en"] {
        let dictionary = fs::read_to_string(format!("src/webui/{lang}.json")).unwrap();
        labels.push_str(&format!("{lang}:{{"));
        for key in ["connecting", "connectionFailed", "title"] {
            let prefix = format!("\"entry.{key}\":");
            let value = dictionary
                .lines()
                .find_map(|l| l.trim().strip_prefix(&prefix))
                .expect("missing bootstrap label");
            labels.push_str(&format!("{key}:{},", value.trim_end_matches(',')));
        }
        labels.push_str("},");
    }
    fs::write(out.join("entry-dictionary.js"), labels + "};\n").unwrap();
    println!(
        "cargo:rerun-if-changed={}",
        out.join("always-check-git").display()
    );
    let (head, stamp) = match revision() {
        Some((head, dirty)) => {
            let stamp = format!("{}{}", &head[..12], if dirty { "-dirty" } else { "" });
            (head, stamp)
        }
        None => ("unknown".into(), "unknown".into()),
    };
    let edition = if env::var_os("CARGO_FEATURE_TRIAL").is_some() {
        "Trial Edition"
    } else {
        "Full Edition"
    };
    let version = env!("CARGO_PKG_VERSION");
    let numbers = [
        env!("CARGO_PKG_VERSION_MAJOR"),
        env!("CARGO_PKG_VERSION_MINOR"),
        env!("CARGO_PKG_VERSION_PATCH"),
    ]
    .map(|v| {
        v.parse::<u16>()
            .expect("VERSIONINFO components must be 0..65535")
    });
    let [major, minor, patch] = numbers;
    let flags = if env!("CARGO_PKG_VERSION_PRE").is_empty() {
        0
    } else {
        2
    };
    println!("cargo:rustc-env=CHAINHUB_EDITION={edition}");
    println!("cargo:rustc-env=CHAINHUB_HEAD={head}");
    println!("cargo:rustc-env=CHAINHUB_REVISION={stamp}");
    let rc = out.join("chainhub.rc");
    let res = out.join("chainhub.res");
    // Numeric Windows versions deliberately omit SemVer prerelease/build data.
    fs::write(
        &rc,
        format!(
            r#"
101 ICON "assets/brand/chainhub.ico"
1 VERSIONINFO
 FILEVERSION {major},{minor},{patch},0
 PRODUCTVERSION {major},{minor},{patch},0
 FILEFLAGSMASK 0x3f
 FILEFLAGS {flags}
 FILEOS 0x40004
 FILETYPE 1
BEGIN
 BLOCK "StringFileInfo"
 BEGIN
  BLOCK "040904B0"
  BEGIN
   VALUE "ProductName", "ChainHub"
   VALUE "FileDescription", "ChainHub {edition} {stamp}"
   VALUE "OriginalFilename", "chainhub.exe"
   VALUE "FileVersion", "{version}"
   VALUE "ProductVersion", "{version}"
   VALUE "Comments", "{head}"
  END
 END
 BLOCK "VarFileInfo"
 BEGIN
  VALUE "Translation", 0x409, 1200
 END
END
"#
        ),
    )
    .unwrap();
    let status = Command::new(resource_compiler())
        .args(["/nologo", "/fo"])
        .arg(&res)
        .arg(rc)
        .status()
        .expect("Windows SDK rc.exe required");
    assert!(status.success(), "Windows resource compilation failed");
    println!("cargo:rustc-link-arg-bin=chainhub={}", res.display());
}
