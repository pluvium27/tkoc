//! Supported normalizer stages: NFC and `Replace(String -> String)`.

use std::borrow::Cow;

use unicode_normalization::UnicodeNormalization;

pub(crate) enum NormStage {
    Nfc,
    Replace { pattern: String, content: String },
}

impl NormStage {
    fn apply(&self, s: &mut String) {
        match self {
            NormStage::Nfc => {
                if s.is_ascii() {
                    return;
                }
                let normalized: String = s.nfc().collect();
                *s = normalized;
            }
            NormStage::Replace { pattern, content } => {
                if !pattern.is_empty() && !s.contains(pattern.as_str()) {
                    return;
                }
                *s = s.replace(pattern.as_str(), content.as_str());
            }
        }
    }
}

pub(crate) struct Normalizer {
    stages: Vec<NormStage>,
}

impl Normalizer {
    pub(crate) fn new(stages: Vec<NormStage>) -> Self {
        Self { stages }
    }

    /// Apply the normalizer, borrowing the input when there is nothing to do.
    pub(crate) fn normalize<'a>(&self, s: &'a str) -> Cow<'a, str> {
        if self.stages.is_empty() {
            return Cow::Borrowed(s);
        }
        Cow::Owned(self.normalize_owned(s))
    }

    pub(crate) fn normalize_owned(&self, s: &str) -> String {
        let mut out = s.to_owned();
        for stage in &self.stages {
            stage.apply(&mut out);
        }
        out
    }
}
