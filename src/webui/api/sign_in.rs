use super::*;
use std::sync::Mutex;
use uuid::Uuid;

#[cfg(not(test))]
mod registry;

#[derive(Clone, Default, PartialEq, Eq)]
struct Pair {
    run: Option<String>,
    owner: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    token: Uuid,
    action: Action,
}
#[derive(Deserialize, PartialEq, Eq, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Action {
    Register,
    Remove,
    Replace,
}

#[derive(Debug)]
enum Error {
    Conflict,
    Access,
    Unknown,
    Path,
}

trait Store {
    fn read(&self) -> Result<Pair, Error>;
    fn replace(&mut self, expected: &Pair, new: &Pair) -> Result<(), Error>;
}

fn registration(path: &str, edition: &str) -> Result<Pair, Error> {
    let cmd = format!("\"{path}\"");
    if !std::path::Path::new(path).is_absolute()
        || path.contains(['"', '\0', '\r', '\n'])
        || !path.to_ascii_lowercase().ends_with(".exe")
        || cmd.encode_utf16().count() > 260
    {
        return Err(Error::Path);
    }
    Ok(Pair {
        owner: Some(format!("{edition}|{cmd}")),
        run: Some(cmd),
    })
}

impl Pair {
    fn owned(&self) -> Option<(&str, &str)> {
        let (edition, cmd) = self.owner.as_deref()?.split_once('|')?;
        let path = cmd.strip_prefix('"')?.strip_suffix('"')?;
        (matches!(edition, "Full Edition" | "Trial Edition")
            && registration(path, edition).ok().as_ref() == Some(self))
        .then_some((edition, path))
    }
    fn action(&self, current: &Pair) -> Option<Action> {
        if self == &Self::default() {
            Some(Action::Register)
        } else if self == current {
            Some(Action::Remove)
        } else {
            self.owned().map(|_| Action::Replace)
        }
    }
}

#[derive(Default)]
struct RegistrationState {
    ticket: Option<(Uuid, Pair)>,
    #[cfg(test)]
    store: Mock,
    #[cfg(not(test))]
    store: registry::Registry,
}

impl RegistrationState {
    fn update(
        &mut self,
        current: Pair,
        request: Option<Request>,
    ) -> Result<serde_json::Value, Error> {
        let previous = self.ticket.take();
        let actual = if let Some(req) = request {
            let (token, old) = previous.ok_or(Error::Conflict)?;
            if token != req.token || old.action(&current) != Some(req.action) {
                return Err(Error::Conflict);
            }
            let new = if req.action == Action::Remove {
                Pair::default()
            } else {
                current.clone()
            };
            self.store.replace(&old, &new)?;
            let checked = self.store.read().map_err(|_| Error::Unknown)?;
            if new != checked {
                return Err(Error::Unknown);
            }
            checked
        } else {
            self.store.read()?
        };
        let state = match actual.action(&current) {
            Some(Action::Register) => "off",
            Some(Action::Remove) => "registered",
            Some(Action::Replace) => "moved",
            None => return Ok(json!({"state":"protected"})),
        };
        let token = Uuid::new_v4();
        let mut view = json!({"state":state,"token":token});
        if state == "moved" {
            view["previous"] = json!(actual.owned());
            view["current"] = json!(current.owned());
        }
        self.ticket = Some((token, actual));
        Ok(view)
    }
}

#[derive(Default)]
pub(super) struct Registration(Mutex<RegistrationState>);

impl Registration {
    fn run(&self, request: Option<Request>) -> Result<serde_json::Value, Error> {
        let exe = std::env::current_exe().map_err(|_| Error::Path)?;
        let current = registration(exe.to_str().ok_or(Error::Path)?, crate::EDITION)?;
        self.0
            .try_lock()
            .map_err(|_| Error::Conflict)?
            .update(current, request)
    }
}

