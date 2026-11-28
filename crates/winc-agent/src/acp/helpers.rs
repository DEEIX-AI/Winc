use super::*;

pub(super) fn parse_available_commands(entries: &[Value]) -> Vec<SlashCommand> {
    let mut commands = Vec::new();
    let mut seen = HashSet::new();
    for entry in entries.iter().take(256) {
        let Some(raw_name) = entry["name"].as_str() else {
            continue;
        };
        let name = raw_name.trim().trim_start_matches('/');
        if name.is_empty() || name.chars().any(char::is_whitespace) {
            continue;
        }
        let name: String = prefix(name, 128).into();
        if !seen.insert(name.to_ascii_lowercase()) {
            continue;
        }
        let description: String = prefix(
            entry["description"].as_str().unwrap_or_default().trim(),
            512,
        )
        .into();
        let input_hint = entry["input"]["hint"]
            .as_str()
            .map(str::trim)
            .filter(|hint| !hint.is_empty())
            .map(|hint| prefix(hint, 256).into());
        commands.push(SlashCommand {
            name,
            description,
            input_hint,
        });
    }
    commands
}

pub(super) fn parse_select_options(option: &Value) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    let Some(entries) = option["options"].as_array() else {
        return out;
    };
    let mut push_one = |entry: &Value| {
        if let Some(value) = entry["value"].as_str() {
            let name = entry["name"].as_str().unwrap_or(value);
            let description = entry["description"].as_str().unwrap_or_default();
            out.push((
                prefix(value, 128).into(),
                prefix(name, 256).into(),
                prefix(description, 512).into(),
            ));
        }
    };
    for entry in entries {
        if let Some(grouped) = entry["options"].as_array() {
            for item in grouped {
                push_one(item);
            }
        } else {
            push_one(entry);
        }
    }
    out
}

pub(super) fn parse_enum_options(schema: &Value) -> Vec<ElicitationOption> {
    if let Some(list) = schema["oneOf"]
        .as_array()
        .or_else(|| schema["anyOf"].as_array())
    {
        return list
            .iter()
            .filter_map(|entry| {
                let value = entry["const"].as_str()?;
                let label = entry["title"].as_str().unwrap_or(value);
                let description = entry["description"].as_str().unwrap_or_default();
                Some(ElicitationOption {
                    value: prefix(value, 512).into(),
                    label: prefix(label, 512).into(),
                    description: prefix(description, 1024).into(),
                })
            })
            .collect();
    }
    if let Some(values) = schema["enum"].as_array() {
        let names = schema["enumNames"].as_array();
        return values
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| {
                let value = entry.as_str()?;
                let label = names
                    .and_then(|list| list.get(index))
                    .and_then(Value::as_str)
                    .unwrap_or(value);
                Some(ElicitationOption {
                    value: prefix(value, 512).into(),
                    label: prefix(label, 512).into(),
                    description: String::new(),
                })
            })
            .collect();
    }
    Vec::new()
}

pub(super) fn natural_field_key(key: &str) -> (String, u64, String) {
    let digits_start = key.find(|c: char| c.is_ascii_digit()).unwrap_or(key.len());
    let rest = &key[digits_start..];
    let digits_end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let number = rest[..digits_end].parse::<u64>().unwrap_or(u64::MAX);
    (
        key[..digits_start].to_owned(),
        number,
        rest[digits_end..].to_owned(),
    )
}

