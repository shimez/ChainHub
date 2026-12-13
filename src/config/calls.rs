use super::{Action, Chain, ChainId, ConfigError, HashMap};

const MAX_DEPTH: usize = 16;

#[derive(Default)]
struct Visit {
    active: bool,
    done: bool,
    depth: usize,
    longest_child: Option<usize>,
}

/// Walk every component, including chains with no triggers. The cursor stays
/// on the call until the child's longest suffix is known, even for shared DAGs.
pub(super) fn validate(chains: &[Chain], ids: &HashMap<ChainId, usize>) -> Result<(), ConfigError> {
    let mut visits: Vec<_> = chains.iter().map(|_| Visit::default()).collect();
    let mut stack = Vec::new();
    for start in 0..chains.len() {
        if visits[start].done {
            continue;
        }
        stack.push((start, 0));
        while let Some(&(i, pc)) = stack.last() {
            visits[i].active = true;
            let Some(action) = chains[i].actions.get(pc) else {
                visits[i].active = false;
                visits[i].done = true;
                stack.pop();
                continue;
            };
            if let Action::CallChain { chain_id } = action {
                let path = || format!("chains[{i}].actions[{pc}].chain_id");
                let Some(&child) = ids.get(chain_id) else {
                    return Err(ConfigError::new(
                        path(),
                        format!("unknown chain {}", chain_id.0),
                    ));
                };
                let route = || {
                    let suffix = std::iter::successors(Some(child), |&n| visits[n].longest_child);
                    stack
                        .iter()
                        .map(|&(n, _)| n)
                        .chain(suffix.take(if visits[child].done { MAX_DEPTH + 1 } else { 1 }))
                        .map(|n| chains[n].id.0.to_string())
                        .collect::<Vec<_>>()
                        .join(" -> ")
                };
                if visits[child].active {
                    return Err(ConfigError::new(path(), format!("call cycle: {}", route())));
                }
                // stack.len() counts the edges up to and including this call.
                if stack.len() + visits[child].depth > MAX_DEPTH {
                    return Err(ConfigError::new(
                        path(),
                        format!("call depth exceeds {MAX_DEPTH}: {}", route()),
                    ));
                }
                if !visits[child].done {
                    stack.push((child, 0));
                    continue;
                }
                let depth = 1 + visits[child].depth;
                if depth > visits[i].depth {
                    visits[i].depth = depth;
                    visits[i].longest_child = Some(child);
                }
            }
            stack.last_mut().unwrap().1 += 1;
        }
    }
    Ok(())
}
