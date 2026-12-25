use super::*;
use chainhub::config::http::SecretEdit as Credential;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    id: Uuid,
    credential: Credential,
    allow: bool,
    confirm: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Edits {
    profiles: Vec<Edit>,
    enable: bool,
    #[serde(skip)]
    preview: bool,
    #[serde(skip)]
    pub needed: Vec<Uuid>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope<'a> {
    #[serde(borrow)]
    document: &'a RawValue,
    edits: Edits,
}
pub(super) fn unpack(
    config: &RawValue,
    modern: bool,
    preview: bool,
) -> Check<(&RawValue, Option<Edits>)> {
    if !modern {
        return Ok((config, None));
    }
    let mut env: Envelope = serde_json::from_str(config.get())?;
    env.edits.preview = preview;
    Ok((env.document, Some(env.edits)))
}
impl Edits {
    pub fn resolve(&mut self, raw: &mut RawConfig, old: &RawConfig) -> Check<()> {
        if raw.http.profiles.len() != self.profiles.len()
            || self.profiles.len() > 16
            || (raw.http.enabled && !old.http.enabled && !self.preview && !self.enable)
        {
            return Err(Error::Request);
        }
        let mut grants = vec![];
        for (p, edit) in raw.http.profiles.iter_mut().zip(self.profiles.drain(..)) {
            if p.id != edit.id || edit.allow && !raw.http.enabled {
                return Err(Error::Request);
            }
            let replace = matches!(edit.credential, Credential::Replace(_));
            p.edit_secret(old.http.profile(p.id), edit.credential)
                .map_err(Error::Config)?;
            if edit.allow {
                grants.push((p.id, edit.confirm, replace))
            }
        }
        for (id, confirmed, replaced) in grants {
            if replaced || !raw.unchanged_grant(old, id).map_err(Error::Config)? {
                self.needed.push(id);
                if !self.preview && !confirmed {
                    return Err(Error::Request);
                }
            }
            raw.confirm_http(id).map_err(Error::Config)?;
        }
        Ok(())
    }
}
