use super::error::{Error, Kind};
use serde::Deserialize;
use std::{env, fs, io, path::PathBuf};

pub const SERVICES: &[&str] = &["brandweer", "politie", "ambulance", "knrm", "trauma"];
pub const REGIONS: &[(&str, &str)] = &[
    ("amsterdam-amstelland", "Amsterdam-Amstelland"),
    ("brabant-noord", "Brabant-Noord"),
    ("brabant-zuidoost", "Brabant-Zuidoost"),
    ("drenthe", "Drenthe"),
    ("flevoland", "Flevoland"),
    ("friesland", "Friesland"),
    ("gelderland-midden", "Gelderland Midden"),
    ("gelderland-zuid", "Gelderland-Zuid"),
    ("gooi-en-vechtstreek", "Gooi en Vechtstreek"),
    ("groningen", "Groningen"),
    ("haaglanden", "Haaglanden"),
    ("hollands-midden", "Hollands Midden"),
    ("ijsselland", "IJsselland"),
    ("kennemerland", "Kennemerland"),
    ("limburg-noord", "Limburg Noord"),
    ("limburg-zuid", "Limburg Zuid"),
    ("midden-en-west-brabant", "Midden- en West-Brabant"),
    ("noord-en-oost-gelderland", "Noord en Oost-Gelderland"),
    ("noord-holland-noord", "Noord-Holland Noord"),
    ("rotterdam-rijnmond", "Rotterdam-Rijnmond"),
    ("twente", "Twente"),
    ("utrecht", "Utrecht"),
    ("zaanstreek-waterland", "Zaanstreek-Waterland"),
    ("zeeland", "Zeeland"),
    ("zuid-holland-zuid", "Zuid-Holland Zuid"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    region: String,
}

fn validate_region(value: String, kind: Kind) -> Result<String, Error> {
    if value == "all" || REGIONS.iter().any(|&(slug, _)| slug == value) {
        Ok(value)
    } else {
        Err(kind.error(format!(
            "Unknown region {value:?}. Run p2000 regions for accepted names."
        )))
    }
}

pub fn region(explicit: Option<String>) -> Result<String, Error> {
    if let Some(value) = explicit {
        return validate_region(value, Kind::Usage);
    }
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| {
            env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .map(|p| p.join(".config"))
        })
        .ok_or_else(|| {
            Kind::Config
                .error("Cannot locate the config directory. Pass --region all or a region slug.")
        })?;
    let path = base.join("p2000/config.toml");
    let bytes = match fs::read_to_string(&path) {
        Ok(value) => value,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok("all".into()),
        Err(e) => return Err(Kind::Config.error(format!("{}: {e}", path.display()))),
    };
    let config: Config = toml::from_str(&bytes)
        .map_err(|e| Kind::Config.error(format!("{}: {}", path.display(), e.message())))?;
    validate_region(config.region, Kind::Config)
}

pub fn feed_path(region: &str, service: Option<&str>) -> Result<String, Error> {
    match (region, service) {
        ("all", None) => Ok("all.rss".into()),
        ("all", Some(service)) => Ok(format!("discipline/{service}.rss")),
        (_, Some("trauma")) => {
            Err(Kind::Usage
                .error("The trauma feed is nationwide. Use --region all --service trauma."))
        }
        (_, Some(service)) => Ok(format!("region/{region}/{service}.rss")),
        (_, None) => Ok(format!("region/{region}.rss")),
    }
}
