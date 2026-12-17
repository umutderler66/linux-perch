//! Pure-Rust single-line and multi-line UTF-8 text inputs.

#[derive(Clone, Debug, Default)]
pub struct TextField {
    pub text: String,
    pub cursor: usize,
    pub focused: bool,
}

impl TextField {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_text(s: impl Into<String>) -> Self {
        let text = s.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            focused: false,
        }
    }

    pub fn set_text(&mut self, s: impl Into<String>) {
        self.text = s.into();
        self.cursor = self.text.len();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    pub fn insert_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        let idx = self.clamp_boundary(self.cursor);
        self.text.insert(idx, ch);
        self.cursor = idx + ch.len_utf8();
    }

    pub fn insert_str(&mut self, s: &str) {
        let filtered: String = s.chars().filter(|c| !c.is_control() || *c == ' ').collect();
        let idx = self.clamp_boundary(self.cursor);
        self.text.insert_str(idx, &filtered);
        self.cursor = idx + filtered.len();
    }

    pub fn backspace(&mut self) {
        let idx = self.clamp_boundary(self.cursor);
        if idx == 0 {
            return;
        }
        if let Some((prev, _)) = self.text[..idx].char_indices().next_back() {
            self.text.drain(prev..idx);
            self.cursor = prev;
        }
    }

    pub fn delete(&mut self) {
        let idx = self.clamp_boundary(self.cursor);
        if idx >= self.text.len() {
            return;
        }
        if let Some(ch) = self.text[idx..].chars().next() {
            self.text.drain(idx..idx + ch.len_utf8());
        }
    }

    pub fn move_left(&mut self) {
        let idx = self.clamp_boundary(self.cursor);
        if idx > 0
            && let Some((prev, _)) = self.text[..idx].char_indices().next_back()
        {
            self.cursor = prev;
        }
    }

    pub fn move_right(&mut self) {
        let idx = self.clamp_boundary(self.cursor);
        if idx < self.text.len()
            && let Some(ch) = self.text[idx..].chars().next()
        {
            self.cursor = idx + ch.len_utf8();
        }
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.len();
    }

    fn clamp_boundary(&self, pos: usize) -> usize {
        let mut p = pos.min(self.text.len());
        while p > 0 && !self.text.is_char_boundary(p) {
            p -= 1;
        }
        p
    }
}

#[derive(Clone, Debug, Default)]
pub struct TextBox {
    pub text: String,
    pub cursor: usize,
    pub focused: bool,
}

impl TextBox {
    pub fn with_text(s: impl Into<String>) -> Self {
        let text = s.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            focused: false,
        }
    }

    pub fn insert_char(&mut self, ch: char) {
        if ch == '\r' {
            return;
        }
        if ch.is_control() && ch != '\n' && ch != '\t' {
            return;
        }
        let idx = self.clamp_boundary(self.cursor);
        self.text.insert(idx, ch);
        self.cursor = idx + ch.len_utf8();
    }

    pub fn insert_newline(&mut self) {
        self.insert_char('\n');
    }

    pub fn insert_str(&mut self, s: &str) {
        let filtered: String = s
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t' || *c == ' ')
            .collect();
        let idx = self.clamp_boundary(self.cursor);
        self.text.insert_str(idx, &filtered);
        self.cursor = idx + filtered.len();
    }

    pub fn backspace(&mut self) {
        let idx = self.clamp_boundary(self.cursor);
        if idx == 0 {
            return;
        }
        if let Some((prev, _)) = self.text[..idx].char_indices().next_back() {
            self.text.drain(prev..idx);
            self.cursor = prev;
        }
    }

    pub fn delete(&mut self) {
        let idx = self.clamp_boundary(self.cursor);
        if idx >= self.text.len() {
            return;
        }
        if let Some(ch) = self.text[idx..].chars().next() {
            self.text.drain(idx..idx + ch.len_utf8());
        }
    }

    pub fn move_left(&mut self) {
        let idx = self.clamp_boundary(self.cursor);
        if idx > 0
            && let Some((prev, _)) = self.text[..idx].char_indices().next_back()
        {
            self.cursor = prev;
        }
    }

    pub fn move_right(&mut self) {
        let idx = self.clamp_boundary(self.cursor);
        if idx < self.text.len()
            && let Some(ch) = self.text[idx..].chars().next()
        {
            self.cursor = idx + ch.len_utf8();
        }
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.text.len();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    fn clamp_boundary(&self, pos: usize) -> usize {
        let mut p = pos.min(self.text.len());
        while p > 0 && !self.text.is_char_boundary(p) {
            p -= 1;
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_field_handles_turkish_utf8_edits() {
        let mut f = TextField::new();
        for c in "çğışöü".chars() {
            f.insert_char(c);
        }
        assert_eq!(f.text, "çğışöü");
        f.move_left();
        f.backspace();
        assert_eq!(f.text, "çğışü");
    }
}
