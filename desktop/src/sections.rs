//! The sections of a host and of a yard.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Overview,
    Settings,
    Environments,
    Repository,
}
impl Section {
    pub const ALL: [Self; 4] = [
        Self::Overview,
        Self::Settings,
        Self::Environments,
        Self::Repository,
    ];
    /// The title, which is also the name in the saved selection.
    pub fn title(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Settings => "Settings",
            Self::Environments => "Environments",
            Self::Repository => "Repository",
        }
    }
    pub fn icon(self, yard: bool) -> &'static str {
        match self {
            Self::Overview if yard => "veranda-yard-symbolic",
            Self::Overview => "veranda-server-symbolic",
            Self::Settings => "veranda-settings-symbolic",
            Self::Environments => "veranda-environments-symbolic",
            Self::Repository => "veranda-repository-symbolic",
        }
    }
    /// The sections of a yard or of a host, in order. A section stays when the host does not
    /// offer its function: it then says which side to update.
    pub fn of(yard: bool) -> &'static [Self] {
        if yard {
            &[Self::Overview, Self::Settings, Self::Environments]
        } else {
            &[Self::Overview, Self::Settings, Self::Repository]
        }
    }
    /// The section of a saved or clicked title; Overview if this object has none of that title.
    pub fn named(title: &str, yard: bool) -> Self {
        let mut known = Self::of(yard).iter().copied();
        known
            .find(|section| section.title() == title)
            .unwrap_or(Self::Overview)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_title_that_the_object_does_not_have_leads_to_the_overview() {
        assert_eq!(Section::named("Settings", true), Section::Settings);
        assert_eq!(Section::named("Repository", false), Section::Repository);
        for (title, yard) in [
            ("Repository", true),
            ("Environments", false),
            // Tabs of an earlier Veranda, as the saved selection holds them.
            ("Diagnostics", true),
            ("Sync", false),
            ("", false),
        ] {
            assert_eq!(Section::named(title, yard), Section::Overview, "{title}");
        }
    }
}
