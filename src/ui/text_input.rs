//! Pure-Rust single-line and multi-line UTF-8 text inputs.

#[derive(Clone, Debug, Default)]
pub struct TextField {
    pub text: String,
    pub cursor: usize,
    pub focused: bool,
    pub selected_all: bool,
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
            selected_all: false,
        }
    }

    pub fn set_text(&mut self, s: impl Into<String>) {
        self.text = s.into();
        self.cursor = self.text.len();
        self.selected_all = false;
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.selected_all = false;
    }

    pub fn select_all(&mut self) {
        self.selected_all = !self.text.is_empty();
        self.cursor = self.text.len();
    }

    pub fn display_with_caret(&self) -> String {
        if !self.focused {
            return self.text.clone();
        }
        let idx = self.clamp_boundary(self.cursor);
        let mut out = String::with_capacity(self.text.len() + 1);
        out.push_str(&self.text[..idx]);
        out.push('|');
        out.push_str(&self.text[idx..]);
        out
    }

    pub fn insert_char(&mut self, ch: char) {
        if ch.is_control() {
            return;
        }
        if self.selected_all {
            self.text.clear();
            self.cursor = 0;
            self.selected_all = false;
        }
        let idx = self.clamp_boundary(self.cursor);
        self.text.insert(idx, ch);
        self.cursor = idx + ch.len_utf8();
    }

    pub fn insert_str(&mut self, s: &str) {
        let mut filtered = String::with_capacity(s.len());
        for c in s.chars() {
            if c == '\n' || c == '\t' {
                filtered.push(' ');
            } else if !c.is_control() || c == ' ' {
                filtered.push(c);
            }
        }
        if filtered.is_empty() {
            return;
        }
        if self.selected_all {
            self.text.clear();
            self.cursor = 0;
            self.selected_all = false;
        }
        let idx = self.clamp_boundary(self.cursor);
        self.text.insert_str(idx, &filtered);
        self.cursor = idx + filtered.len();
    }

    pub fn backspace(&mut self) {
        if self.selected_all {
            self.clear();
            return;
        }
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
        if self.selected_all {
            self.clear();
            return;
        }
        let idx = self.clamp_boundary(self.cursor);
        if idx >= self.text.len() {
            return;
        }
        if let Some(ch) = self.text[idx..].chars().next() {
            self.text.drain(idx..idx + ch.len_utf8());
        }
    }

    pub fn move_left(&mut self) {
        self.selected_all = false;
        let idx = self.clamp_boundary(self.cursor);
        if idx > 0
            && let Some((prev, _)) = self.text[..idx].char_indices().next_back()
        {
            self.cursor = prev;
        }
    }

    pub fn move_right(&mut self) {
        self.selected_all = false;
        let idx = self.clamp_boundary(self.cursor);
        if idx < self.text.len()
            && let Some(ch) = self.text[idx..].chars().next()
        {
            self.cursor = idx + ch.len_utf8();
        }
    }

    pub fn home(&mut self) {
        self.selected_all = false;
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.selected_all = false;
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
    pub selected_all: bool,
}

impl TextBox {
    pub fn with_text(s: impl Into<String>) -> Self {
        let text = s.into();
        let cursor = text.len();
        Self {
            text,
            cursor,
            focused: false,
            selected_all: false,
        }
    }

    pub fn set_text(&mut self, s: impl Into<String>) {
        self.text = s.into();
        self.cursor = self.text.len();
        self.selected_all = false;
    }

    pub fn select_all(&mut self) {
        self.selected_all = !self.text.is_empty();
        self.cursor = self.text.len();
    }

    pub fn display_with_caret(&self) -> String {
        if !self.focused {
            return self.text.clone();
        }
        let idx = self.clamp_boundary(self.cursor);
        let mut out = String::with_capacity(self.text.len() + 1);
        out.push_str(&self.text[..idx]);
        out.push('|');
        out.push_str(&self.text[idx..]);
        out
    }

    pub fn cursor_line(&self) -> usize {
        let idx = self.clamp_boundary(self.cursor);
        self.text[..idx].bytes().filter(|&b| b == b'\n').count()
    }

