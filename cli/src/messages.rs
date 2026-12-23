use deepseek_sdk::chat::request::{ChatMessage, UserContent};

pub fn render_content(content: &UserContent) -> String {
    match content {
        UserContent::Text(text) => text.clone(),
        _ => serde_json::to_string(content).unwrap_or_else(|_| format!("{content:?}")),
    }
}

pub fn role(message: &ChatMessage) -> &'static str {
    match message {
        ChatMessage::System { .. } => "system",
        ChatMessage::User { .. } => "user",
        ChatMessage::Assistant { .. } => "assistant",
        ChatMessage::Tool { .. } => "tool",
        ChatMessage::LatestReminder { .. } => "reminder",
        _ => "message",
    }
}

pub fn render_message(message: &ChatMessage) -> String {
    match message {
        ChatMessage::System { content, .. } => format!("system: {content}"),
        ChatMessage::User { content, .. } => format!("user: {}", render_content(content)),
        ChatMessage::Assistant {
            content,
            tool_calls,
            ..
        } => {
            let mut parts = Vec::new();
            if let Some(content) = content.as_deref().map(str::trim).filter(|c| !c.is_empty()) {
                parts.push(content.to_string());
            }
            if let Some(tool_calls) = tool_calls {
                for call in tool_calls {
                    parts.push(format!(
                        "[tool call {}] {}({})",
                        call.id, call.function.name, call.function.arguments
                    ));
                }
            }
            if parts.is_empty() {
                "assistant: (empty)".to_string()
            } else {
                format!("assistant: {}", parts.join("\n"))
            }
        }
        ChatMessage::Tool {
            tool_call_id,
            content,
        } => format!("tool[{tool_call_id}]: {}", render_content(content)),
        ChatMessage::LatestReminder { content } => format!("reminder: {content}"),
        _ => format!("{}: {message:?}", role(message)),
    }
}

pub fn title_from_prompt(prompt: &str) -> Option<String> {
    let title = prompt.split_whitespace().collect::<Vec<_>>().join(" ");
    if title.is_empty() {
        return None;
    }
    const MAX_CHARS: usize = 60;
    if title.chars().count() <= MAX_CHARS {
        Some(title)
    } else {
        let truncated: String = title.chars().take(MAX_CHARS).collect();
        Some(format!("{truncated}..."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_short_title_from_prompt() {
        assert_eq!(
            title_from_prompt("  fix   tests "),
            Some("fix tests".to_string())
        );
        assert_eq!(title_from_prompt(" \n "), None);
        assert!(title_from_prompt(&"a".repeat(80)).unwrap().ends_with("..."));
    }

    #[test]
    fn renders_tool_messages() {
        let message = ChatMessage::Tool {
            tool_call_id: "call_1".to_string(),
            content: UserContent::text("output"),
        };
        assert_eq!(render_message(&message), "tool[call_1]: output");
    }
}
