use super::{dispatch, growth::split, json, ScratchDir, Value};

#[test]
fn sites_use_the_final_opening_action_in_native_and_portable_scenes() {
    use voxlet_authoring::portable::{Request, Session};
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    let root = lib.join("studio");
    let source = json!({"schema_version":5,"entity_id":"desk","license":"MIT",
        "parts":{"top":{"role":"surface"}},
        "actions":{"fold":{"beats_ms":[0,200],"appearance_tracks":{"solid":{"top":{
            "visibility":[{"ms":0,"visible":false}]}}}},"open":{"beats_ms":[0,200]}},
        "representations":{"solid":{"kind":"surface","spacing":0.5,"nodes":{"top":{
            "axis":[0,1,0],"patches":{"board":{"center":[0,0,1],"material":{"rgb":[180,130,80]},
            "shape":{"kind":"box","size":[4,3,1]}}}}}}}});
    dispatch(
        true,
        &lib.join("desk"),
        json!({"mode":"create","source":source}),
        None,
    )
    .unwrap();
    let edit = |req| dispatch(true, lib, req, None);
    let mut session = Session::default();
    let mut step = |req| {
        session
            .execute(serde_json::from_value(req).unwrap())
            .map(|out| out.result)
    };
    step(json!({"op":"append","sequence":0,"text":source.to_string()})).unwrap();
    let revision = step(json!({"op":"open"})).unwrap()["revision"].clone();
    let mut compose = |initial: &str, action: &str| {
        let cast = json!({"id":"studio","assets":{"desk":{"directory":"desk","rep":"solid"}},
            "actors":{"table":{"asset":"desk","action":initial}},
            "sites":{"writing":{"actor":"table","uses":["write"],"marker":{"part":"top"}}}});
        let perform = json!({"selection":{"by":"id","actor":"table"},"action":action});
        let preview = step(json!({"op":"scene","cast":cast,"perform":perform,
            "directory":"desk","revision":revision,"inspection":{"site_filter":{}}}));
        let portable = serde_json::from_value::<Request>(json!({"op":"scene","cast":cast,
            "sources":{"desk":source},"perform":perform,"inspection":{"site_filter":{}}}))
        .unwrap()
        .run()
        .map(|out| out.result);
        let native =
            edit(json!({"mode":"compose","output":"studio","cast":cast,"perform":perform}));
        (native, portable, preview)
    };
    let (native, portable, preview) = compose("open", "fold");
    for result in [native, portable, preview] {
        let error = result.unwrap_err();
        assert!(error.contains("writing"), "{error}");
    }
    assert!(!root.exists());
    let (native, portable, preview) = compose("fold", "open");
    assert_eq!(native.unwrap()["cast"]["actors"]["table"]["action"], "open");
    let saved = dispatch(false, &root, json!({"op":"world_sites"}), None).unwrap();
    assert_eq!(saved["sites"][0]["id"], "writing");
    for result in [portable, preview] {
        let result = result.unwrap();
        assert_eq!(result["selected"], "table");
        assert_eq!(
            result["inspection"]["samples"][0]["site_query"]["sites"],
            saved["sites"]
        );
    }
    let draft = edit(
        json!({"mode":"world_trial","scene":"studio","base_revision":saved["base_revision"],
        "actors":{"second":{"asset":"desk","position":[12,0,0]}}}),
    )
    .unwrap();
    let accepted = edit(
        json!({"mode":"world_accept","scene":"studio","base_revision":saved["base_revision"],
        "candidate_revision":draft["candidate_revision"]}),
    )
    .unwrap();
    assert_eq!(accepted["cast"]["actors"]["second"]["asset"], "desk");
}

