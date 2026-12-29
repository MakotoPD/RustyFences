use rf_ui::IconName as I;
use rustyfences::layout::Icon;

#[derive(Clone, Copy)]
pub enum Mark {
    Icon(Icon),
    Add,
    Draw,
    Settings,
    Close,
    Open,
    Remove,
    Edit,
    Color,
    Reset,
    Stack,
    Sort,
    Back,
}

impl Mark {
    pub fn glyph(self) -> I {
        match self {
            Self::Icon(icon) => match icon {
                Icon::Grid => I::LayoutGrid,
                Icon::Folder => I::Folder,
                Icon::Star => I::Star,
                Icon::Work => I::Layers,
                Icon::Archive => I::Archive,
                Icon::Music => I::Music,
            },
            Self::Add => I::Plus,
            Self::Draw => I::Maximize,
            Self::Settings => I::Settings,
            Self::Close => I::X,
            Self::Open => I::ExternalLink,
            Self::Remove => I::Trash,
            Self::Edit => I::Pencil,
            Self::Color => I::Palette,
            Self::Reset => I::RotateCcw,
            Self::Stack => I::Layers,
            Self::Sort => I::ArrowDownUp,
            Self::Back => I::ChevronLeft,
        }
    }
}

pub enum Row<T> {
    Item(Label, Mark, bool, T),
    Group(Label, Mark, Vec<Self>),
    Separator,
}

impl<T> Row<T> {
    pub fn item(label: impl Into<Label>, icon: Mark, action: T) -> Self {
        Self::choice(label, icon, false, action)
    }

    pub fn choice(label: impl Into<Label>, icon: Mark, checked: bool, action: T) -> Self {
        Self::Item(label.into(), icon, checked, action)
    }

    pub fn group(label: impl Into<Label>, icon: Mark, rows: Vec<Self>) -> Self {
        Self::Group(label.into(), icon, rows)
    }
}

pub enum Label {
    Interface(&'static str),
    Literal(String),
}

impl From<&'static str> for Label {
    fn from(value: &'static str) -> Self {
        Self::Interface(value)
    }
}

impl From<String> for Label {
    fn from(value: String) -> Self {
        Self::Literal(value)
    }
}

impl Label {
    pub(super) fn localize(self, locale: super::locale::Locale) -> String {
        match self {
            Self::Interface(label) => locale.text(label).to_owned(),
            Self::Literal(label) => label,
        }
    }
}
