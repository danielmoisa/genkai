use memory::chat::ChatMessage;

pub fn visible_messages(messages: &[ChatMessage]) -> impl Iterator<Item = &ChatMessage> {
    messages
        .iter()
        .filter(|message| !matches!(message, ChatMessage::System { .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_system_prompt() {
        let messages = vec![
            ChatMessage::System {
                content: "sys".to_string(),
                name: None,
            },
            ChatMessage::User {
                content: memory::chat::UserContent::text("hello"),
                name: None,
            },
        ];
        assert_eq!(visible_messages(&messages).count(), 1);
    }
}
