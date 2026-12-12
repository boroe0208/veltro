use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Theme {
    #[default]
    Graphite,
    Midnight,
    Forest,
    Daylight,
}

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub background: u32,
    pub border: u32,
    pub hover: u32,
    pub selected: u32,
    pub text: u32,
    pub muted: u32,
    pub accent: u32,
    pub error: u32,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::Graphite, Self::Midnight, Self::Forest, Self::Daylight];

    pub fn name(self) -> &'static str {
        match self {
            Self::Graphite => "Graphite",
            Self::Midnight => "Midnight",
            Self::Forest => "Forest",
            Self::Daylight => "Daylight",
        }
    }

    pub fn palette(self) -> Palette {
        match self {
            Self::Graphite => Palette {
                background: 0x1c1f27,
                border: 0x414754,
                hover: 0x272b34,
                selected: 0x303d50,
                text: 0xf2f5fa,
                muted: 0xaab7cc,
                accent: 0x93ceff,
                error: 0xffafa2,
            },
            Self::Midnight => Palette {
                background: 0x151426,
                border: 0x403d60,
                hover: 0x222038,
                selected: 0x38305c,
                text: 0xf5f2ff,
                muted: 0xb9b3d5,
                accent: 0xc4adff,
                error: 0xffacbf,
            },
            Self::Forest => Palette {
                background: 0x112220,
                border: 0x36534c,
                hover: 0x1a302c,
                selected: 0x22453c,
                text: 0xe9faf3,
                muted: 0xa2c3b9,
                accent: 0x83e5c3,
                error: 0xffb199,
            },
            Self::Daylight => Palette {
                background: 0xfafbfd,
                border: 0xcbd4e1,
                hover: 0xedf1f7,
                selected: 0xdceaff,
                text: 0x182335,
                muted: 0x4b6079,
                accent: 0x1757a6,
                error: 0xb3242a,
            },
        }
    }
}
