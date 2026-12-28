//! Supported pre-tokenizer stages: `Split` (Regex or String; Isolated,
//! MergedWithPrevious or Removed; optional inversion) and
//! `ByteLevel(use_regex=false, add_prefix_space=false)`.

use fancy_regex::Regex;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SplitBehavior {
    Isolated,
    MergedWithPrevious,
    Removed,
}

pub(crate) enum SplitKind {
    Regex(Regex),
    /// Non-empty literal string. Equivalent to a regex-escaped pattern, but
    /// matched with `str::match_indices` to avoid regex overhead.
    Literal(String),
}

pub(crate) struct SplitStage {
    kind: SplitKind,
    behavior: SplitBehavior,
    invert: bool,
}

impl SplitStage {
    pub(crate) fn new(kind: SplitKind, behavior: SplitBehavior, invert: bool) -> Self {
        Self {
            kind,
            behavior,
            invert,
        }
    }

    fn scan_matches<F: FnMut(usize, usize)>(&self, s: &str, mut on_match: F) {
        match &self.kind {
            SplitKind::Regex(re) => {
                for m in re.find_iter(s) {
                    match m {
                        Ok(m) => on_match(m.start(), m.end()),
                        // `SysRegex::find_iter` stops at the first error and
                        // `Pattern::find_matches` then treats the rest as a gap.
                        Err(_) => break,
                    }
                }
            }
            SplitKind::Literal(literal) => {
                for (start, _) in s.match_indices(literal.as_str()) {
                    on_match(start, start + literal.len());
                }
            }
        }
    }

    /// HF's `Pattern::find_matches`: every regex match and every gap between
    /// matches is a separate segment, even when no text separates two matches.
    /// `is_match` is true for a regex match, false for a gap.
    fn scan_segments<F: FnMut(usize, usize, bool)>(&self, s: &str, mut on_segment: F) {
        let mut prev = 0usize;
        self.scan_matches(s, |start, end| {
            if prev != start {
                on_segment(prev, start, false);
            }
            on_segment(start, end, true);
            prev = end;
        });
        if prev != s.len() {
            on_segment(prev, s.len(), false);
        }
    }

    /// Reproduce HF `NormalizedString::split` for the supported behaviors,
    /// streaming non-empty pieces to `emit`. Segments first come from the
    /// pattern (match / gap), then `invert` flips their flags and the behavior
    /// decides which segments to keep or fold.
    pub(crate) fn split_each<'p, F: FnMut(&'p str)>(&self, s: &'p str, emit: &mut F) {
        match self.behavior {
            SplitBehavior::Isolated => {
                self.scan_segments(s, |start, end, _| {
                    if end > start {
                        emit(&s[start..end]);
                    }
                });
            }
            SplitBehavior::MergedWithPrevious => {
                let mut pending: Option<(usize, usize)> = None;
                let mut previous_was_delimiter = false;
                self.scan_segments(s, |start, end, is_match| {
                    let delimiter = is_match ^ self.invert;
                    if delimiter && !previous_was_delimiter {
                        match pending.as_mut() {
                            Some(range) => range.1 = end,
                            None => pending = Some((start, end)),
                        }
                    } else {
                        if let Some((prev_start, prev_end)) = pending.take() {
                            if prev_end > prev_start {
                                emit(&s[prev_start..prev_end]);
                            }
                        }
                        pending = Some((start, end));
                    }
                    previous_was_delimiter = delimiter;
                });
                if let Some((start, end)) = pending {
                    if end > start {
                        emit(&s[start..end]);
                    }
                }
            }
            SplitBehavior::Removed => {
                self.scan_segments(s, |start, end, is_match| {
                    let delimiter = is_match ^ self.invert;
                    if !delimiter && end > start {
                        emit(&s[start..end]);
                    }
                });
            }
        }
    }
}

pub(crate) enum PreStage {
    Split(SplitStage),
    ByteLevel,
}
