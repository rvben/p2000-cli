use serde_json::Value;
use std::process::Command;

fn output(args: &[&str]) -> Value {
    let result = Command::new(env!("CARGO_BIN_EXE_p2000"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn live_contract_and_region_output_match_the_pinned_schemas() {
    let schema: Value = serde_json::from_str(include_str!("../schemas/clispec-v0.3.json")).unwrap();
    let contract = output(&["schema"]);
    jsonschema::validator_for(&schema)
        .unwrap()
        .validate(&contract)
        .unwrap();
    let regions = contract["commands"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == "regions")
        .unwrap();
    jsonschema::validator_for(&regions["stdout_schema"])
        .unwrap()
        .validate(&output(&["regions"]))
        .unwrap();
}