async fn handle(api: Api, request: Option<Request>) -> Response {
    api.inspect(move |api| match api.sign_in.run(request) {
        Ok(v) => respond(StatusCode::OK, v),
        Err(Error::Conflict) => failure(
            StatusCode::CONFLICT,
            "conflict",
            "登録状態が変わったか、処理中です。再確認してください。",
        ),
        Err(Error::Access) => failure(
            StatusCode::SERVICE_UNAVAILABLE,
            "registry",
            "Windows の登録を確認・変更できません。アクセス権を確認して再確認してください。",
        ),
        Err(Error::Path) => failure(
            StatusCode::UNPROCESSABLE_ENTITY,
            "path",
            "実行ファイルの場所を確認してください。引用符を含めて260文字以内の絶対パスが必要です。",
        ),
        Err(Error::Unknown) => failure(
            StatusCode::CONFLICT,
            "unknown",
            "変更後の状態を確認できません。再確認してください。",
        ),
    })
    .await
}
pub(super) async fn read(State(api): State<Api>) -> Response {
    handle(api, None).await
}
pub(super) async fn change(State(api): State<Api>, body: Bytes) -> Response {
    match serde_json::from_slice(&body) {
        Ok(req) => handle(api, Some(req)).await,
        Err(_) => failure(
            StatusCode::BAD_REQUEST,
            "request",
            "登録操作を確認してください。",
        ),
    }
}

#[cfg(test)]
#[derive(Default)]
struct Mock {
    values: Pair,
    denied: bool,
    mismatch: bool,
}

#[cfg(test)]
impl Store for Mock {
    fn read(&self) -> Result<Pair, Error> {
        Ok(self.values.clone())
    }
    fn replace(&mut self, expected: &Pair, new: &Pair) -> Result<(), Error> {
        if self.denied {
            return Err(Error::Access);
        }
        if &self.values != expected {
            return Err(Error::Conflict);
        }
        if !self.mismatch {
            self.values = new.clone()
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const EXE: &str = r"C:\テスト フォルダー\chainhub.exe";
    fn current() -> Pair {
        registration(EXE, "Full Edition").unwrap()
    }
    fn request(s: &mut RegistrationState, action: Action) -> Request {
        let v = s.update(current(), None).unwrap();
        Request {
            token: serde_json::from_value(v["token"].clone()).unwrap(),
            action,
        }
    }
    #[test]
    fn path_and_explicit_registration() {
        assert_eq!(current().run.unwrap(), format!("\"{EXE}\""));
        for path in [
            "relative.exe",
            r#"C:\a" b.exe"#,
            &format!(r"C:\{}.exe", "字".repeat(252)),
        ] {
            assert!(registration(path, "Trial Edition").is_err());
        }
        let mut s = RegistrationState::default();
        assert_eq!(s.update(current(), None).unwrap()["state"], "off");
        let req = request(&mut s, Action::Register);
        assert_eq!(
            s.update(current(), Some(req)).unwrap()["state"],
            "registered"
        );
        let duplicate = request(&mut s, Action::Register);
        assert!(matches!(
            s.update(current(), Some(duplicate)),
            Err(Error::Conflict)
        ));
        let remove = request(&mut s, Action::Remove);
        assert_eq!(s.update(current(), Some(remove)).unwrap()["state"], "off");
        assert!(s.store.values == Pair::default());
    }
    #[test]
    fn ownership_changes_and_readback() {
        let mut s = RegistrationState::default();
        for old in [
            registration(r"C:\old\chainhub.exe", "Full Edition").unwrap(),
            registration(EXE, "Trial Edition").unwrap(),
        ] {
            s.store.values = old.clone();
            let v = s.update(current(), None).unwrap();
            assert_eq!(v["state"], "moved");
            assert!(s.store.values == old);
            let req = request(&mut s, Action::Replace);
            assert_eq!(
                s.update(current(), Some(req)).unwrap()["state"],
                "registered"
            );
        }
        let req = request(&mut s, Action::Remove);
        s.store.values.run = Some("foreign".into());
        assert!(matches!(
            s.update(current(), Some(req)),
            Err(Error::Conflict)
        ));
        let v = s.update(current(), None).unwrap();
        assert_eq!(v["state"], "protected");
        assert!(!v.to_string().contains("foreign"));
        assert_eq!(s.store.values.run.as_deref(), Some("foreign"));
        s.store.values = current();
        s.store.denied = true;
        let req = request(&mut s, Action::Remove);
        assert!(matches!(s.update(current(), Some(req)), Err(Error::Access)));
        s.store.denied = false;
        s.store.mismatch = true;
        let req = request(&mut s, Action::Remove);
        assert!(matches!(
            s.update(current(), Some(req)),
            Err(Error::Unknown)
        ));
    }
}
