//! Interface settings in the configuration file.

use super::*;

/// `ui` 一节。
pub(super) const UI: &[Field] = &[
    string_field!("font", ui_font),
    bool_field!("nativeWindowTabs", ui_window_tabs),
    bool_field!("animations", ui_animations),
    bool_field!("expandLongNames", ui_expand_long_names),
    Field {
        key: "size",
        hint: Hint::Number,
        read: |config, value, name, problems| {
            let label = t!("config-label-font-size");
            config.ui_size = read_number(value, name, Config::UI_SIZE_RANGE, label, problems)
        },
        write: |config| config.ui_size.map(number),
    },
    Field {
        key: "zoom",
        hint: Hint::Number,
        read: |config, value, name, problems| {
            let label = t!("config-label-zoom");
            config.ui_zoom = read_number(value, name, Config::ZOOM_RANGE, label, problems)
                .map(|zoom| zoom.round() as u16);
        },
        write: |config| config.ui_zoom.map(|zoom| number(f32::from(zoom))),
    },
    weight_field!(ui_font_weight),
    string_field!("backgroundImage", ui_background_image),
    Field {
        key: "backgroundOpacity",
        hint: Hint::Number,
        read: |config, value, name, problems| {
            let label = t!("config-label-background-opacity");
            let range = Config::BACKGROUND_OPACITY_RANGE;
            config.ui_background_opacity = read_number(value, name, range, label, problems);
        },
        write: |config| config.ui_background_opacity.map(number),
    },
    Field {
        key: "backgroundFit",
        hint: Hint::String,
        read: |config, value, name, problems| {
            config.ui_background_fit = match value.as_str() {
                Some("fill") => Some(BackgroundFit::Fill),
                Some("fit") => Some(BackgroundFit::Fit),
                Some("stretch") => Some(BackgroundFit::Stretch),
                Some("tile") => Some(BackgroundFit::Tile),
                _ => {
                    problems.push(t!("config-background-fit-invalid", name = name));
                    None
                }
            };
        },
        write: |config| {
            let value = match config.ui_background_fit? {
                BackgroundFit::Fill => "fill",
                BackgroundFit::Fit => "fit",
                BackgroundFit::Stretch => "stretch",
                BackgroundFit::Tile => "tile",
            };
            Some(Json::String(value.into()))
        },
    },
    Field {
        // `titleBarStyle` 在配置中是字符串，读入后只保留是否用系统的标题栏。
        key: "titleBarStyle",
        hint: Hint::String,
        read: |config, value, name, problems| match value.as_str() {
            Some("custom") => config.ui_native_title_bar = Some(false),
            Some("native") => config.ui_native_title_bar = Some(true),
            _ => problems.push(t!("config-title-bar-style-invalid", name = name)),
        },
        write: |config| {
            let native = config.ui_native_title_bar?;
            Some(Json::String(
                if native { "native" } else { "custom" }.into(),
            ))
        },
    },
];
