use crate::{Error, Result, fail};
use std::str::FromStr;

/// CI integration policy. Automatic selection is GitHub Actions; select Azure Pipelines explicitly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ci {
    #[default]
    Auto,
    GitHubActions,
    AzurePipelines,
}

impl Ci {
    /// Resolve automatic selection to GitHub Actions.
    pub fn resolve(self) -> Result<Self> {
        Ok(match self {
            Self::Auto => Self::GitHubActions,
            system => system,
        })
    }
}

impl FromStr for Ci {
    type Err = Error;

    fn from_str(value: &str) -> Result<Self> {
        match value {
            "auto" => Ok(Self::Auto),
            "github-actions" => Ok(Self::GitHubActions),
            "azure-pipelines" => Ok(Self::AzurePipelines),
            _ => fail(format!(
                "Unknown CI system: {value}. Expected auto, github-actions, or azure-pipelines."
            )),
        }
    }
}