#[test]
fn world_sites_follow_pinned_poses_and_occupancy_across_publications() {
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    split(lib, 16);
    let root = lib.join("village");
    let edit = |req| dispatch(true, lib, req, None);
    let read = |req| dispatch(false, &root, req, None);
    let mut scene = json!({"mode":"compose","output":"village","cast":{"id":"village",
        "assets":{"grid":{"directory":"grid","rep":"dots"}},
        "actors":{"guest":{"asset":"grid"},"bench":{"asset":"grid","position":[8,0,0]},
                  "other":{"asset":"grid","position":[32,0,0]}},
        "sites":{"a":{"actor":"other","uses":["rest"]},
                 "b":{"actor":"bench","uses":["rest","draw"],"marker":{"part":"missing"}}}}});
    assert!(edit(scene.clone()).is_err());
    scene["cast"]["sites"]["b"]["marker"]["part"] = json!("tile.tile.0.0");
    let first = edit(scene).unwrap();
    let sites = || {
        read(json!({"op":"world_sites","filter":{"near":"guest","purpose":"rest","available_only":true}})).unwrap()
    };
    let base = sites();
    assert_eq!(base["scene_id"], first["scene_id"]);
    assert_eq!(base["sites"][0]["id"], "b");
    assert_eq!(base["sites"][1]["distance"], 32.0);
    assert!(read(json!({"op":"world_changes"})).is_err());
    assert!(read(json!({"op":"world_sites","filter":{"near":"missing"}})).is_err());
    let trial = |base: &Value, change: Value| {
        edit(json!({"mode":"world_trial","scene":"village",
        "base_revision":base["base_revision"],"site_edits":{"b":change}}))
    };
    let accept = |base: &Value, draft: &Value| {
        edit(json!({"mode":"world_accept","scene":"village",
        "base_revision":base["base_revision"],"candidate_revision":draft["candidate_revision"]}))
    };
    let claim = json!({"op":"claim","actor":"guest"});
    assert!(trial(&base, json!({"op":"claim","actor":"missing"})).is_err());
    let draft = trial(&base, claim.clone()).unwrap();
    let other = trial(&base, json!({"op":"claim","actor":"other"})).unwrap();
    assert_eq!(base, sites());
    let occupied = accept(&base, &draft).unwrap();
    assert_eq!(sites()["sites"].as_array().unwrap().len(), 1);
    assert!(accept(&base, &other).is_err());
    assert!(accept(&occupied, &other).is_err());
    assert!(trial(&occupied, claim).is_err());
    assert!(trial(&occupied, json!({"op":"release","actor":"other"})).is_err());
    assert!(trial(&occupied, json!({"op":"remove"})).is_err());
    assert!(edit(
        json!({"mode":"world_trial","scene":"village","base_revision":occupied["base_revision"],
        "remove_actors":["guest"]})
    )
    .is_err());
    let release = trial(&occupied, json!({"op":"release","actor":"guest"})).unwrap();
    let free = accept(&occupied, &release).unwrap();
    assert_eq!(sites()["sites"], base["sites"]);
    let restored = edit(
        json!({"mode":"world_restore","scene":"village","base_revision":free["base_revision"],
        "revision":occupied["scene_id"]}),
    )
    .unwrap();
    assert_eq!(sites()["scene_id"], occupied["scene_id"]);
    assert_ne!(sites()["base_revision"], occupied["base_revision"]);
    edit(
        json!({"mode":"world_compact","scene":"village","base_revision":restored["base_revision"]}),
    )
    .unwrap();
    let changes = read(json!({"op":"world_changes","index":2})).unwrap();
    assert_eq!(changes["sites"]["b"]["before"]["occupied_by"], "guest");
    assert_eq!(changes["sites"]["b"]["after"]["occupied_by"], Value::Null);
    assert_eq!(changes["actors"], json!({}));
    let recorded = json!({"op":"world_sites","recording":{"scene_id":free["scene_id"],"events":[]},
        "filter":{"available_only":true,"near":"guest"}});
    let past = read(recorded).unwrap();
    assert_eq!(past["sites"], base["sites"]);
    assert_eq!(past["replayed_inputs"], 0);
    assert!(past.get("base_revision").is_none());
    assert!(read(
        json!({"op":"world_sites","recording":{"scene_id":other["candidate_revision"],"events":[]}})
    )
    .is_err());
    assert_eq!(read(json!({"op":"world_changes"})).unwrap()["index"], 3);
    assert!(read(json!({"op":"world_changes","index":4})).is_err());
}

