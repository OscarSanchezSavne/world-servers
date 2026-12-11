use bevy::ecs::resource::Resource;

#[derive(Resource)]
pub struct ServerFilterState {
    pub minimized: bool,
    pub directory_open: bool,
    pub edit_ip: Option<String>,
    pub edit_alias: String,
    pub edit_error: Option<String>,
    pub search: String,
    pub show_registered: bool,
    pub show_external: bool,
    pub directory_search: String,
    pub editing_new_ip: bool,
}

impl Default for ServerFilterState {
    
    fn default() -> Self {
        Self { minimized: false, directory_open: false, edit_ip: None, edit_alias: String::new(), edit_error: None,
            search: String::new(), show_registered: true, show_external: true, directory_search: String::new(), editing_new_ip: false }
    }

}

impl ServerFilterState {
    /// Open the shared alias editor for a specific observed IP.
    pub fn edit_existing_alias(&mut self, ip: &str, alias: Option<&str>) {
        self.edit_ip = Some(ip.to_owned());
        self.edit_alias = alias.unwrap_or_default().to_owned();
        self.edit_error = None;
        self.editing_new_ip = false;
        self.directory_open = false;
    }
}

#[cfg(test)]
mod tests {
    use super::ServerFilterState;

    #[test]
    fn editing_another_ip_resets_the_previous_draft_and_error() {
        let mut state = ServerFilterState::default();
        state.edit_existing_alias("192.0.2.1", Some("First"));
        state.edit_alias = "Unsaved".into();
        state.edit_error = Some("Previous error".into());
        state.editing_new_ip = true;
        state.directory_open = true;

        state.edit_existing_alias("192.0.2.2", Some("Second"));
        assert_eq!(state.edit_ip.as_deref(), Some("192.0.2.2"));
        assert_eq!(state.edit_alias, "Second");
        assert!(state.edit_error.is_none());
        assert!(!state.editing_new_ip);
        assert!(!state.directory_open);

        state.edit_existing_alias("192.0.2.3", None);
        assert!(state.edit_alias.is_empty());
    }
}
