//! Small readers for the JSON payload of a [`SupervisorMessage`].
//!
//! The worker end never owns a serializer: it reads the fields the supervisor
//! sends. These helpers keep the payload type out of every signature so the
//! crate needs no direct `serde_json` dependency.

use nirman_worker_ipc::SupervisorMessage;

/// A string payload field, or `None` when it is absent or not a string.
pub(crate) fn field_str<'a>(message: &'a SupervisorMessage, field: &str) -> Option<&'a str> {
    message.payload.get(field).and_then(|value| value.as_str())
}

/// An unsigned payload field, or `None` when it is absent or not a number.
pub(crate) fn field_u64(message: &SupervisorMessage, field: &str) -> Option<u64> {
    message.payload.get(field).and_then(|value| value.as_u64())
}

/// A string payload field, defaulting to the empty string.
pub(crate) fn field_str_or_empty(message: &SupervisorMessage, field: &str) -> String {
    field_str(message, field).unwrap_or_default().to_owned()
}

/// Every string element of an array payload field.
pub(crate) fn field_strings(message: &SupervisorMessage, field: &str) -> Vec<String> {
    message
        .payload
        .get(field)
        .and_then(|value| value.as_array())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}
