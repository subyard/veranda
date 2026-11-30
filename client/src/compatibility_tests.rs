//! Host-free forward-compatibility and contract-bound regressions.
use super::{tests::fixture, *};

#[test]
fn every_profile_enum_accepts_future_values_and_labels_them_unknown() {
    for field in ["provisionScope", "eligibility", "convergence", "diagnostic"] {
        let mut value = fixture("profile-list");
        value["profiles"][0][field] = json!("future-value");
        value["profiles"][0]["futureMember"] = json!({"ignored": true});
        let profiles = decode::<ProfileList>(value).unwrap();
        profiles.validate("default").unwrap();
        let profile = &profiles.profiles[0];
        let label = match field {
            "provisionScope" => {
                assert_eq!(
                    profile.provision_scope,
                    ProvisionScope::Unknown("future-value".into())
                );
                profile.provision_scope()
            }
            "eligibility" => {
                assert_eq!(
                    profile.eligibility,
                    Eligibility::Unknown("future-value".into())
                );
                profile.eligibility()
            }
            "convergence" => {
                assert_eq!(
                    profile.convergence,
                    Convergence::Unknown("future-value".into())
                );
                profile.convergence()
            }
            _ => {
                assert_eq!(
                    profile.diagnostic,
                    Some(ProfileDiagnostic::Unknown("future-value".into()))
                );
                profile.diagnostic().unwrap()
            }
        };
        assert_eq!(label, "unknown", "{field}");
        assert_eq!(
            serde_json::to_value(profile).unwrap()[field],
            "future-value"
        );
    }
    let mut value = fixture("profile-list");
    value["selection"]["provenance"][0]["status"] = json!("future-status");
    let profiles = decode::<ProfileList>(value).unwrap();
    profiles.validate("default").unwrap();
    assert_eq!(profiles.selection.provenance()[0].status(), "unknown");
    assert!(matches!(
        profiles.selection.provenance[0].status,
        ProvenanceStatus::Unknown(_)
    ));
}

#[test]
fn future_profile_descriptor_versions_are_unknown_metadata() {
    let mut value = fixture("profile-list");
    value["profiles"][0]["descriptorVersion"] = json!(2);
    let profiles = decode::<ProfileList>(value).unwrap();
    profiles.validate("default").unwrap();
    assert_eq!(
        profiles.profiles[0].descriptor_version,
        Some(DescriptorVersion::Unknown(2))
    );
    assert_eq!(profiles.profiles[0].descriptor_version(), Some("unknown"));
    assert_eq!(
        serde_json::to_value(&profiles.profiles[0]).unwrap()["descriptorVersion"],
        2
    );
}

#[test]
fn every_setting_enum_accepts_future_values_and_labels_them_unknown() {
    for field in ["kind", "type", "application", "scopes", "provenance"] {
        let mut value = fixture("settings-list");
        match field {
            "scopes" => value["settings"][0][field] = json!(["future-scope"]),
            "provenance" => value["settings"][0][field][0]["status"] = json!("future-status"),
            _ => value["settings"][0][field] = json!("future-value"),
        }
        value["futureMember"] = json!([1, 2]);
        let settings = decode::<SettingsList>(value).unwrap();
        settings.validate("default").unwrap();
        let setting = &settings.settings[0];
        let label = match field {
            "kind" => {
                assert!(matches!(setting.kind, SettingKind::Unknown(_)));
                setting.kind()
            }
            "type" => {
                assert!(matches!(setting.value_type, SettingType::Unknown(_)));
                setting.value_type()
            }
            "application" => {
                assert!(matches!(
                    setting.application,
                    SettingApplication::Unknown(_)
                ));
                setting.application()
            }
            "scopes" => {
                assert!(matches!(setting.scopes[0], SettingScope::Unknown(_)));
                setting.scopes()[0]
            }
            _ => {
                assert!(matches!(
                    setting.provenance[0].status,
                    ProvenanceStatus::Unknown(_)
                ));
                setting.provenance()[0].status()
            }
        };
        assert_eq!(label, "unknown", "{field}");
    }
    let mut value = fixture("settings-list");
    value["settings"][1]["type"] = json!("future-multiline");
    let settings = decode::<SettingsList>(value).unwrap();
    settings.validate("default").unwrap();
    assert_eq!(settings.settings[1].value_type(), "unknown");
}

#[test]
fn sync_enums_and_offline_state_are_descriptive() {
    let mut value = fixture("host-sync-status");
    value["automation"] = json!("future-automation");
    value["registration"] = json!("future-registration");
    value["credentials"]["state"] = json!("future-state");
    value["offline"] = json!(false);
    value["credentials"]["futureMember"] = json!(true);
    let sync = decode::<HostSyncStatus>(value).unwrap();
    sync.validate("example-owner").unwrap();
    assert!(matches!(sync.automation, Automation::Unknown(_)));
    assert!(matches!(sync.registration, SyncRegistration::Unknown(_)));
    assert!(matches!(
        sync.credentials.state,
        CredentialState::Unknown(_)
    ));
    assert_eq!(sync.automation(), "unknown");
    assert_eq!(sync.registration(), "unknown");
    assert_eq!(sync.credentials().state(), "unknown");
    assert!(!sync.offline());
}

