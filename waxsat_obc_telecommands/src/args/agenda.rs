use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgendaDeleteByTssentArgs {
    pub tssent: u64,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgendaDeleteByNameArgs<'a> {
    pub name: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgendaEnqueueFromFileArgs<'a> {
    pub file_path: &'a str,
    /// Only enqueue telecommands with `tsexec >= min_tsexec_inclusive`.
    pub min_tsexec_inclusive: u64,
    /// Only enqueue telecommands with `tsexec < max_tsexec_exclusive`. 0 = no maximum.
    pub max_tsexec_exclusive: u64,
}
