//! Bounded first pass. Never round-trip values through a generic number tree.
use super::Error;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess, Visitor};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Default)]
struct Budget {
    has_policy: bool,
    values: usize,
    actions: usize,
    path: String,
    error: Option<&'static str>,
    native_error: Option<Error>,
}

impl Budget {
    // Collect spelling/type issues while the original tokens are available.
    // Only the native decoder consumes them, after format identification.
    fn native_issue(&mut self, code: &'static str) {
        if self.native_error.is_none() {
            self.native_error = Some(Error::new(code, self.location()));
        }
    }

    fn location(&self) -> &str {
        if self.path.is_empty() {
            "$"
        } else {
            &self.path
        }
    }

    fn reject<E: serde::de::Error>(&mut self, code: &'static str) -> E {
        self.error = Some(code);
        E::custom(code)
    }

    fn string<E: serde::de::Error>(&mut self, text: &str) -> Result<(), E> {
        if text.len() > 16 * 1024 {
            return Err(self.reject("string_size"));
        }
        Ok(())
    }
}

pub(super) fn check(input: &str) -> Result<(Option<Error>, bool), Error> {
    let mut budget = Budget::default();
    let mut de = serde_json::Deserializer::from_str(input);
    Scan {
        budget: &mut budget,
        depth: 0,
        field: "",
    }
    .deserialize(&mut de)
    .and_then(|_| de.end())
    .map_err(|_| Error::new(budget.error.unwrap_or("json"), budget.location()))?;
    Ok((budget.native_error, budget.has_policy))
}

struct Scan<'a> {
    budget: &'a mut Budget,
    depth: usize,
    field: &'a str,
}

impl<'de> DeserializeSeed<'de> for Scan<'_> {
    type Value = ();
    fn deserialize<D: Deserializer<'de>>(self, de: D) -> Result<(), D::Error> {
        self.budget.values += 1;
        if self.budget.values > 65_536 {
            return Err(self.budget.reject("values"));
        }
        de.deserialize_any(self)
    }
}

impl Scan<'_> {
    fn scalar<E: serde::de::Error>(&mut self) -> Result<(), E> {
        // In particular, do not accept serde's alternate enum or UUID forms.
        if matches!(
            self.field,
            "id" | "chain_id" | "root_chain_id" | "output_id" | "profile_id" | "message" | "mode"
        ) {
            self.budget.native_issue("invalid_value");
        }
        Ok(())
    }
    fn container<E: serde::de::Error>(&mut self) -> Result<(), E> {
        self.scalar()?;
        if self.depth >= 48 {
            return Err(self.budget.reject("json_depth"));
        }
        Ok(())
    }
}

impl<'de> Visitor<'de> for Scan<'_> {
    type Value = ();
    fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("JSON value")
    }
    fn visit_bool<E: serde::de::Error>(mut self, _: bool) -> Result<(), E> {
        self.scalar()
    }
    fn visit_i64<E: serde::de::Error>(mut self, _: i64) -> Result<(), E> {
        self.scalar()
    }
    fn visit_u64<E: serde::de::Error>(mut self, _: u64) -> Result<(), E> {
        self.scalar()
    }
    fn visit_f64<E: serde::de::Error>(mut self, _: f64) -> Result<(), E> {
        self.scalar()
    }
    fn visit_unit<E: serde::de::Error>(self) -> Result<(), E> {
        // Only HTTP body / typed JSON nodes admit null. The native parser
        // still checks every field, including array members.
        if !matches!(self.field, "body" | "root" | "node" | "") {
            self.budget.native_issue("invalid_value");
        }
        Ok(())
    }
    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<(), E> {
        self.budget.string(value)?;
        if matches!(
            self.field,
            "id" | "chain_id" | "root_chain_id" | "output_id" | "profile_id"
        ) && !Uuid::parse_str(value).is_ok_and(|id| !id.is_nil() && id.to_string() == value)
        {
            self.budget.native_issue("uuid");
        }
        Ok(())
    }
    fn visit_map<A: MapAccess<'de>>(mut self, mut map: A) -> Result<(), A::Error> {
        self.container()?;
        let mut keys = HashSet::new();
        while let Some(key) = map.next_key::<String>()? {
            self.budget.has_policy |= key == "stop_on_failure";
            self.budget.string(&key)?;
            if !keys.insert(key.clone()) {
                return Err(self.budget.reject("duplicate_key"));
            }
            let len = self.budget.path.len();
            // Never reflect arbitrary keys in a diagnostic.
            if matches!(
                key.as_str(),
                "chains"
                    | "actions"
                    | "midi_outputs"
                    | "arguments"
                    | "id"
                    | "chain_id"
                    | "root_chain_id"
                    | "output_id"
                    | "output"
                    | "name"
                    | "message"
                    | "mode"
                    | "value"
                    | "convert"
                    | "address"
                    | "duration_ms"
                    | "count"
            ) {
                if len != 0 {
                    self.budget.path.push('.');
                }
                self.budget.path.push_str(&key);
            }
            map.next_value_seed(Scan {
                budget: self.budget,
                depth: self.depth + 1,
                field: &key,
            })?;
            self.budget.path.truncate(len);
        }
        Ok(())
    }
    fn visit_seq<A: SeqAccess<'de>>(mut self, mut seq: A) -> Result<(), A::Error> {
        use std::fmt::Write;
        self.container()?;
        let mut i = 0;
        loop {
            let len = self.budget.path.len();
            write!(self.budget.path, "[{i}]").unwrap();
            let more = seq.next_element_seed(Scan {
                budget: self.budget,
                depth: self.depth + 1,
                field: "",
            })?;
            self.budget.path.truncate(len);
            if more.is_none() {
                return Ok(());
            }
            i += 1;
            match self.field {
                "chains" if i > 128 => return Err(self.budget.reject("chains")),
                "midi_outputs" if i > 16 => return Err(self.budget.reject("outputs")),
                "http_profiles" if i > 16 => return Err(self.budget.reject("profiles")),
                "actions" => {
                    self.budget.actions += 1;
                    if self.budget.actions > 2048 {
                        return Err(self.budget.reject("actions"));
                    }
                }
                _ => {}
            }
        }
    }
}
