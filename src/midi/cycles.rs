use super::*;
// Only the standard paired Windows transport supplies these edges.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Endpoint {
    pub pair: String,
    pub side_a: bool,
}

pub(super) fn cycles_for<'a>(
    m: &Settings,
    endpoint: impl Fn(bool, &Device) -> Option<&'a Endpoint>,
) -> HashMap<Uuid, String> {
    let mut cycles = HashMap::new();
    let mut edges = HashMap::new();
    for d in &m.inputs {
        let Some(id) = d.destination() else { continue };
        let Some(out) = m.outputs.iter().find(|o| o.id == id) else {
            continue;
        };
        let Some(end) = endpoint(false, out) else {
            continue;
        };
        let mut peers = m.inputs.iter().filter(|p| {
            endpoint(true, p).is_some_and(|e| e.pair == end.pair && e.side_a != end.side_a)
        });
        if let Some(next) = peers.next()
            && peers.next().is_none()
        {
            edges.insert(d.id, (out, next));
        }
    }
    for start in &m.inputs {
        let mut path = vec![start.name.as_str()];
        let mut current = start;
        for _ in 0..edges.len() {
            let Some(&(out, next)) = edges.get(&current.id) else {
                break;
            };
            path.extend([out.name.as_str(), next.name.as_str()]);
            if next.id == start.id {
                cycles.insert(start.id, path.join(" → "));
                break;
            }
            current = next;
        }
    }
    cycles
}

pub(super) fn check_pairs(
    m: &Settings,
    endpoints: &HashMap<Uuid, Endpoint>,
) -> Result<(), chainhub::config::ConfigError> {
    check_cycles(m, cycles_for(m, |_, d| endpoints.get(&d.id)))
}
pub(super) fn check_cycles(
    m: &Settings,
    cycles: HashMap<Uuid, String>,
) -> Result<(), chainhub::config::ConfigError> {
    for (i, d) in m.inputs.iter().enumerate() {
        if let Some(path) = cycles.get(&d.id) {
            return Err(chainhub::config::ConfigError {
                detail: Some(Box::new(
                    serde_json::json!({"code":"dispatch.cycle","args":{"path":path}}),
                )),
                path: format!("midi.inputs[{i}].route"),
                reason: format!("Pass Through の循環：{path}。転送先を変更してください"),
                related_triggers: vec![],
            });
        }
    }
    Ok(())
}