#[test]
fn readiness_future_status_becomes_an_unknown_diagnostic() {
    let readiness =
        decode::<ReleaseReadiness>(json!({"status":"future-status", "futureMember": true}))
            .unwrap();
    assert_eq!(
        readiness.status,
        ReadinessStatus::Unknown("future-status".into())
    );
    assert_eq!(readiness.facts().unwrap()[0].value(), "unknown");
}

#[test]
fn yard_kind_and_role_accept_future_values() {
    let mut value = fixture("owner-inventory");
    value["yards"][0]["kind"] = json!("future-kind");
    value["yards"][0]["role"] = json!("future-role");
    value["yards"][0]["futureMember"] = json!(42);
    let snapshot = decode::<OwnerInventory>(value)
        .unwrap()
        .into_snapshot("0.33.0".into(), "default".into())
        .unwrap();
    let yard = &snapshot.owner.yards[0];
    assert_eq!(yard.kind, YardKind::Unknown("future-kind".into()));
    assert_eq!(yard.role, Some(YardRole::Unknown("future-role".into())));
    assert_eq!(yard.kind.label(), "unknown");
    assert_eq!(yard.role.as_ref().unwrap().label(), "unknown");
}

fn assessed_plan() -> Value {
    let mut value = fixture("operation-exact");
    value["plan"]["assessment"] = json!({
        "action":"config", "effect":"mutation", "changed":true,
        "impacts":["local-metadata"], "recovery":"reversible", "futureMember":true
    });
    value["plan"]["confirmationRequest"] =
        json!({"summary":"Review config", "default":"yes", "futureMember":true});
    value
}

#[test]
fn plan_target_and_assessment_enums_accept_future_values() {
    let mut value = assessed_plan();
    value["plan"]["target"] = json!("future-target");
    value["plan"]["assessment"]["effect"] = json!("future-effect");
    value["plan"]["assessment"]["impacts"] = json!(["future-impact"]);
    value["plan"]["assessment"]["recovery"] = json!("future-recovery");
    let plan = decode::<ExactPlan>(value).unwrap();
    plan.validate("selection-1", "config").unwrap();
    assert!(matches!(plan.plan.target, PlanTarget::Unknown(_)));
    assert_eq!(plan.plan.target.label(), "unknown");
    let assessment = plan.plan.assessment.unwrap();
    assert!(matches!(assessment.effect, AssessmentEffect::Unknown(_)));
    assert!(matches!(assessment.impacts[0], Impact::Unknown(_)));
    assert!(matches!(assessment.recovery, Recovery::Unknown(_)));
    assert_eq!(assessment.effect(), "unknown");
    assert_eq!(assessment.impacts(), ["unknown"]);
    assert_eq!(assessment.recovery(), "unknown");
}

#[test]
fn closed_exact_plan_fields_still_refuse_unknown_values() {
    for (pointer, unknown) in [
        ("/schema", json!(2)),
        ("/stepSchema", json!(2)),
        ("/plan/effect", json!("future-effect")),
        ("/plan/confirmation", json!("future-confirmation")),
        ("/plan/confirmationRequest/default", json!("future-default")),
        ("/plan/steps/0/decision", json!("future-decision")),
    ] {
        let mut value = assessed_plan();
        *value.pointer_mut(pointer).unwrap() = unknown;
        assert!(
            decode::<ExactPlan>(value)
                .unwrap()
                .validate("selection-1", "config")
                .is_err(),
            "{pointer}"
        );
    }
    let mut value = fixture("settings-list");
    value["schemaVersion"] = json!(2);
    assert!(decode::<SettingsList>(value)
        .unwrap()
        .validate("default")
        .is_err());
    let mut value = fixture("host-sync-status");
    value["schemaVersion"] = json!(2);
    assert!(decode::<HostSyncStatus>(value)
        .unwrap()
        .validate("example-owner")
        .is_err());
    let mut value = fixture("owner-inventory");
    value["schema"] = json!(2);
    assert!(decode::<OwnerInventory>(value)
        .unwrap()
        .into_snapshot("0.33.0".into(), "default".into())
        .is_err());
}

#[test]
fn profile_arrays_use_the_contract_bound() {
    for pointer in [
        "/profiles",
        "/profiles/0/resources",
        "/selection/requested",
        "/selection/effective",
        "/selection/provenance",
    ] {
        for count in [MAX_ARRAY_ITEMS, MAX_ARRAY_ITEMS + 1] {
            let mut value = fixture("profile-list");
            let item = match pointer {
                "/profiles" => value["profiles"][0].clone(),
                "/selection/provenance" => value["selection"]["provenance"][0].clone(),
                _ => json!("a"),
            };
            *value.pointer_mut(pointer).unwrap() = Value::Array(vec![item; count]);
            assert_eq!(
                decode::<ProfileList>(value)
                    .unwrap()
                    .validate("default")
                    .is_ok(),
                count == MAX_ARRAY_ITEMS,
                "{pointer} {count}"
            );
        }
    }
}

