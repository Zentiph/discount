//! Per-guild configuration.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Default, PartialEq, Eq, Debug)]
#[serde(default, deny_unknown_fields)]
pub struct GuildConfig {}