#[test]
fn live_sites_follow_control_packets_and_reject_stale_mounts() {
    use crate::commands::mcp::{handle_tools_call, McpSession};
    let tmp = ScratchDir::new(&std::env::temp_dir()).unwrap();
    let lib = tmp.path();
    split(lib, 16);
    let root = lib.join("studio");
    let edit = |req| dispatch(true, lib, req, None).unwrap();
    edit(
        json!({"mode":"compose","output":"studio","cast":{"id":"studio",
        "assets":{"grid":{"directory":"grid","rep":"dots"}},
        "actors":{"guest":{"asset":"grid","position":[64,0,0]},"desk":{"asset":"grid"}},
        "sites":{"inside":{"actor":"desk","uses":["draw"],"occupied_by":"guest","marker":{"part":"tile.tile.0.0"}},
                 "outside":{"actor":"guest","uses":["read"]}}}}),
    );
    let mut session = McpSession::default();
    let mut call = |name: &str, args: Value| {
        let result = handle_tools_call(
            &mut session,
            json!(1),
            &json!({"name":name,"arguments":args}),
        );
        let response = &result["result"];
        if response["isError"] == true {
            Err(response["content"][0]["text"].to_string())
        } else {
            Ok(super::payload(response.clone()))
        }
    };
    let loaded = call(
        "voxlet_load_scene",
        json!({"path":root,"region":{"min":[-1,-1,-1],"max":[1,1,1]}}),
    )
    .unwrap();
    let observe = "voxlet_observe_sites";
    let initial = call(observe, json!({})).unwrap();
    assert_eq!(initial["sites"].as_array().unwrap().len(), 1);
    assert_eq!(initial["sites"][0]["site"]["occupied_by"], "guest");
    assert_eq!(
        call(observe, json!({"available_only":true})).unwrap()["sites"],
        json!([])
    );
    let moved = call(
        "voxlet_send_packet",
        json!({"expected_cursor":initial["cursor"],
        "packet":{"cmd":"setActorTransform","actor_id":"desk","position":[7,0,0],"yaw":0}}),
    )
    .unwrap();
    let now = call(observe, json!({"purpose":"draw"})).unwrap();
    assert_eq!(now["cursor"], moved["cursor"]);
    assert_eq!(now["time_ms"], initial["time_ms"]);
    assert_eq!(
        now["sites"][0]["world"][0].as_f64().unwrap()
            - initial["sites"][0]["world"][0].as_f64().unwrap(),
        7.
    );
    let saved = dispatch(
        false,
        &root,
        json!({"op":"world_sites","filter":{"purpose":"draw"}}),
        None,
    )
    .unwrap();
    assert_eq!(saved["sites"], initial["sites"]);
    let trial = edit(
        json!({"mode":"world_trial","scene":"studio","base_revision":initial["base_revision"],
        "site_edits":{"inside":{"op":"release","actor":"guest"},"outside":{"op":"remove"},
        "window":{"op":"place","site":{"actor":"desk","uses":["watch"]}}}}),
    );
    edit(
        json!({"mode":"world_accept","scene":"studio","base_revision":trial["base_revision"],
        "candidate_revision":trial["candidate_revision"]}),
    );
    assert!(call(observe, json!({})).unwrap_err().contains("stale"));
    let refreshed = call(
        "voxlet_load_scene",
        json!({"path":root,"base_scene_id":loaded["scene_id"]}),
    )
    .unwrap();
    assert_eq!(refreshed["reset_actors"], json!([]));
    let after = call(observe, json!({"purpose":"draw","available_only":true})).unwrap();
    assert_eq!(after["sites"][0]["world"], now["sites"][0]["world"]);
    assert_eq!(after["sites"][0]["available"], true);
}
