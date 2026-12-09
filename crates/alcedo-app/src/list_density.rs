//! How tightly the message list and reader are spaced.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum ListDensity {
    Compact,
    #[default]
    Comfortable,
    Relaxed,
}

impl ListDensity {
    pub fn from_gsettings(value: &str) -> Self {
        match value {
            "compact" => Self::Compact,
            "relaxed" => Self::Relaxed,
            _ => Self::Comfortable,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Compact => "compact",
            Self::Comfortable => "comfortable",
            Self::Relaxed => "relaxed",
        }
    }

    pub fn dropdown_index(self) -> u32 {
        match self {
            Self::Compact => 0,
            Self::Comfortable => 1,
            Self::Relaxed => 2,
        }
    }

    pub fn from_dropdown_index(index: u32) -> Self {
        match index {
            0 => Self::Compact,
            2 => Self::Relaxed,
            _ => Self::Comfortable,
        }
    }

    pub fn css_class(self) -> &'static str {
        match self {
            Self::Compact => "alcedo-density-compact",
            Self::Comfortable => "alcedo-density-comfortable",
            Self::Relaxed => "alcedo-density-relaxed",
        }
    }

    pub const ALL_CSS_CLASSES: [&'static str; 3] = [
        "alcedo-density-compact",
        "alcedo-density-comfortable",
        "alcedo-density-relaxed",
    ];
}
