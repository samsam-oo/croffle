//! What the plan of a Slack answer shows: one task for each stage the turn
//! really reached. Every text is fixed, so nothing of the message, the
//! answer, or what a lookup found gets into it.

use serde_json::{Value, json};

use super::Step;

/// Most lookups with a task of their own; further ones share the last.
const MAX_LOOKUPS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    Active,
    Complete,
    Failed,
}

/// How the turn ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum End {
    Answered,
    Failed,
    /// Its asker stopped it on Slack.
    Stopped,
    /// It has not, but the plan does: the answer will be a message.
    Moved,
}

struct Task {
    step: Step,
    /// Tells lookups apart, from 1.
    number: usize,
    state: State,
    /// Whether Slack was sent this state.
    sent: bool,
}

pub(super) struct Plan {
    title: &'static str,
    titled: bool,
    tasks: Vec<Task>,
    end: End,
}

impl Plan {
    pub(super) fn new() -> Self {
        Self {
            title: "답변을 준비하고 있어요",
            titled: false,
            tasks: Vec::new(),
            // Of a turn dropped before it says otherwise.
            end: End::Failed,
        }
    }

    pub(super) fn step(&mut self, step: Step) {
        // An answer goes on once a lookup is over. Whatever else follows an
        // open lookup cut it off.
        match step {
            Step::Context | Step::Lookup => {}
            Step::LookupFailed => {
                self.settle(Step::Lookup, State::Failed);
                return;
            }
            Step::Answer => {
                for over in [Step::Context, Step::Lookup, Step::Refresh, Step::Check] {
                    self.settle(over, State::Complete);
                }
            }
            Step::Refresh => {
                self.settle(Step::Lookup, State::Failed);
                self.settle(Step::Context, State::Complete);
                self.settle(Step::Check, State::Complete);
            }
            Step::Check => {
                self.settle(Step::Lookup, State::Failed);
                for over in [Step::Context, Step::Answer, Step::Refresh] {
                    self.settle(over, State::Complete);
                }
            }
        }
        let title = match step {
            Step::Context => "대화를 확인하고 있어요",
            Step::Answer => "답변을 작성하고 있어요",
            Step::Lookup | Step::LookupFailed => "최근 대화를 다시 확인하고 있어요",
            Step::Refresh => "새 소식을 반영하고 있어요",
            Step::Check => "답변을 점검하고 있어요",
        };
        self.retitle(title);
        let lookups = self.tasks.iter().filter(|t| t.step == Step::Lookup).count();
        let new = step == Step::Lookup && lookups < MAX_LOOKUPS;
        let known = self.tasks.iter_mut().rev().find(|t| t.step == step);
        match known {
            Some(task) if !new => {
                task.sent &= task.state == State::Active;
                task.state = State::Active;
            }
            _ => self.tasks.push(Task {
                step,
                number: lookups + 1,
                state: State::Active,
                sent: false,
            }),
        }
    }

    /// Whether the AI looked something up.
    pub(super) fn looked_up(&self) -> bool {
        self.tasks.iter().any(|task| task.step == Step::Lookup)
    }

    /// Sets how the turn ends. A stop is final.
    pub(super) fn end(&mut self, end: End) {
        if self.end != End::Stopped {
            self.end = end;
        }
    }

    pub(super) fn stopped(&self) -> bool {
        self.end == End::Stopped
    }

    /// The chunks of what Slack was not sent yet; empty if nothing.
    pub(super) fn changes(&mut self) -> Vec<Value> {
        let mut chunks = Vec::new();
        if !self.titled {
            self.titled = true;
            chunks.push(self.heading());
        }
        for task in self.tasks.iter_mut().filter(|task| !task.sent) {
            task.sent = true;
            chunks.push(task.chunk());
        }
        chunks
    }

    /// Makes [`Plan::changes`] return everything again.
    pub(super) fn resend(&mut self) {
        self.titled = false;
        for task in &mut self.tasks {
            task.sent = false;
        }
    }

