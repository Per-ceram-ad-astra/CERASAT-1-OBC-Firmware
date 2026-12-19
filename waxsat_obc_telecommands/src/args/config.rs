use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigSetIntVarArgs<'a> {
    pub name: &'a str,
    pub value: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigSetStrVarArgs<'a> {
    pub name: &'a str,
    pub value: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConfigGetVarArgs<'a> {
    pub name: &'a str,
}
