//! 合并不同窗口在配置文件中写入的插件设置。

use super::fields::read_bool;
use super::*;

const PLUGIN_ACTIVE: Field = Field {
    key: "active",
    read: |config, value, name, problems| {
        let Some(items) = value.as_object() else {
            problems.push(t!("config-plugin-invalid", field = name));
            return;
        };
        for (id, active) in items {
            if crate::plugin::valid_id(id) {
                if let Some(active) = read_bool(active, id, problems) {
                    config.plugins_active.insert(id.clone(), active);
                }
            } else {
                problems.push(t!("config-plugin-invalid", field = id.as_str()));
            }
        }
    },
    write: |config| {
        let active = &config.plugins_active;
        (!active.is_empty())
            .then(|| Json::object(active.iter().map(|(id, &on)| (id.as_str(), Json::Bool(on)))))
    },
};

const PLUGIN_SETTINGS: Field = Field {
    key: "settings",
    read: |config, value, name, problems| {
        let Some(plugins) = value.as_object() else {
            problems.push(t!("config-plugin-invalid", field = name));
            return;
        };
        for (id, values) in plugins {
            if let Some(values) = values.as_object().filter(|_| crate::plugin::valid_id(id)) {
                config.plugins_settings.insert(id.clone(), values.clone());
            } else {
                problems.push(t!("config-plugin-invalid", field = id.as_str()));
            }
        }
    },
    write: |config| {
        let settings = &config.plugins_settings;
        (!settings.is_empty()).then(|| {
            Json::object(
                settings
                    .iter()
                    .map(|(id, values)| (id.as_str(), Json::Object(values.clone()))),
            )
        })
    },
};

pub(super) const PLUGINS: &[Field] = &[
    Field {
        key: "enabled",
        read: |config, value, name, problems| {
            config.plugins_enabled = read_bool(value, name, problems)
        },
        write: |config| config.plugins_enabled.map(Json::Bool),
    },
    PLUGIN_ACTIVE,
    PLUGIN_SETTINGS,
];
pub(super) const PROJECT_PLUGINS: &[Field] = &[PLUGIN_ACTIVE];

pub(super) fn merge(
    field: &Field,
    new: &Config,
    base: &Config,
    old: Option<&Json>,
) -> Option<Json> {
    let new = (field.write)(new);
    let base = (field.write)(base);
    match field.key {
        "active" => merge_object(new.as_ref(), base.as_ref(), old, false),
        "settings" => merge_object(new.as_ref(), base.as_ref(), old, true),
        _ => new,
    }
}

fn merge_object(
    new: Option<&Json>,
    base: Option<&Json>,
    old: Option<&Json>,
    nested: bool,
) -> Option<Json> {
    let new = new.and_then(Json::as_object);
    let base = base.and_then(Json::as_object);
    let mut result = old.and_then(Json::as_object).cloned().unwrap_or_default();
    let keys = new
        .into_iter()
        .flat_map(|map| map.keys())
        .chain(base.into_iter().flat_map(|map| {
            map.keys()
                .filter(|key| new.is_none_or(|map| !map.contains_key(*key)))
        }));
    for key in keys {
        let new = new.and_then(|map| map.get(key));
        let base = base.and_then(|map| map.get(key));
        if new == base {
            continue;
        }
        let value = if nested {
            merge_object(new, base, result.get(key), false)
        } else {
            new.cloned()
        };
        if let Some(value) = value {
            result.insert(key.clone(), value);
        } else {
            result.remove(key);
        }
    }
    (!result.is_empty()).then_some(Json::Object(result))
}