    /// The chunks of the whole plan as the turn ended, whichever of them
    /// Slack has.
    pub(super) fn closing(&mut self) -> Vec<Value> {
        let (title, rest) = match self.end {
            End::Answered => ("답변을 마쳤어요", Some(State::Complete)),
            End::Failed => ("답변하지 못했어요", Some(State::Failed)),
            End::Stopped => ("요청에 따라 멈췄어요", Some(State::Failed)),
            End::Moved => ("오래 걸려 답변을 따로 보낼게요", None),
        };
        if let Some(rest) = rest {
            self.settle(Step::Lookup, State::Failed);
            for step in [Step::Context, Step::Answer, Step::Refresh, Step::Check] {
                self.settle(step, rest);
            }
        }
        self.retitle(title);
        self.resend();
        self.changes()
    }

    fn retitle(&mut self, title: &'static str) {
        self.titled &= self.title == title;
        self.title = title;
    }

    /// Ends the open tasks of `step` as `state`.
    fn settle(&mut self, step: Step, state: State) {
        for task in &mut self.tasks {
            if task.step == step && task.state == State::Active {
                task.state = state;
                task.sent = false;
            }
        }
    }

    fn heading(&self) -> Value {
        json!({ "type": "plan_update", "title": self.title })
    }
}

impl Task {
    fn chunk(&self) -> Value {
        let (id, title) = match self.step {
            Step::Context => ("context", "대화 내용 확인"),
            Step::Answer => ("answer", "답변 작성"),
            Step::Lookup | Step::LookupFailed => ("lookup", "최근 대화 다시 확인"),
            Step::Refresh => ("refresh", "새 소식 반영"),
            Step::Check => ("check", "답변 점검"),
        };
        let id = if self.step == Step::Lookup {
            format!("{id}-{}", self.number)
        } else {
            id.to_owned()
        };
        let status = match self.state {
            State::Active => "in_progress",
            State::Complete => "complete",
            State::Failed => "error",
        };
        json!({ "type": "task_update", "id": id, "title": title, "status": status })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn after(steps: &[Step]) -> Plan {
        let mut plan = Plan::new();
        for step in steps {
            plan.step(*step);
        }
        plan
    }

    /// `<id> <status>` of each task among `chunks`.
    fn tasks(chunks: &[Value]) -> Vec<String> {
        chunks
            .iter()
            .filter(|chunk| chunk["type"] == "task_update")
            .map(|chunk| {
                let field = |name: &str| chunk[name].as_str().expect("a field").to_owned();
                format!("{} {}", field("id"), field("status"))
            })
            .collect()
    }

    #[test]
    fn a_lookup_over_before_it_was_sent_still_shows() {
        let mut plan = after(&[Step::Context, Step::Answer]);
        assert_eq!(
            tasks(&plan.changes()),
            ["context complete", "answer in_progress"]
        );
        assert!(plan.changes().is_empty());
        plan.step(Step::Lookup);
        plan.step(Step::Answer);
        assert_eq!(tasks(&plan.changes()), ["lookup-1 complete"]);
    }

    #[test]
    fn a_failed_or_cut_off_lookup_never_reads_as_done() {
        let mut plan = after(&[Step::Answer, Step::Lookup, Step::LookupFailed, Step::Answer]);
        plan.step(Step::Lookup);
        plan.step(Step::Refresh);
        plan.step(Step::Answer);
        plan.step(Step::Lookup);
        plan.end(End::Answered);
        assert_eq!(
            tasks(&plan.closing()),
            [
                "answer complete",
                "lookup-1 error",
                "lookup-2 error",
                "refresh complete",
                "lookup-3 error",
            ]
        );
    }

    #[test]
    fn a_stop_is_final_and_leaves_nothing_open() {
        let mut plan = after(&[Step::Context, Step::Answer]);
        plan.changes();
        plan.end(End::Stopped);
        plan.end(End::Answered);
        assert!(plan.stopped());
        let chunks = plan.closing();
        assert_eq!(tasks(&chunks), ["context complete", "answer error"]);
        assert_eq!(chunks[0]["title"], "요청에 따라 멈췄어요");
    }

    #[test]
    fn a_lost_update_is_sent_again_and_lookups_stay_bounded() {
        let mut plan = after(&[Step::Answer]);
        let first = plan.changes();
        plan.resend();
        assert_eq!(plan.changes(), first);
        for _ in 0..100 {
            plan.step(Step::Lookup);
            plan.step(Step::Answer);
        }
        assert_eq!(tasks(&plan.closing()).len(), 1 + MAX_LOOKUPS);
    }
}