#[test]
fn setting_arrays_use_the_contract_bound() {
    for pointer in [
        "/settings",
        "/settings/0/provenance",
        "/settings/0/scopes",
        "/settings/0/aliases",
        "/settings/0/enum",
    ] {
        for count in [MAX_ARRAY_ITEMS, MAX_ARRAY_ITEMS + 1] {
            let mut value = fixture("settings-list");
            let item = match pointer {
                "/settings" => value["settings"][0].clone(),
                "/settings/0/provenance" => value["settings"][0]["provenance"][0].clone(),
                "/settings/0/scopes" => json!("host"),
                _ => json!("a"),
            };
            *value.pointer_mut(pointer).unwrap() = Value::Array(vec![item; count]);
            assert_eq!(
                decode::<SettingsList>(value)
                    .unwrap()
                    .validate("default")
                    .is_ok(),
                count == MAX_ARRAY_ITEMS,
                "{pointer} {count}"
            );
        }
    }
}

#[test]
fn plan_arrays_use_the_contract_bound() {
    for pointer in [
        "/plan/steps",
        "/plan/consequences",
        "/plan/steps/0/preconditions",
        "/plan/steps/1/dependsOn",
        "/plan/assessment/impacts",
        "/plan/assessment/consequences",
        "/plan/confirmationRequest/consequences",
    ] {
        for count in [MAX_ARRAY_ITEMS, MAX_ARRAY_ITEMS + 1] {
            let mut value = assessed_plan();
            value["plan"]["consequences"] = json!([]);
            value["plan"]["assessment"]["consequences"] = json!([]);
            value["plan"]["confirmationRequest"]["consequences"] = json!([]);
            let step = value["plan"]["steps"][0].clone();
            if pointer == "/plan/steps" {
                value["plan"]["steps"] = Value::Array(
                    (0..count)
                        .map(|i| {
                            let mut step = step.clone();
                            step["id"] = json!(format!("step-{i}"));
                            step
                        })
                        .collect(),
                );
            } else {
                if pointer.contains("/steps/1/") {
                    let mut next = step.clone();
                    next["id"] = json!("second");
                    next["dependsOn"] = json!([]);
                    value["plan"]["steps"].as_array_mut().unwrap().push(next);
                }
                let item = if pointer.ends_with("dependsOn") {
                    json!("config.write")
                } else {
                    json!("a")
                };
                *value.pointer_mut(pointer).unwrap() = Value::Array(vec![item; count]);
            }
            assert_eq!(
                decode::<ExactPlan>(value)
                    .unwrap()
                    .validate("selection-1", "config")
                    .is_ok(),
                count == MAX_ARRAY_ITEMS,
                "{pointer} {count}"
            );
        }
    }
}

#[test]
fn status_sync_and_readiness_arrays_use_the_contract_bound() {
    for count in [MAX_ARRAY_ITEMS, MAX_ARRAY_ITEMS + 1] {
        for field in ["waitingForAddresses", "mounts"] {
            let mut value = fixture("yard-status");
            value[field] = json!(vec!["a"; count]);
            assert_eq!(
                decode::<YardStatus>(value).unwrap().facts().is_ok(),
                count == MAX_ARRAY_ITEMS,
                "{field} {count}"
            );
        }
        let peer = json!({"name":"peer", "role":"owner", "manualOnly":true, "trusted":false, "lastAttempt":0, "lastSuccess":0, "consecutiveFailures":0, "nextRetry":0, "failed":false});
        let mut value = fixture("host-sync-status");
        value["credentials"]["peers"] = Value::Array(vec![peer; count]);
        assert_eq!(
            decode::<HostSyncStatus>(value)
                .unwrap()
                .validate("example-owner")
                .is_ok(),
            count == MAX_ARRAY_ITEMS
        );
        let value = json!({"status":"ready", "warnings":vec!["warning"; count]});
        assert_eq!(
            decode::<ReleaseReadiness>(value).unwrap().facts().is_ok(),
            count == MAX_ARRAY_ITEMS
        );
    }
}

#[test]
fn inventory_arrays_use_the_contract_bound() {
    for count in [MAX_ARRAY_ITEMS, MAX_ARRAY_ITEMS + 1] {
        for field in ["yards", "projects"] {
            let mut value = fixture("owner-inventory");
            if field == "yards" {
                let yard = value["yards"][0].clone();
                value["yards"] = Value::Array(
                    (0..count)
                        .map(|i| {
                            let mut yard = yard.clone();
                            yard["name"] = json!(format!("yard-{i}"));
                            yard
                        })
                        .collect(),
                );
            } else {
                value["yards"][0]["projects"] = Value::Array(
                    (0..count)
                        .map(|i| json!({"projectId":format!("p-{i}"), "name":"project"}))
                        .collect(),
                );
            }
            assert_eq!(
                decode::<OwnerInventory>(value)
                    .unwrap()
                    .into_snapshot("0.33.0".into(), "default".into())
                    .is_ok(),
                count == MAX_ARRAY_ITEMS,
                "{field} {count}"
            );
        }
    }
}