pub(super) fn parse_elicitation_fields(schema: &Value) -> Vec<ElicitationField> {
    let Some(properties) = schema["properties"].as_object() else {
        return Vec::new();
    };
    let required: HashSet<&str> = schema["required"]
        .as_array()
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let mut keys: Vec<&String> = properties.keys().collect();
    keys.sort_by(|a, b| {
        natural_field_key(a)
            .cmp(&natural_field_key(b))
            .then_with(|| a.cmp(b))
    });

    let mut fields = Vec::new();
    for key in keys.into_iter().take(64) {
        let prop = &properties[key];
        let title = prop["title"].as_str().unwrap_or(key.as_str());
        let description = prop["description"].as_str().unwrap_or_default();
        let is_required = required.contains(key.as_str());
        let field_type = prop["type"].as_str().unwrap_or("string");
        let (kind, default_text, default_values, default_bool) = match field_type {
            "array" => {
                let options = parse_enum_options(&prop["items"]);
                let defaults = prop["default"]
                    .as_array()
                    .map(|list| {
                        list.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                (
                    ElicitationFieldKind::MultiSelect(options),
                    None,
                    defaults,
                    None,
                )
            }
            "boolean" => (
                ElicitationFieldKind::Boolean,
                None,
                Vec::new(),
                prop["default"].as_bool(),
            ),
            "integer" | "number" => {
                let default = prop["default"]
                    .as_i64()
                    .map(|n| n.to_string())
                    .or_else(|| prop["default"].as_f64().map(|n| n.to_string()));
                (
                    ElicitationFieldKind::Number {
                        integer: field_type == "integer",
                    },
                    default,
                    Vec::new(),
                    None,
                )
            }
            _ => {
                let options = parse_enum_options(prop);
                let default = prop["default"].as_str().map(str::to_owned);
                if options.is_empty() {
                    (ElicitationFieldKind::Text, default, Vec::new(), None)
                } else {
                    (
                        ElicitationFieldKind::SingleSelect(options),
                        default,
                        Vec::new(),
                        None,
                    )
                }
            }
        };
        fields.push(ElicitationField {
            name: prefix(key, 128).into(),
            title: prefix(title, 512).into(),
            description: prefix(description, 1024).into(),
            required: is_required,
            kind,
            default_text,
            default_values,
            default_bool,
        });
    }
    fields
}

impl AcpClient<'_> {
    pub(super) fn session(&self, id: String) -> Session {
        let title = self.titles.get(&id).cloned().unwrap_or_default();
        Session {
            id,
            cwd: self.root.clone(),
            title,
            model: None,
            effort: None,
        }
    }

    pub(super) fn emit_session_meta(
        &mut self,
        session_id: &str,
        result: &Value,
        events: &mut Vec<Event>,
    ) {
        if let Some(tier) = result["_meta"]["antigravity"]["tier"]["name"]
            .as_str()
            .filter(|name| !name.trim().is_empty())
        {
            events.push(Event::AccountTier(Some(prefix(tier, 128).into())));
        }
        self.apply_session_config(session_id, result, events);
    }

    pub(super) fn reject_or_auth(&self, id: u64, error: Option<i64>, events: &mut Vec<Event>) {
        events.push(Event::RequestFailed(
            id,
            error.map_or(Failure::Protocol, Failure::Rejected),
        ));
        if error == Some(ACP_AUTH_REQUIRED) {
            events.push(Event::Ready {
                login_required: true,
            });
        }
    }
}

pub(super) fn content_text(content: &Value) -> Option<&str> {
    content["text"]
        .as_str()
        .or_else(|| content["resource"]["text"].as_str())
        .filter(|text| !text.is_empty())
}

pub(super) fn apply_tool_update(item: &mut Item, update: &Value) {
    if let Some(title) = update["title"]
        .as_str()
        .filter(|s| !s.is_empty())
        .or_else(|| update["name"].as_str().filter(|s| !s.is_empty()))
    {
        item.text = prefix(title, 1024).into();
    }
    if let Some(kind) = update["kind"].as_str() {
        item.kind = match kind {
            "read" => ItemKind::Read,
            "search" => ItemKind::Search,
            "execute" => ItemKind::Command,
            _ => ItemKind::Tool,
        };
    }
    if let Some(status) = update["status"].as_str() {
        item.status = match status {
            "pending" => "pending",
            "in_progress" => "inProgress",
            "completed" => "completed",
            "failed" => "failed",
            _ => "",
        }
        .into();
    }
    if let Some(content) = update["content"].as_array() {
        item.output.clear();
        for block in content {
            if let Some(text) = block["content"]["text"]
                .as_str()
                .or_else(|| block["newText"].as_str())
            {
                if !item.output.is_empty() && item.output.len() < MAX_TOOL_OUTPUT {
                    item.output.push('\n');
                }
                item.output
                    .push_str(prefix(text, MAX_TOOL_OUTPUT - item.output.len()));
            }
        }
    } else if item.output.is_empty()
        && let Some(output) = update["rawOutput"]["output"]
            .as_str()
            .or_else(|| update["rawOutput"].as_str())
            .filter(|s| !s.is_empty())
    {
        item.output = prefix(output, MAX_TOOL_OUTPUT).into();
    }
}

pub(super) fn format_plan_entries(update: &Value) -> Option<String> {
    let entries = update["entries"].as_array()?;
    let mut text = String::new();
    for entry in entries {
        if let Some(content) = entry["content"].as_str() {
            let row = format!(
                "- {}: {content}\n",
                entry["status"].as_str().unwrap_or("pending")
            );
            text.push_str(prefix(&row, MAX_TEXT - text.len()));
        }
    }
    Some(text)
}

pub(super) fn strip_windows_drive_leading_slash(path: &str) -> &str {
    let bytes = path.as_bytes();
    if bytes.len() >= 3
        && matches!(bytes[0], b'/' | b'\\')
        && bytes[1].is_ascii_alphabetic()
        && bytes[2] == b':'
        && (bytes.len() == 3 || matches!(bytes[3], b'/' | b'\\'))
    {
        &path[1..]
    } else {
        path
    }
}

pub(super) fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_nibble(bytes[i + 1]), hex_nibble(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| input.to_owned())
}

