//! Built-in `?` command & shortcut reference and shared Settings keybind list.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HelpAction {
    Insert(&'static str),
    Clipboard(&'static str),
    OpenSettings,
    RefreshIndex,
    Info,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HelpItem {
    pub badge: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub action: HelpAction,
}

pub(super) const SETTINGS_KEYBINDS: [(&str, &str); 16] = [
    #[cfg(windows)]
    ("Alt+Space", "Show or hide"),
    #[cfg(target_os = "linux")]
    ("Desktop shortcut", "Open launcher"),
    ("?", "Command help"),
    ("↑ / ↓", "Select result"),
    ("=2+3*4", "Quick calculator"),
    ("Enter", "Open or copy"),
    ("cl <words>", "Clipboard search"),
    ("Ctrl+Enter", "Run as admin"),
    ("cl img", "Show images"),
    ("Ctrl+Shift+Enter", "Reveal in folder"),
    ("Ctrl+C", "Copy result or text"),
    ("Tab", "Complete or reuse"),
    ("Ctrl+R", "Refresh"),
    ("Ctrl+,", "Settings"),
    ("Ctrl+Tab", "Settings tabs"),
    ("Esc", "Close or cancel"),
    ("Ctrl+Q", "Quit Veltro"),
];

pub(super) const ITEMS: &[HelpItem] = &[
    HelpItem {
        badge: "=",
        title: "Quick calculator  (=2+3*4)",
        description: "Use + − × ÷ and parentheses. Enter copies the result.",
        action: HelpAction::Insert("="),
    },
    HelpItem {
        badge: "cl",
        title: "Clipboard history  (cl <words>)",
        description: "Search words in any order or use \"exact phrase\".",
        action: HelpAction::Clipboard("cl "),
    },
    HelpItem {
        badge: "IMG",
        title: "Clipboard images  (cl img / cl screenshot)",
        description: "Show copied images & screenshots from clipboard history",
        action: HelpAction::Clipboard("cl img"),
    },
    HelpItem {
        badge: "Ctrl+,",
        title: "Open Settings & keybinds",
        description: "Press Ctrl+Tab in Settings to switch tabs.",
        action: HelpAction::OpenSettings,
    },
    HelpItem {
        badge: "Ctrl+R",
        title: "Refresh index or clipboard",
        description: "Reload apps & config.toml, or refresh clipboard history in cl",
        action: HelpAction::RefreshIndex,
    },
    HelpItem {
        badge: "Enter",
        title: "Open app or copy result",
        description: "Launch selected app, copy clipboard item, or copy calculator result",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Ctrl+↵",
        title: "Run selected app as administrator",
        description: "Ctrl+Enter requests administrator privileges for apps.",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Ctrl+⇧+↵",
        title: "Reveal selected app in folder",
        description: "Ctrl+Shift+Enter opens the containing folder.",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Tab",
        title: "Autocomplete or reuse result",
        description: "Complete selected app name, or insert calculator result as =value",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Ctrl+C",
        title: "Copy selection or calculator result",
        description: "With no selection, copy the answer and keep Veltro open.",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "↑ / ↓",
        title: "Select previous or next result",
        description: "Move through the list, including results below the window.",
        action: HelpAction::Info,
    },
    #[cfg(windows)]
    HelpItem {
        badge: "Alt+Space",
        title: "Show or hide Veltro",
        description: "Windows uses Ctrl+Alt+Space if Alt+Space is taken.",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Ctrl+Tab",
        title: "Switch Settings tabs",
        description: "Switch between General and Keybinds in Settings.",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Ctrl+A",
        title: "Select all search text",
        description: "Use Ctrl+X to cut, Ctrl+C to copy and Ctrl+V to paste.",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Ctrl+← / →",
        title: "Move by word",
        description: "Ctrl+Backspace removes the previous word.",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Esc",
        title: "Dismiss launcher",
        description: "Dismiss the launcher, or cancel changes in Settings.",
        action: HelpAction::Info,
    },
    HelpItem {
        badge: "Ctrl+Q",
        title: "Quit Veltro",
        description: "Exit Veltro completely while the window is open",
        action: HelpAction::Info,
    },
];

pub(super) fn parse_query(query: &str) -> Option<&str> {
    query.trim_start().strip_prefix('?').map(str::trim)
}

pub(super) fn search(filter: &str) -> Vec<usize> {
    let terms: Vec<String> = filter
        .split_whitespace()
        .map(str::to_lowercase)
        .filter(|term| !term.is_empty())
        .collect();
    if terms.is_empty() {
        return (0..ITEMS.len()).collect();
    }
    ITEMS
        .iter()
        .enumerate()
        .filter_map(|(idx, item)| {
            let haystack = format!(
                "{} {} {}",
                item.badge.to_lowercase(),
                item.title.to_lowercase(),
                item.description.to_lowercase()
            );
            terms
                .iter()
                .all(|term| haystack.contains(term.as_str()))
                .then_some(idx)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_help_prefix_and_filters_commands_and_shortcuts() {
        assert_eq!(parse_query("chrome"), None);
        assert_eq!(parse_query("?"), Some(""));
        assert_eq!(parse_query("  ? admin  "), Some("admin"));

        assert_eq!(search("").len(), ITEMS.len());

        let admin = search("admin");
        assert_eq!(admin.len(), 1);
        assert_eq!(ITEMS[admin[0]].badge, "Ctrl+↵");

        let reveal = search("reveal");
        assert_eq!(reveal.len(), 1);
        assert_eq!(ITEMS[reveal[0]].badge, "Ctrl+⇧+↵");

        let calc = search("calc");
        assert!(calc.iter().any(|&i| ITEMS[i].badge == "="));

        let clip = search("exact clipboard");
        assert_eq!(clip.len(), 1);
        assert_eq!(ITEMS[clip[0]].badge, "cl");

        assert!(search("nonexistent-shortcut-xyz").is_empty());
    }

    #[test]
    fn settings_keybinds_reflect_admin_and_reveal_mapping() {
        assert!(
            SETTINGS_KEYBINDS
                .iter()
                .any(|&(k, d)| k == "Ctrl+Enter" && d.contains("admin"))
        );
        assert!(
            SETTINGS_KEYBINDS
                .iter()
                .any(|&(k, d)| k == "Ctrl+Shift+Enter" && d.contains("Reveal"))
        );
        assert!(SETTINGS_KEYBINDS.iter().any(|&(k, _)| k == "?"));
        assert!(SETTINGS_KEYBINDS.iter().any(|&(k, _)| k.starts_with('=')));
    }
}
