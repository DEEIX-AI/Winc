//! Execute Winc AI requests using the editor's cancellable process runner.

use std::process::{Command, Stdio};
use std::time::Duration;

use winc_ai::{Endpoint, Message, ResponseError};
use winc_ai::{decode_message, prepare_request};
use winc_editor::http::{RESPONSE_ARGS, SendError, parse_response};
use winc_editor::shell::{Cancel, CommandError as RunError, run_command};

const TIMEOUT_GRACE: Duration = Duration::from_secs(5);

/// Resolve provider credentials from the system store. Call on a background
/// thread because the operating system may display an access prompt.
pub(crate) fn resolve_endpoint(config: &winc_config::Config) -> Result<Option<Endpoint>, String> {
    let Some(mut endpoint) = Endpoint::from_config(config) else {
        return Ok(None);
    };
    if endpoint.api_key.is_none() && config.ai_keychain_api_key {
        endpoint.api_key = Some(
            crate::credentials::find_ai_key(config)
                .ok_or_else(|| winc_i18n::t!("winc-ai-credentials-unavailable").to_owned())?,
        );
    }
    for name in &config.ai_keychain_headers {
        let value = crate::credentials::find_ai_header(config, name)
            .ok_or_else(|| winc_i18n::t!("winc-ai-credentials-unavailable").to_owned())?;
        endpoint
            .headers
            .retain(|key, _| !key.eq_ignore_ascii_case(name));
        endpoint.headers.insert(name.clone(), value);
    }
    Ok(Some(endpoint))
}

/// Failure while requesting a model response.
#[derive(Debug)]
pub enum AiError {
    /// The HTTP request could not be completed.
    Send(SendError),
    /// The server returned an unsuccessful HTTP status.
    Status(u16, Option<String>),
    /// The response did not contain generated text.
    Empty,
}

/// Describe a failed request for display in Winc AI.
pub fn describe(error: AiError) -> String {
    match error {
        AiError::Send(error) => crate::app::editor::http::send_error(&error),
        AiError::Status(status, Some(message)) => format!("HTTP {status}: {message}"),
        AiError::Status(status, None) => format!("HTTP {status}"),
        AiError::Empty => winc_i18n::t!("winc-ai-empty").to_owned(),
    }
}

/// Request a single response using the configured endpoint.
///
/// # Errors
/// Returns an error when the request or response fails.
pub fn complete(
    endpoint: &Endpoint,
    system: &str,
    input: &str,
    curl: Command,
    cancel: &Cancel,
) -> Result<String, AiError> {
    complete_messages(endpoint, system, &[Message::user(input)], curl, cancel)
        .map(|message| message.text)
}

/// Request a response to the supplied conversation on a background thread.
///
/// # Errors
/// Returns an error when the request or response fails.
pub fn complete_messages(
    endpoint: &Endpoint,
    system: &str,
    messages: &[Message],
    mut curl: Command,
    cancel: &Cancel,
) -> Result<Message, AiError> {
    let config = prepare_request(endpoint, system, messages);
    curl.args(RESPONSE_ARGS)
        .args(["--max-time", &endpoint.timeout.to_string()])
        .args(["--proto", "=http,https"])
        .args(["--config", "-"])
        .stderr(Stdio::piped());
    let timeout = Duration::from_secs(endpoint.timeout) + TIMEOUT_GRACE;
    let output = run_command(&mut curl, config.into_bytes(), timeout, cancel).map_err(|e| {
        AiError::Send(match e {
            RunError::Spawn(e) => SendError::Spawn(e),
            RunError::Timeout => SendError::Timeout,
            RunError::TooLarge => SendError::TooLarge,
            RunError::Cancelled => SendError::Cancelled,
        })
    })?;
    if !output.status.success() {
        return Err(AiError::Send(SendError::Curl {
            code: output.status.code(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        }));
    }
    let response = parse_response(&output.stdout).ok_or(AiError::Send(SendError::Invalid))?;
    decode_message(endpoint, response.status, &response.body).map_err(|e| match e {
        ResponseError::Status(status, message) => AiError::Status(status, message),
        ResponseError::Empty => AiError::Empty,
    })
}
