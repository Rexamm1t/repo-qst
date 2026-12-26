use std::collections::HashMap;

use serde::{
    Deserialize,
    Serialize
};

#[derive(Serialize, Deserialize, Clone)]
pub struct Manifest {
    pub name: String,
    pub version: String,
    pub description: Option<String>,
    #[serde(default)]
    pub level: u8,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default)]
    pub build_deps: Vec<String>,
    #[serde(default, rename = "use")]
    pub use_flags: HashMap<String, UseRule>,
    pub source: Type,
}

#[derive(Serialize, Deserialize, Clone)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Type {
    Source {
        url: Option<String>,
        sha256: Option<String>,
        #[serde(default)]
        prepare: Vec<String>,
        #[serde(default)]
        build: Vec<String>,
        install: Vec<String>,
    },
    Binary {
        url: Option<String>,
        sha256: Option<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        install: Vec<String>,
    },
    Meta {
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        prepare: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        build: Vec<String>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        install: Vec<String>,
    },
}

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct UseRule {
    #[serde(default)]
    pub default: bool,
    #[serde(default)]
    pub deps: Vec<String>,
    #[serde(default)]
    pub enable_args: Vec<String>,
    #[serde(default)]
    pub disable_args: Vec<String>,
}
