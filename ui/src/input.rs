use memory::chat::ChatMessage;

pub fn should_submit(key: &str, shift: bool) -> bool {
    key == "enter" && !shift
}

pub fn is_paste_shortcut(key: &str, control: bool, platform: bool) -> bool {
    (control || platform) && key.eq_ignore_ascii_case("v")
}

pub fn insert_char(text: &mut String, ch: &str) {
    text.push_str(ch);
}

pub fn backspace(text: &mut String) {
    text.pop();
}

pub fn visible_messages(messages: &[ChatMessage]) -> impl Iterator<Item = &ChatMessage> {
    messages
        .iter()
        .filter(|message| !matches!(message, ChatMessage::System { .. }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_submits_without_shift() {
        assert!(should_submit("enter", false));
        assert!(!should_submit("enter", true));
        assert!(!should_submit("a", false));
    }

    #[test]
    fn detects_paste_shortcut() {
        assert!(is_paste_shortcut("v", true, false));
        assert!(is_paste_shortcut("V", false, true));
        assert!(!is_paste_shortcut("c", true, false));
    }

    #[test]
    fn edits_text() {
        let mut text = String::new();
        insert_char(&mut text, "hi");
        insert_char(&mut text, "!");
        backspace(&mut text);
        assert_eq!(text, "hi");
    }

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
