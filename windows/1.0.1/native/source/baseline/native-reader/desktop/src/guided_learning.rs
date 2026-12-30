//! Source proposal: transient guided-learning state, no storage, AI, network or profile access.
//! Intentionally independent of UI and engine: adapter validates passages, navigates and saves notes.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edition {
    Asv,
    Web,
}

impl Edition {
    pub(crate) fn parse(id: &str) -> Option<Self> {
        match id {
            "ASV" => Some(Self::Asv),
            "WEB" => Some(Self::Web),
            _ => None,
        }
    }

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Asv => "ASV",
            Self::Web => "WEB",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Reading {
    pub(crate) edition: Edition,
    pub(crate) book: &'static str,
    pub(crate) chapter: u16,
    pub(crate) verse: u16,
}

impl Reading {
    pub(crate) fn matches(self, edition: &str, book: &str, chapter: u16, verse: u16) -> bool {
        self.edition.id() == edition
            && self.book == book
            && self.chapter == chapter
            && self.verse == verse
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LessonKind {
    ReadAndSource,
    NamedSource,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceTool {
    Word,
    Sources,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LessonSpec {
    pub(crate) title: &'static str,
    pub(crate) book: &'static str,
    pub(crate) chapter: u16,
    pub(crate) first: u16,
    pub(crate) last: u16,
    pub(crate) source_tool: SourceTool,
    // Neutral reading-method prompts; not sourced theological conclusions or answers.
    pub(crate) read: &'static str,
    pub(crate) notice: &'static str,
    pub(crate) worked: &'static str,
    pub(crate) explore: &'static str,
    pub(crate) reflect: &'static str,
}

impl LessonKind {
    pub(crate) const ALL: [Self; 2] = [Self::ReadAndSource, Self::NamedSource];

    pub(crate) fn spec(self) -> LessonSpec {
        match self {
            Self::ReadAndSource => LessonSpec {
                title: "Read and inspect a source",
                book: "John",
                chapter: 1,
                first: 1,
                last: 5,
                source_tool: SourceTool::Word,
                read: "Read John 1:1–5 in your selected edition.",
                notice: "Choose a word or detail you want to check. Write down its verse number if you wish.",
                worked: "In John 1:1, open Word study and locate an exact G3056 source row if available. Observe its source reference and identifier. The equal-number row is not English word alignment.",
                explore: "Select a different literal source row or open a numbered occurrence. Find its exact reference and return. If sources are unavailable, continue without them.",
                reflect: "In your own words, record one observation or question, or reflect without writing.",
            },
            Self::NamedSource => LessonSpec {
                title: "Follow a named source citation",
                book: "Exodus",
                chapter: 4,
                first: 14,
                last: 14,
                source_tool: SourceTool::Sources,
                read: "Read Exodus 4:14 in your selected edition.",
                notice: "Find a name or phrase in the passage that you want to check.",
                worked: "Open Sources, choose People and locate Aaron@Exo.4.14=H0175A if installed. Find its exact source locator. A source label does not establish identity equivalence.",
                explore: "Choose one available cited reference and return. If a reference is unavailable, leave it unresolved. Keep a citation and its source version separate from your observation.",
                reflect: "Record a source locator or an unresolved question if you wish. You can finish without writing.",
            },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    Read,
    Notice,
    Explore,
    Reflect,
}

impl Stage {
    pub(crate) fn number(self) -> u8 {
        match self {
            Self::Read => 1,
            Self::Notice => 2,
            Self::Explore => 3,
            Self::Reflect => 4,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceAvailability {
    NotChecked,
    Available,
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReturnAction {
    // The adapter opens existing tab; this must not move the reading cursor.
    LearningPanel,
    // Explicit user-requested navigation to this anchor in the existing Reader.
    Reading(Reading),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TransitionError {
    UnavailableReading,
    WrongEdition,
    WrongAnchor,
    WrongStage,
    SourceNotChecked,
    SourceUnavailable,
    UnsavedNote,
    ProgressNotSaved,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct FinishedPractice {
    pub(crate) lesson: LessonKind,
    // Deliberately no chapter-completion, persistence or note-save action.
    pub(crate) anchor: Reading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct GuidedLesson {
    kind: LessonKind,
    anchor: Reading,
    stage: Stage,
    source: SourceAvailability,
    checkpoint: Option<[u8;32]>,
}

impl GuidedLesson {
    /// Pass an exact catalog availability predicate. No fallback or nearest verse.
    pub(crate) fn start(
        kind: LessonKind,
        edition: Edition,
        mut available: impl FnMut(Reading) -> bool,
    ) -> Result<Self, TransitionError> {
        let spec = kind.spec();
        let anchor = Reading {
            edition,
            book: spec.book,
            chapter: spec.chapter,
            verse: spec.first,
        };
        if !(spec.first..=spec.last).all(|verse| available(Reading { verse, ..anchor })) {
            return Err(TransitionError::UnavailableReading);
        }
        Ok(Self {
            kind,
            anchor,
            stage: Stage::Read,
            source: SourceAvailability::NotChecked,
            checkpoint: None,
        })
    }

    pub(crate) fn kind(self) -> LessonKind { self.kind }
    pub(crate) fn checkpoint(self) -> Option<[u8;32]> { self.checkpoint }
    pub(crate) fn bind_checkpoint(&mut self, checkpoint: Option<[u8;32]>) { self.checkpoint=checkpoint; }
    // Only the adapter restores an already validated, known lesson. Never reuse cached source availability.
    pub(crate) fn resume_stage(&mut self, stage: Stage, checkpoint: Option<[u8;32]>) {
        self.stage=stage; self.source=SourceAvailability::NotChecked; self.checkpoint=checkpoint;
    }
    pub(crate) fn spec(self) -> LessonSpec {
        self.kind.spec()
    }

    pub(crate) fn anchor(self) -> Reading {
        self.anchor
    }

    pub(crate) fn stage(self) -> Stage {
        self.stage
    }

    pub(crate) fn source_availability(self) -> SourceAvailability {
        self.source
    }

    fn same_edition(self, edition: Edition) -> Result<(), TransitionError> {
        if edition == self.anchor.edition {
            Ok(())
        } else {
            Err(TransitionError::WrongEdition)
        }
    }

    /// Confirm only after explicit user action and actual successful reading navigation.
    /// The adapter passes the Reader's *current* passage, not the clicked destination.
    pub(crate) fn confirm_read(&mut self, current: Reading) -> Result<(), TransitionError> {
        if self.stage != Stage::Read {
            return Err(TransitionError::WrongStage);
        }
        self.same_edition(current.edition)?;
        let spec = self.spec();
        if current.book != self.anchor.book
            || current.chapter != self.anchor.chapter
            || !(spec.first..=spec.last).contains(&current.verse)
        {
            return Err(TransitionError::WrongAnchor);
        }
        self.stage = Stage::Notice;
        Ok(())
    }

    /// Notice is an optional learner observation, not an answer to be scored.
    pub(crate) fn continue_notice(&mut self, edition: Edition) -> Result<(), TransitionError> {
        self.same_edition(edition)?;
        if self.stage != Stage::Notice {
            return Err(TransitionError::WrongStage);
        }
        self.stage = Stage::Explore;
        Ok(())
    }

    /// Open an existing source tool only at the exact lesson anchor; UI decides how to
    /// request navigation first. Never change automatic reading selection or create a query.
    pub(crate) fn open_source(self, current: Reading) -> Result<SourceTool, TransitionError> {
        if self.stage != Stage::Explore {
            return Err(TransitionError::WrongStage);
        }
        self.same_edition(current.edition)?;
        if self.anchor != current {
            return Err(TransitionError::WrongAnchor);
        }
        Ok(self.spec().source_tool)
    }

    /// Set actual status from the selected existing source panel, not guessed data.
    /// No note, lesson response, record prose, model output or tool result is retained.
    pub(crate) fn report_source(
        &mut self,
        edition: Edition,
        status: SourceAvailability,
    ) -> Result<(), TransitionError> {
        self.same_edition(edition)?;
        if self.stage != Stage::Explore {
            return Err(TransitionError::WrongStage);
        }
        self.source = status;
        Ok(())
    }

    /// User can explicitly skip any optional source task; unavailable is never success.
    pub(crate) fn continue_explore(
        &mut self,
        edition: Edition,
        skip: bool,
    ) -> Result<(), TransitionError> {
        self.same_edition(edition)?;
        if self.stage != Stage::Explore {
            return Err(TransitionError::WrongStage);
        }
        if !skip {
            match self.source {
                SourceAvailability::NotChecked => return Err(TransitionError::SourceNotChecked),
                SourceAvailability::Unavailable => return Err(TransitionError::SourceUnavailable),
                SourceAvailability::Available => {}
            }
        }
        self.stage = Stage::Reflect;
        Ok(())
    }

    /// Return to the panel without moving reading; Back one passage is independent UI.
    pub(crate) fn return_to_learning(self) -> ReturnAction {
        ReturnAction::LearningPanel
    }

    /// Optional explicit return to the original anchor. Adapter must respect navigation
    /// dirty guard and confirm Reader moved successfully before offering source/note actions.
    pub(crate) fn return_to_reading(
        self,
        edition: Edition,
        dirty_note: bool,
    ) -> Result<ReturnAction, TransitionError> {
        self.same_edition(edition)?;
        if dirty_note {
            return Err(TransitionError::UnsavedNote);
        }
        Ok(ReturnAction::Reading(self.anchor))
    }

    /// Optional human-authored note uses the existing private editor, anchored explicitly.
    /// Refuse wrong reference or unsaved earlier note; never silently move/update/save it.
    pub(crate) fn note_target(
        self,
        current: Reading,
        dirty_note: bool,
    ) -> Result<Reading, TransitionError> {
        if self.stage != Stage::Reflect {
            return Err(TransitionError::WrongStage);
        }
        self.same_edition(current.edition)?;
        if dirty_note {
            return Err(TransitionError::UnsavedNote);
        }
        if current != self.anchor {
            return Err(TransitionError::WrongAnchor);
        }
        Ok(current)
    }

    /// Back stage only: does not alter reading/history or save any note.
    pub(crate) fn back(&mut self, edition: Edition) -> Result<(), TransitionError> {
        self.same_edition(edition)?;
        self.stage = match self.stage {
            Stage::Read => Stage::Read,
            Stage::Notice => Stage::Read,
            Stage::Explore => Stage::Notice,
            Stage::Reflect => Stage::Explore,
        };
        // A subsequent Explore must use current source availability, not stale status.
        self.source = SourceAvailability::NotChecked;
        Ok(())
    }

    /// No implicit chapter completion or note writes. Caller clears session state ONLY
    /// after this returns Ok; dirty note must be handled by normal Save/Discard UI.
    pub(crate) fn finish(
        self,
        edition: Edition,
        dirty_note: bool,
    ) -> Result<FinishedPractice, TransitionError> {
        self.same_edition(edition)?;
        if self.stage != Stage::Reflect {
            return Err(TransitionError::WrongStage);
        }
        if dirty_note {
            return Err(TransitionError::UnsavedNote);
        }
        Ok(FinishedPractice {
            lesson: self.kind,
            anchor: self.anchor,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn started(kind: LessonKind, edition: Edition) -> GuidedLesson {
        GuidedLesson::start(kind, edition, |_| true).unwrap()
    }

    fn explore(kind: LessonKind, edition: Edition) -> GuidedLesson {
        let mut lesson = started(kind, edition);
        lesson.confirm_read(lesson.anchor()).unwrap();
        lesson.continue_notice(edition).unwrap();
        lesson
    }

    #[test]
    fn edition_and_complete_exact_range_validated() {
        assert_eq!(Edition::parse("ASV"), Some(Edition::Asv));
        assert_eq!(Edition::parse("WEB"), Some(Edition::Web));
        assert_eq!(Edition::parse("private"), None);
        assert!(
            GuidedLesson::start(LessonKind::ReadAndSource, Edition::Asv, |p| p.verse != 4).is_err()
        );
        let mut seen = Vec::new();
        let john = GuidedLesson::start(LessonKind::ReadAndSource, Edition::Web, |p| {
            seen.push(p.verse);
            true
        })
        .unwrap();
        assert_eq!(seen, [1, 2, 3, 4, 5]);
        assert!(john.anchor().matches("WEB", "John", 1, 1));
        assert!(started(LessonKind::NamedSource, Edition::Asv)
            .anchor()
            .matches("ASV", "Exodus", 4, 14));
    }

    #[test]
    fn explicit_four_stages_and_no_early_finish() {
        let mut g = started(LessonKind::ReadAndSource, Edition::Asv);
        assert_eq!(g.stage().number(), 1);
        assert_eq!(
            g.finish(Edition::Asv, false),
            Err(TransitionError::WrongStage)
        );
        let wrong = Reading {
            verse: 6,
            ..g.anchor()
        };
        assert_eq!(g.confirm_read(wrong), Err(TransitionError::WrongAnchor));
        assert_eq!(g.stage(), Stage::Read);
        g.confirm_read(Reading {
            verse: 5,
            ..g.anchor()
        })
        .unwrap();
        assert_eq!(g.stage().number(), 2);
        g.continue_notice(Edition::Asv).unwrap();
        assert_eq!(g.stage().number(), 3);
        assert_eq!(g.open_source(g.anchor()), Ok(SourceTool::Word));
        g.report_source(Edition::Asv, SourceAvailability::Available)
            .unwrap();
        g.continue_explore(Edition::Asv, false).unwrap();
        assert_eq!(g.stage().number(), 4);
        assert_eq!(
            g.finish(Edition::Asv, false),
            Ok(FinishedPractice {
                lesson: LessonKind::ReadAndSource,
                anchor: g.anchor()
            })
        );
    }

    #[test]
    fn missing_source_is_not_success_but_skip_is_allowed() {
        let mut g = explore(LessonKind::NamedSource, Edition::Web);
        assert_eq!(g.open_source(g.anchor()), Ok(SourceTool::Sources));
        assert_eq!(
            g.continue_explore(Edition::Web, false),
            Err(TransitionError::SourceNotChecked)
        );
        g.report_source(Edition::Web, SourceAvailability::Unavailable)
            .unwrap();
        assert_eq!(
            g.continue_explore(Edition::Web, false),
            Err(TransitionError::SourceUnavailable)
        );
        assert_eq!(g.stage(), Stage::Explore);
        g.continue_explore(Edition::Web, true).unwrap();
        assert_eq!(g.source_availability(), SourceAvailability::Unavailable);
        assert_eq!(g.stage(), Stage::Reflect);
    }

    #[test]
    fn return_navigation_does_not_change_stage_or_anchor() {
        let mut g = explore(LessonKind::ReadAndSource, Edition::Asv);
        let old = g;
        let other = Reading {
            verse: 2,
            ..g.anchor()
        };
        assert_eq!(g.open_source(other), Err(TransitionError::WrongAnchor));
        assert_eq!(g.return_to_learning(), ReturnAction::LearningPanel);
        assert_eq!(
            g.return_to_reading(Edition::Asv, true),
            Err(TransitionError::UnsavedNote)
        );
        assert_eq!(
            g.return_to_reading(Edition::Asv, false),
            Ok(ReturnAction::Reading(g.anchor()))
        );
        assert_eq!(g, old);
        g.report_source(Edition::Asv, SourceAvailability::Available)
            .unwrap();
        g.continue_explore(Edition::Asv, false).unwrap();
        g.back(Edition::Asv).unwrap();
        assert_eq!(g.stage(), Stage::Explore);
        assert_eq!(g.source_availability(), SourceAvailability::NotChecked);
        g.back(Edition::Asv).unwrap();
        assert_eq!(g.stage(), Stage::Notice);
    }

    #[test]
    fn edition_change_requires_restart_not_note_migration() {
        let mut g = started(LessonKind::NamedSource, Edition::Asv);
        let web = Reading {
            edition: Edition::Web,
            ..g.anchor()
        };
        assert_eq!(g.confirm_read(web), Err(TransitionError::WrongEdition));
        assert_eq!(
            g.return_to_reading(Edition::Web, false),
            Err(TransitionError::WrongEdition)
        );
        assert_eq!(g.stage(), Stage::Read);
        let restarted = started(LessonKind::NamedSource, Edition::Web);
        assert_eq!(restarted.anchor().edition, Edition::Web);
    }

    #[test]
    fn note_is_optional_exact_and_never_written_by_lesson() {
        let mut g = explore(LessonKind::NamedSource, Edition::Web);
        assert_eq!(
            g.note_target(g.anchor(), false),
            Err(TransitionError::WrongStage)
        );
        g.continue_explore(Edition::Web, true).unwrap();
        assert_eq!(
            g.note_target(
                Reading {
                    verse: 15,
                    ..g.anchor()
                },
                false
            ),
            Err(TransitionError::WrongAnchor)
        );
        assert_eq!(
            g.note_target(g.anchor(), true),
            Err(TransitionError::UnsavedNote)
        );
        assert_eq!(g.note_target(g.anchor(), false), Ok(g.anchor()));
        assert_eq!(
            g.finish(Edition::Web, true),
            Err(TransitionError::UnsavedNote)
        );
        assert!(g.finish(Edition::Web, false).is_ok());
    }
}
