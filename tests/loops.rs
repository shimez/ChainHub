use chainhub::{
    config::{Action, Chain, RawConfig, Trigger, ValidatedConfig},
    value::{Value, ValueSource},
};
use serde_json::json;

fn block(actions: Vec<Action>) -> Action {
    Action::Loop {
        count: ValueSource::Fixed {
            value: Value::Int32(1),
        },
        actions,
    }
}

fn raw(action: Action) -> RawConfig {
    let mut c = Chain::new("root".into());
    c.actions.push(action);
    RawConfig {
        chains: vec![c],
        ..Default::default()
    }
}

fn rejected(cfg: RawConfig, suffix: &str) {
    let text = serde_json::to_string(&cfg).unwrap();
    let error = cfg.validate().unwrap_err();
    assert!(error.path.ends_with(suffix), "{error}");
    assert_eq!(ValidatedConfig::from_json(&text).unwrap_err(), error);
}

#[test]
fn loop_json_round_trip_and_nesting_limit() {
    let mut action = Action::Wait {
        duration_ms: ValueSource::LoopIndex,
    };
    for _ in 0..8 {
        action = block(vec![action]);
    }
    let cfg = raw(action.clone());
    let json = cfg.clone().validate().unwrap().to_json().unwrap();
    assert!(json.contains("\"loop_index\""));
    assert_eq!(ValidatedConfig::from_json(&json).unwrap().config(), &cfg);
    let too_deep = raw(block(vec![action]));
    let path = format!("chains[0]{}", ".actions[0]".repeat(9));
    let err = RawConfig::from_json(&serde_json::to_string(&too_deep).unwrap()).unwrap_err();
    assert_eq!(err.path, path);
    assert!(err.reason.contains("depth"));
    assert_eq!(too_deep.validate().unwrap_err(), err);
}

#[test]
fn count_body_and_index_scope_are_strict() {
    rejected(raw(block(vec![])), ".actions[0].actions");
    for value in [
        Value::Int32(-1),
        Value::Int32(0),
        Value::Int32(10001),
        Value::Bool(true),
        Value::String("1".into()),
    ] {
        rejected(
            raw(Action::Loop {
                count: ValueSource::Fixed { value },
                actions: vec![Action::StopAllChains],
            }),
            ".count.value",
        );
    }
    rejected(
        raw(block(vec![Action::Loop {
            count: ValueSource::LoopIndex,
            actions: vec![Action::StopAllChains],
        }])),
        ".count.source",
    );
    rejected(
        raw(Action::Wait {
            duration_ms: ValueSource::LoopIndex,
        }),
        ".duration_ms.source",
    );
    let mut child = Chain::new("child".into());
    child.actions.push(Action::Osc {
        address: "/bad".into(),
        arguments: vec![ValueSource::LoopIndex],
        destination_override: None,
    });
    let mut cfg = raw(block(vec![Action::CallChain {
        chain_id: child.id(),
    }]));
    cfg.chains.push(child);
    rejected(cfg, "chains[1].actions[0].arguments[0].source");
}

#[test]
fn dynamic_json_and_trigger_restrictions() {
    let mut cfg = raw(block(vec![Action::Wait {
        duration_ms: ValueSource::LoopIndex,
    }]));
    cfg.triggers
        .push(Trigger::new("go".into(), "/go".into(), cfg.chains[0].id()));
    let mut data = serde_json::to_value(cfg).unwrap();
    data["chains"][0]["actions"][0]["count"] = json!({"source":"input_argument","index":1});
    let valid = ValidatedConfig::from_json(&data.to_string()).unwrap();
    assert_eq!(serde_json::to_value(valid.config()).unwrap(), data);
    for (path, bad) in [
        (
            "/triggers/0/match/arguments",
            json!([{"source":"loop_index"}]),
        ),
        ("/chains/0/actions/0/count/index", json!(0)),
        (
            "/chains/0/actions/0/actions/0/duration_ms",
            json!({"source":"loop_index","index":1}),
        ),
        ("/chains/0/actions/0/actions", json!([{"kind":"loop_end"}])),
    ] {
        let mut copy = data.clone();
        *copy.pointer_mut(path).unwrap() = bad;
        assert!(
            ValidatedConfig::from_json(&copy.to_string()).is_err(),
            "{path}"
        );
    }
}

#[test]
fn nested_calls_protect_deletion_and_use_whole_graph_depth() {
    let mut cfg = RawConfig {
        chains: (0..17).map(|i| Chain::new(i.to_string())).collect(),
        ..Default::default()
    };
    let link = |chain_id| block(vec![block(vec![Action::CallChain { chain_id }])]);
    for i in 0..16 {
        let next = cfg.chains[i + 1].id();
        cfg.chains[i].actions.push(link(next));
    }
    cfg.clone().validate().unwrap();
    let target = cfg.chains[1].id();
    let err = cfg.remove_chain(target).unwrap_err();
    assert_eq!(
        err.path,
        "chains[0].actions[0].actions[0].actions[0].chain_id"
    );
    assert!(err.related_triggers.is_empty());
    let last = "chains[16].actions[0].actions[0].actions[0].chain_id";
    let root = cfg.chains[0].id();
    cfg.chains[16].actions.push(link(root));
    assert!(cfg.clone().validate().unwrap_err().reason.contains("cycle"));
    rejected(cfg.clone(), last);
    let leaf = Chain::new("leaf".into());
    cfg.chains[16].actions[0] = link(leaf.id());
    rejected(cfg.clone(), last);
    cfg.chains.push(leaf);
    assert!(
        cfg.clone()
            .validate()
            .unwrap_err()
            .reason
            .contains("depth exceeds 16")
    );
    rejected(cfg, last);
}