    pub fn insert_char(&mut self, ch: char) {
        if ch == '\r' {
            return;
        }
        if ch.is_control() && ch != '\n' && ch != '\t' {
            return;
        }
        if self.selected_all {
            self.text.clear();
            self.cursor = 0;
            self.selected_all = false;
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
        if filtered.is_empty() {
            return;
        }
        if self.selected_all {
            self.text.clear();
            self.cursor = 0;
            self.selected_all = false;
        }
        let idx = self.clamp_boundary(self.cursor);
        self.text.insert_str(idx, &filtered);
        self.cursor = idx + filtered.len();
    }

    pub fn backspace(&mut self) {
        if self.selected_all {
            self.clear();
            return;
        }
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
        if self.selected_all {
            self.clear();
            return;
        }
        let idx = self.clamp_boundary(self.cursor);
        if idx >= self.text.len() {
            return;
        }
        if let Some(ch) = self.text[idx..].chars().next() {
            self.text.drain(idx..idx + ch.len_utf8());
        }
    }

    pub fn move_left(&mut self) {
        self.selected_all = false;
        let idx = self.clamp_boundary(self.cursor);
        if idx > 0
            && let Some((prev, _)) = self.text[..idx].char_indices().next_back()
        {
            self.cursor = prev;
        }
    }

    pub fn move_right(&mut self) {
        self.selected_all = false;
        let idx = self.clamp_boundary(self.cursor);
        if idx < self.text.len()
            && let Some(ch) = self.text[idx..].chars().next()
        {
            self.cursor = idx + ch.len_utf8();
        }
    }

    pub fn move_up(&mut self) {
        self.selected_all = false;
        let idx = self.clamp_boundary(self.cursor);
        let cur_line_start = self.text[..idx].rfind('\n').map(|p| p + 1).unwrap_or(0);
        if cur_line_start == 0 {
            self.cursor = 0;
            return;
        }
        let col_chars = self.text[cur_line_start..idx].chars().count();
        let prev_line_end = cur_line_start - 1;
        let prev_line_start = self.text[..prev_line_end]
            .rfind('\n')
            .map(|p| p + 1)
            .unwrap_or(0);
        let prev_line = &self.text[prev_line_start..prev_line_end];
        let offset = prev_line
            .char_indices()
            .nth(col_chars)
            .map(|(i, _)| i)
            .unwrap_or(prev_line.len());
        self.cursor = prev_line_start + offset;
    }

    pub fn move_down(&mut self) {
        self.selected_all = false;
        let idx = self.clamp_boundary(self.cursor);
        let cur_line_start = self.text[..idx].rfind('\n').map(|p| p + 1).unwrap_or(0);
        let col_chars = self.text[cur_line_start..idx].chars().count();
        let Some(rel_nl) = self.text[idx..].find('\n') else {
            self.cursor = self.text.len();
            return;
        };
        let next_line_start = idx + rel_nl + 1;
        let next_line_end = self.text[next_line_start..]
            .find('\n')
            .map(|p| next_line_start + p)
            .unwrap_or(self.text.len());
        let next_line = &self.text[next_line_start..next_line_end];
        let offset = next_line
            .char_indices()
            .nth(col_chars)
            .map(|(i, _)| i)
            .unwrap_or(next_line.len());
        self.cursor = next_line_start + offset;
    }

    pub fn home(&mut self) {
        self.selected_all = false;
        let idx = self.clamp_boundary(self.cursor);
        self.cursor = self.text[..idx].rfind('\n').map(|p| p + 1).unwrap_or(0);
    }

    pub fn end(&mut self) {
        self.selected_all = false;
        let idx = self.clamp_boundary(self.cursor);
        self.cursor = self.text[idx..]
            .find('\n')
            .map(|p| idx + p)
            .unwrap_or(self.text.len());
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
        self.selected_all = false;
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
        f.focused = true;
        for c in "çğışöü".chars() {
            f.insert_char(c);
        }
        assert_eq!(f.text, "çğışöü");
        f.move_left();
        assert_eq!(f.display_with_caret(), "çğışö|ü");
        f.backspace();
        assert_eq!(f.text, "çğışü");
        assert_eq!(f.display_with_caret(), "çğış|ü");

        // SelectAll preserves text until overwritten or deleted
        f.select_all();
        assert!(f.selected_all);
        assert_eq!(f.text, "çğışü");
        f.insert_char('İ');
        assert_eq!(f.text, "İ");
        assert!(!f.selected_all);

        // Multi-line paste normalizes newlines to spaces
        f.insert_str("\nŞehir\tGüzel");
        assert_eq!(f.text, "İ Şehir Güzel");
    }

    #[test]
    fn text_box_handles_turkish_multiline_caret_and_navigation() {
        let mut b = TextBox::with_text("İstanbul\nÇankaya\nŞişli");
        b.focused = true;
        b.home();
        assert_eq!(b.display_with_caret(), "İstanbul\nÇankaya\n|Şişli");
        b.move_right();
        assert_eq!(b.display_with_caret(), "İstanbul\nÇankaya\nŞ|işli");
        b.move_up();
        assert_eq!(b.display_with_caret(), "İstanbul\nÇ|ankaya\nŞişli");
        b.move_up();
        assert_eq!(b.display_with_caret(), "İ|stanbul\nÇankaya\nŞişli");
        b.move_down();
        assert_eq!(b.display_with_caret(), "İstanbul\nÇ|ankaya\nŞişli");
        b.select_all();
        assert!(b.selected_all);
        b.backspace();
        assert!(b.text.is_empty());
    }
}
