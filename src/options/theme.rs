use clap::ArgMatches;

// SPDX-FileCopyrightText: 2024 Christina Sørensen
// SPDX-License-Identifier: EUPL-1.2
//
// SPDX-FileCopyrightText: 2023-2024 Christina Sørensen, eza contributors
// SPDX-FileCopyrightText: 2014 Benjamin Sago
// SPDX-License-Identifier: MIT
use crate::options::parser::ShowWhen;
use crate::options::{Vars, vars};
use crate::output::color_scale::ColorScaleOptions;
use crate::theme::{Definitions, Options, UseColours};
use std::io::{self, IsTerminal};
use std::path::{Path, PathBuf};
use std::time::Duration;
use terminal_colorsaurus::{QueryOptions, ThemeMode, theme_mode};

use super::config::ThemeConfig;

impl Options {
    pub fn deduce<V: Vars>(matches: &ArgMatches, vars: &V) -> Self {
        let use_colours = UseColours::deduce(matches, vars);
        let colour_scale = ColorScaleOptions::deduce(matches, vars);
        let can_query = use_colours != UseColours::Never
            && io::stdout().is_terminal()
            && io::stdin().is_terminal()
            && !matches.get_flag("stdin");
        let theme_config = ThemeConfig::deduce(vars, can_query);

        let definitions = if use_colours == UseColours::Never {
            Definitions::default()
        } else {
            Definitions::deduce(vars)
        };

        Self {
            use_colours,
            colour_scale,
            definitions,
            theme_config,
        }
    }
}

/// Select an optional mode-specific theme, preserving the existing theme as fallback.
fn find_theme(dir: &Path, stem: &str) -> Option<PathBuf> {
    ["yml", "yaml"]
        .into_iter()
        .map(|ext| dir.join(format!("{stem}.{ext}")))
        .find(|path| path.is_file())
}

fn select_theme(
    dir: &Path,
    mode: Option<&str>,
    can_query: bool,
    detect: impl FnOnce() -> Option<ThemeMode>,
) -> Option<PathBuf> {
    let normal = find_theme(dir, "theme");
    let dark = || find_theme(dir, "theme-dark");
    let light = || find_theme(dir, "theme-light");
    match mode {
        Some("dark") => dark().or(normal),
        Some("light") => light().or(normal),
        Some("auto") if can_query && (dark().is_some() || light().is_some()) => match detect() {
            Some(ThemeMode::Dark) => dark().or(normal),
            Some(ThemeMode::Light) => light().or(normal),
            _ => normal,
        },
        _ => normal,
    }
}

fn detect_terminal_theme() -> Option<ThemeMode> {
    let mut options = QueryOptions::default();
    options.timeout = Duration::from_millis(100);
    theme_mode(options).ok()
}

impl ThemeConfig {
    fn deduce<V: Vars>(vars: &V, can_query: bool) -> Option<Self> {
        let dir = vars
            .get("EZA_CONFIG_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| dirs::config_dir().unwrap_or_default().join("eza"));
        let mode = vars.get(vars::EZA_THEME_MODE);
        select_theme(
            &dir,
            mode.as_deref().and_then(|mode| mode.to_str()),
            can_query,
            detect_terminal_theme,
        )
        .map(ThemeConfig::from_path)
    }
}

impl UseColours {
    fn deduce<V: Vars>(matches: &ArgMatches, vars: &V) -> Self {
        let default_value = match vars.get(vars::NO_COLOR) {
            Some(_) => Self::Never,
            None => Self::Automatic,
        };

        match matches.get_one("color").unwrap() {
            ShowWhen::Auto => default_value,
            ShowWhen::Always => Self::Always,
            ShowWhen::Never => Self::Never,
        }
    }
}

impl Definitions {
    fn deduce<V: Vars>(vars: &V) -> Self {
        let ls = vars
            .get(vars::LS_COLORS)
            .map(|e| e.to_string_lossy().to_string());
        let exa = vars
            .get_with_fallback(vars::EZA_COLORS, vars::EXA_COLORS)
            .map(|e| e.to_string_lossy().to_string());
        Self { ls, exa }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::options::{parser::test::mock_cli, vars::test::MockVars};
    use std::ffi::OsString;

    struct ThemeFixture(PathBuf);

    impl ThemeFixture {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "eza-theme-tests-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            std::fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn add(&self, filename: &str) -> PathBuf {
            let path = self.0.join(filename);
            std::fs::write(&path, "{}").unwrap();
            path
        }
    }

