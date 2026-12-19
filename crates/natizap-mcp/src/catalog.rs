//! What `tools/list` answers: the tools natizap offers agents, each with
//! what it is for and the arguments it takes.

use serde_json::{Value, json};

use crate::tools::{CHATS_LISTED, CONTACTS_LISTED, MESSAGES_READ};

/// What `tools/list` answers: each tool's name, what it is for and the
/// arguments it takes, as JSON Schema.
pub(crate) fn catalog() -> Value {
    let chat = json!({
        "type": "string",
        "description": "The chat: its id from list_chats or list_contacts, a phone \
            number with country code, or a chat's or contact's name.",
    });
    let limit = |default: usize| json!({ "type": "integer", "minimum": 1, "description": format!("At most this many; {default} by default.") });
    let mut tools = json!([
        {
            "name": "list_chats",
            "title": "List chats",
            "description": "The user's WhatsApp chats, most recent first, with unread \
                counts and each one's latest message.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Only chats whose name holds this." },
                    "unread_only": { "type": "boolean", "description": "Only chats with unread messages." },
                    "include_archived": { "type": "boolean", "description": "Archived chats too." },
                    "limit": limit(CHATS_LISTED),
                },
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "list_contacts",
            "title": "List contacts",
            "description": "People the user knows on WhatsApp, with the name saved in \
                their address book, the name each chose, and their phone number.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Only people whose name or number holds this." },
                    "limit": limit(CONTACTS_LISTED),
                },
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "read_messages",
            "title": "Read messages",
            "description": "A chat's messages, oldest first, ending with the newest. \
                To read further back, call again with `before` set to the \
                `older_before` the previous page gave. Attachments natizap \
                downloaded name their `file`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chat": chat,
                    "limit": limit(MESSAGES_READ),
                    "before": { "type": "integer", "description": "Only messages sent before this Unix time, in seconds." },
                },
                "required": ["chat"],
            },
            "annotations": { "readOnlyHint": true },
        },
        {
            "name": "search_messages",
            "title": "Search messages",
            "description": "Messages holding a text, whatever its case, newest first, \
                in one chat or in all of them.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "The text to look for." },
                    "chat": chat,
                    "limit": limit(MESSAGES_READ),
                },
                "required": ["query"],
            },
            "annotations": { "readOnlyHint": true },
        },
    ]);
    if let Some(list) = tools.as_array_mut() {
        list.extend(sending(&chat));
    }
    tools
}

/// The tools that send, which the user may keep agents from.
fn sending(chat: &Value) -> [Value; 2] {
    [
        json!({
            "name": "send_message",
            "title": "Send a message",
            "description": "Sends a text message from the user's WhatsApp to a chat or \
                contact. WhatsApp formatting works: *bold*, _italic_, ~strike~.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chat": chat.clone(),
                    "text": { "type": "string", "description": "What to send." },
                },
                "required": ["chat", "text"],
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true },
        }),
        json!({
            "name": "send_file",
            "title": "Send a file",
            "description": "Sends a file from the computer natizap runs on to a chat or \
                contact, as the attach button does: photos and MP4 videos as such, \
                anything else as a document with its file name. Only files in the \
                folders the user lets agents send from are sent, up to 2 GB.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "chat": chat.clone(),
                    "path": { "type": "string", "description": "The file's full path on the computer natizap runs on; ~/ is the home folder." },
                    "caption": { "type": "string", "description": "Text sent with it." },
                },
                "required": ["chat", "path"],
            },
            "annotations": { "readOnlyHint": false, "destructiveHint": false, "openWorldHint": true },
        }),
    ]
}