pub(super) fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

pub(super) fn normalize_acp_path(raw: &str) -> PathBuf {
    let trimmed = raw.trim();
    let (from_uri, stripped) = if let Some(rest) = trimmed
        .strip_prefix("file://localhost")
        .filter(|rest| rest.starts_with('/'))
    {
        (true, rest)
    } else if let Some(rest) = trimmed.strip_prefix("file://") {
        (true, rest)
    } else {
        (false, trimmed)
    };
    let decoded;
    let path_str = if from_uri {
        decoded = percent_decode(stripped);
        decoded.as_str()
    } else {
        stripped
    };
    PathBuf::from(strip_windows_drive_leading_slash(path_str))
}

pub(super) fn lexical_root_key(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let mut normalized = strip_windows_drive_leading_slash(text).replace('\\', "/");
    let is_windows_drive = normalized.len() >= 2
        && normalized.as_bytes()[0].is_ascii_alphabetic()
        && normalized.as_bytes()[1] == b':';
    while normalized.len() > 1 && normalized.ends_with('/') {
        if is_windows_drive && normalized.len() == 3 {
            break;
        }
        normalized.pop();
    }
    if is_windows_drive {
        normalized.make_ascii_lowercase();
    }
    Some(normalized)
}

pub(super) fn same_root(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    if let Ok(real_a) = winc_config::files::canonicalize(a) {
        if real_a == b {
            return true;
        }
        if let Ok(real_b) = winc_config::files::canonicalize(b)
            && real_a == real_b
        {
            return true;
        }
    }
    matches!((lexical_root_key(a), lexical_root_key(b)), (Some(ka), Some(kb)) if ka == kb)
}

pub(super) fn tool_key(id: &str) -> String {
    format!("tool:{id}")
}

pub(super) fn make_item(id: String, kind: ItemKind, text: String) -> Item {
    Item {
        id,
        kind,
        text,
        output: String::new(),
        status: String::new(),
        files: vec![],
        file_stats: vec![],
    }
}