    impl Drop for ThemeFixture {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn theme_selection_is_opt_in_and_explicit_modes_do_not_probe() {
        let dir = ThemeFixture::new();
        let normal = dir.add("theme.yml");
        let dark = dir.add("theme-dark.yaml");
        let light = dir.add("theme-light.yml");
        for mode in [None, Some("default"), Some("unknown")] {
            assert_eq!(
                select_theme(&dir.0, mode, true, || panic!("unexpected probe")),
                Some(normal.clone())
            );
        }
        assert_eq!(
            select_theme(&dir.0, Some("dark"), false, || panic!("unexpected probe")),
            Some(dark)
        );
        assert_eq!(
            select_theme(&dir.0, Some("light"), true, || panic!("unexpected probe")),
            Some(light)
        );
    }

    #[test]
    fn auto_selects_mode_and_falls_back_without_terminal() {
        let dir = ThemeFixture::new();
        let normal = dir.add("theme.yml");
        let dark = dir.add("theme-dark.yml");
        let light = dir.add("theme-light.yml");
        assert_eq!(
            select_theme(&dir.0, Some("auto"), true, || Some(ThemeMode::Dark)),
            Some(dark)
        );
        assert_eq!(
            select_theme(&dir.0, Some("auto"), true, || Some(ThemeMode::Light)),
            Some(light)
        );
        assert_eq!(
            select_theme(&dir.0, Some("auto"), true, || None),
            Some(normal.clone())
        );
        assert_eq!(
            select_theme(&dir.0, Some("auto"), false, || panic!("unexpected probe")),
            Some(normal)
        );
    }

    #[test]
    fn auto_skips_query_without_variants_and_falls_back_when_one_is_missing() {
        let dir = ThemeFixture::new();
        let normal = dir.add("theme.yaml");
        assert_eq!(
            select_theme(&dir.0, Some("auto"), true, || panic!("unexpected probe")),
            Some(normal.clone())
        );
        dir.add("theme-dark.yml");
        assert_eq!(
            select_theme(&dir.0, Some("auto"), true, || Some(ThemeMode::Light)),
            Some(normal.clone())
        );
        assert_eq!(
            select_theme(&dir.0, Some("light"), true, || panic!("unexpected probe")),
            Some(normal)
        );
    }

    #[test]
    fn deduce_definitions() {
        let vars = MockVars {
            ..MockVars::default()
        };

        assert_eq!(
            Definitions::deduce(&vars),
            Definitions {
                ls: None,
                exa: None,
            }
        );
    }

    #[test]
    fn deduce_definitions_colors() {
        let mut vars = MockVars {
            ..MockVars::default()
        };

        vars.set(vars::LS_COLORS, &OsString::from("uR=1;34"));

        assert_eq!(
            Definitions::deduce(&vars),
            Definitions {
                ls: Some("uR=1;34".to_string()),
                exa: Some("uR=1;34".to_string()),
            }
        );
    }

    #[test]
    fn deduce_use_colors_no_color_env() {
        let vars = MockVars {
            no_colors: OsString::from("1"),
            ..MockVars::default()
        };

        assert_eq!(
            UseColours::deduce(&mock_cli(vec![""]), &vars),
            UseColours::Never
        );
    }

    #[test]
    fn deduce_use_colors_no_color_arg() {
        let vars = MockVars {
            ..MockVars::default()
        };

        assert_eq!(
            UseColours::deduce(&mock_cli(vec!["--color", "never"]), &vars),
            UseColours::Never
        );
    }

    #[test]
    fn deduce_use_colors_always() {
        let vars = MockVars {
            ..MockVars::default()
        };

        assert_eq!(
            UseColours::deduce(&mock_cli(vec!["--color", "always"]), &vars),
            UseColours::Always
        );
    }

    #[test]
    fn deduce_use_colors_auto() {
        let vars = MockVars {
            ..MockVars::default()
        };

        assert_eq!(
            UseColours::deduce(&mock_cli(vec!["--color", "auto"]), &vars),
            UseColours::Automatic
        );
    }
}
