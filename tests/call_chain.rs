use chainhub::config::{Action, Chain, RawConfig, ValidatedConfig};
use serde_json::json;

fn graph(size: usize, edges: &[(usize, usize)]) -> RawConfig {
    let mut cfg = RawConfig {
        chains: (0..size).map(|i| Chain::new(format!("c{i}"))).collect(),
        ..Default::default()
    };
    for &(from, to) in edges {
        let chain_id = cfg.chains[to].id();
        cfg.chains[from]
            .actions
            .push(Action::CallChain { chain_id });
    }
    cfg
}

#[test]
fn call_json_round_trip_and_protected_deletion() {
    let mut cfg = graph(3, &[(0, 2), (0, 2), (1, 2)]);
    let target = cfg.chains[2].id();
    cfg.chains[2].name = "renamed".into();
    let mut data = serde_json::to_value(&cfg).unwrap();
    let call = &mut data["chains"][0]["actions"][0];
    assert_eq!(*call, json!({"kind":"call_chain","chain_id":target}));
    let copy = ValidatedConfig::from_json(&data.to_string())
        .unwrap()
        .to_json()
        .unwrap();
    assert_eq!(RawConfig::from_json(&copy).unwrap(), cfg);
    for bad in [
        json!({"kind":"call_chain"}),
        json!({"kind":"call_chain","chain_id":"bad"}),
        json!({"kind":"call_chain","chain_id":target,"extra":true}),
    ] {
        data["chains"][0]["actions"][0] = bad;
        assert!(ValidatedConfig::from_json(&data.to_string()).is_err());
    }
    let err = cfg.remove_chain(target).unwrap_err();
    assert_eq!(err.path, "chains[0].actions[0].chain_id");
    assert!(err.related_triggers.is_empty());
    cfg.chains[0].actions.clear();
    assert!(cfg.remove_chain(target).is_err());
    cfg.chains[1].actions.clear();
    assert_eq!(cfg.remove_chain(target).unwrap().unwrap().id(), target);
}

#[test]
fn disconnected_cycles_and_dangling_calls_are_rejected() {
    for edges in [vec![(1, 1)], vec![(1, 2), (2, 3), (3, 1)]] {
        let cfg = graph(4, &edges);
        let err = ValidatedConfig::from_json(&serde_json::to_string(&cfg).unwrap()).unwrap_err();
        assert!(err.reason.contains("cycle"));
        assert!(err.path.ends_with(".chain_id"));
    }
    let mut cfg = graph(2, &[(0, 1)]);
    cfg.chains.pop();
    assert_eq!(
        cfg.validate().unwrap_err().path,
        "chains[0].actions[0].chain_id"
    );
}

#[test]
fn depth_counts_edges_including_previously_visited_suffixes() {
    for reverse in [false, true] {
        for depth in [16, 17] {
            let edges: Vec<_> = (0..depth).map(|i| (i, i + 1)).collect();
            let mut cfg = graph(depth + 2, &edges);
            // Visit the same suffix by a shorter route first.
            let chain_id = cfg.chains[10].id();
            cfg.chains[0]
                .actions
                .insert(0, Action::CallChain { chain_id });
            if reverse {
                cfg.chains.reverse();
            }
            let result = cfg.validate();
            if depth == 16 {
                result.unwrap();
            } else {
                assert!(result.unwrap_err().reason.contains("depth exceeds 16"));
            }
        }
    }
}
