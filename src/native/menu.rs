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
    Item(String, Mark, bool, T),
    Group(String, Mark, Vec<Self>),
    Separator,
}

impl<T> Row<T> {
    pub fn item(label: impl Into<String>, icon: Mark, action: T) -> Self {
        Self::choice(label, icon, false, action)
    }

    pub fn choice(label: impl Into<String>, icon: Mark, checked: bool, action: T) -> Self {
        Self::Item(label.into(), icon, checked, action)
    }

    pub fn group(label: impl Into<String>, icon: Mark, rows: Vec<Self>) -> Self {
        Self::Group(label.into(), icon, rows)
    }
}
