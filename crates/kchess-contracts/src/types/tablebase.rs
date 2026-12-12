use super::*;

union!(#[doc = "How far the tablebases' download is."] TablebasePhase {
    Downloading = "downloading",
    Done = "done",
    Cancelled = "cancelled",
    Failed = "failed",
});

impl TablebasePhase {
    pub fn is_terminal(self) -> bool {
        !matches!(self, TablebasePhase::Downloading)
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TablebaseProgress {
    pub phase: TablebasePhase,
    pub received: u64,
    pub total: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<crate::said::Said>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TablebaseStatus {
    pub installed: bool,
    pub files: u32,
    pub total_files: u32,
    pub bytes: u64,
    pub total_bytes: u64,
    pub pieces: u32,
    pub busy: bool,
}
