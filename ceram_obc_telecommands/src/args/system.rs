use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExecBlobFromFsArgs<'a> {
    /// File name of the blob.
    pub file_path: &'a str,
    /// Where to load the blob: 0=static blob buffer, 1=mpi_buffer_one, 2=mpi_buffer_two.
    pub where_to_load: u8,
    /// Argument string passed to the blob's entry function.
    pub blob_args: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EchoBackArgs<'a> {
    pub text: &'a str,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EchoBackUint32Args {
    pub arg0: u32,
    pub arg1: u32,
    pub arg2: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DelayArgs {
    /// Milliseconds to delay for. Must be <= 300000.
    pub delay_ms: u32,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AvailableTelecommandsArgs {
    /// Index of the first telecommand to list (the list is paged to fit the response buffer).
    #[serde(default)]
    pub start: u16,
}
