//! Launch transition state machine: film, game and app launches all lift the
//! card, wait for the real readiness signal, then commit and reveal content.
//! Pure, so the ordering rules are testable without a DOM or timers.

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Film,
    Game,
    App,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Idle,
    Lifting,
    Holding,
    Committing,
    Content,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Pressed(Kind),
    LiftDone,
    Ready,
    CommitDone,
    Back,
    Timeout,
    Failed(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    StartLoad,
    StartLift,
    ShowWaiting,
    StartCommit,
    RevealContent,
    AbortLoad,
    ReturnHome,
    ShowError(String),
}

pub struct Transition {
    pub kind: Kind,
    pub phase: Phase,
    ready: bool,
    lifted: bool,
}

impl Transition {
    pub fn idle() -> Self {
        Self { kind: Kind::Film, phase: Phase::Idle, ready: false, lifted: false }
    }

    /// Advance on one event and return what the caller must do. Pairs not
    /// listed are ignored: no effects, phase unchanged.
    pub fn step(&mut self, ev: Event) -> Vec<Effect> {
        match (self.phase.clone(), ev) {
            (Phase::Idle, Event::Pressed(kind)) => {
                self.kind = kind;
                self.ready = false;
                self.lifted = false;
                self.phase = Phase::Lifting;
                vec![Effect::StartLoad, Effect::StartLift]
            }
            // Readiness before the lift ends is remembered, so no hold is shown.
            (Phase::Lifting, Event::Ready) => {
                self.ready = true;
                vec![]
            }
            (Phase::Lifting, Event::LiftDone) => {
                self.lifted = true;
                if self.ready {
                    self.phase = Phase::Committing;
                    vec![Effect::StartCommit]
                } else {
                    self.phase = Phase::Holding;
                    vec![Effect::ShowWaiting]
                }
            }
            (Phase::Holding, Event::Ready) => {
                self.ready = true;
                self.phase = Phase::Committing;
                vec![Effect::StartCommit]
            }
            (Phase::Committing, Event::CommitDone) => {
                self.phase = Phase::Content;
                vec![Effect::RevealContent]
            }
            (Phase::Lifting | Phase::Holding | Phase::Committing, Event::Back) => {
                self.phase = Phase::Idle;
                vec![Effect::AbortLoad, Effect::ReturnHome]
            }
            (Phase::Failed(_), Event::Back) => {
                self.phase = Phase::Idle;
                vec![Effect::ReturnHome]
            }
            (Phase::Holding, Event::Timeout) => {
                let msg = "Couldn't start. Press Back to go home.".to_string();
                self.phase = Phase::Failed(msg.clone());
                vec![Effect::ShowError(msg)]
            }
            (Phase::Lifting | Phase::Holding | Phase::Committing, Event::Failed(msg)) => {
                self.phase = Phase::Failed(msg.clone());
                vec![Effect::AbortLoad, Effect::ShowError(msg)]
            }
            _ => vec![],
        }
    }
}

/// How long to wait for readiness before giving up, per kind of launch.
pub fn timeout_ms(kind: Kind) -> u32 {
    match kind {
        Kind::Film => 45_000,
        Kind::App => 30_000,
        Kind::Game => 120_000,
    }
}
