use super::{error::Kind, scope};
use serde_json::{Value, json};

pub fn contract() -> Value {
    let regions: Vec<_> = std::iter::once("all")
        .chain(scope::REGIONS.iter().map(|&(slug, _)| slug))
        .collect();
    let nullable = json!({"type":["string","null"]});
    let alert = json!({"type":"object","required":["published_at","title","description","link","guid"],
        "properties":{"published_at":{"type":"string","format":"date-time"},"title":{"type":"string"},
            "description":nullable,"guid":nullable,"link":{"type":["string","null"],"format":"uri"}}});
    let source = json!({"type":"object","required":["provider","feed_url","license_url"],"properties":{
        "provider":{"type":"string"},"feed_url":{"type":"string","format":"uri"},"license_url":{"type":"string","format":"uri"}}});
    let region_arg = json!({"name":"--region","type":"string","enum":regions,"description":"Region slug or all (nationwide). Overrides the config file."});
    let service_arg = json!({"name":"--service","type":"string","enum":scope::SERVICES,"description":"Provider service filter. Omit for all services. Trauma requires nationwide scope."});
    let errors: Vec<_> = Kind::ALL
        .iter()
        .map(|k| json!({"kind":k,"exit_code":k.code(),"retryable":k.retryable()}))
        .collect();
    json!({
        "clispec":"0.3","name":"p2000","version":env!("CARGO_PKG_VERSION"),"description":env!("CARGO_PKG_DESCRIPTION"),
        "output":{"tty":"text","piped":"json"},
        "global_args":[{"name":"--output","short":"-o","type":"string","enum":["auto","json","text"],"default":"auto","description":"Auto uses text on a terminal and JSON in a pipe."},
            {"name":"--json","type":"boolean","description":"Select JSON. Mutually exclusive with --output."}],
        "outcomes":[{"code":1,"name":"empty","description":"The selected feed contains zero items. The report is on stdout."}],
        "errors":errors,
        "commands":[
            {"name":"regions","description":"Offline list of the 25 provider region slugs and display names.","effects":"read_only","cardinality":"bounded","example":{"args":[]},
                "outcomes":[],"errors":["io","usage"],"stdout_schema":{"type":"array","items":{"type":"object","required":["slug","name"],"properties":{"slug":{"type":"string"},"name":{"type":"string"}}}}},
            {"name":"latest","description":"Default command. Read one RSS snapshot, newest first. Region precedence: --region, config.toml, nationwide. Missing optional item fields are null.","effects":"read_only","cardinality":"bounded",
                "args":[region_arg,service_arg,
                    {"name":"--limit","type":"integer","default":10,"description":"Positive maximum number of alerts returned."}],
                "stdout_schema":{"type":"object","required":["region","service","available","alerts","source"],"properties":{
                    "region":{"type":"string","enum":regions},"service":nullable,"available":{"type":"integer","minimum":0,"description":"Feed item count before applying --limit."},
                    "alerts":{"type":"array","items":alert},"source":source}}},
            {"name":"watch","description":"Record the initial RSS snapshot silently in JSON mode. Check every 60 seconds and emit newly observed alerts oldest first. A finite feed may omit alerts between checks. Disjoint successive nonempty snapshots emit a possible_gap warning on stderr. Fetch failures stop the stream. Restart establishes a new baseline.","effects":"read_only","output_kind":"stream","stream_format":"ndjson","outcomes":[],
                "args":[region_arg,service_arg,{"name":"--count","type":"integer","description":"Stop after this many new alerts. Must be positive. Omit to continue until interrupted."}],
                "stdout_schema":{"type":"object","required":["alert","source"],"properties":{"alert":alert,"source":source}}},
            {"name":"schema","description":"Describe this CLI and its contract.","effects":"read_only","cardinality":"single","stdout_schema":{"$ref":"https://clispec.dev/schema/v0.3.json"},"errors":["usage","io"],"outcomes":[]},
            {"name":"completions","description":"Generate a shell completion script.","effects":"read_only","output_kind":"opaque","media_type":"text/plain",
                "args":[{"name":"shell","required":true,"type":"string","enum":["bash","elvish","fish","powershell","zsh"]}],"errors":["usage","io"],"outcomes":[]}
        ]
    })
}
