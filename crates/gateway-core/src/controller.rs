use crate::{domain::*, protocol::Frame};
use uuid::Uuid;

#[derive(Debug, Clone)]
pub struct Execution {
    pub id: Uuid,
    pub target: u8,
    pub duration_ms: u16,
    pub ack_deadline: u64,
    pub move_deadline: u64,
    pub acked: bool,
    pub moving: bool,
}
pub struct ConveyorController {
    pub state: ConveyorState,
    pub position: Option<u8>,
    pub timed: bool,
    pub home_confirmed: bool,
    pub estimated_position: Option<u8>,
    home_requested: bool,
    pub safe: bool,
    pub active: Option<Execution>,
    pub inspection: bool,
    pub fault: Option<String>,
    pub stationary_verified: bool,
}
impl Default for ConveyorController {
    fn default() -> Self {
        Self {
            state: ConveyorState::Disconnected,
            position: None,
            timed: false,
            home_confirmed: false,
            estimated_position: None,
            home_requested: false,
            safe: false,
            active: None,
            inspection: false,
            fault: None,
            stationary_verified: false,
        }
    }
}
impl ConveyorController {
    fn forget_position(&mut self) {
        self.position = None;
        self.estimated_position = None;
        self.home_confirmed = false;
        self.home_requested = false;
        self.stationary_verified = false;
    }
    fn known_start(&self) -> bool {
        if self.timed {
            self.home_confirmed
        } else {
            self.position.is_some()
        }
    }
    pub fn confirm_home(&mut self) -> Result<Frame> {
        if !self.timed
            || self.active.is_some()
            || !self.safe
            || !self.stationary_verified
            || self.home_confirmed
            || self.home_requested
        {
            return Err(Error::Safety("stationary timed controller required"));
        }
        self.home_requested = true;
        Ok(Frame::ConfirmHome { v: 1 })
    }
    pub fn connected(&mut self) {
        self.state = ConveyorState::Initializing;
        self.safe = false;
        self.forget_position();
    }
    pub fn ready(&self) -> bool {
        matches!(self.state, ConveyorState::Ready | ConveyorState::Arrived)
            && self.safe
            && !self.inspection
            && self.active.is_none()
            && self.known_start()
    }
    pub fn start(
        &mut self,
        id: Uuid,
        target: u8,
        now: u64,
        duration_ms: u16,
        pwm: u8,
    ) -> Result<Frame> {
        if !(100..14000).contains(&duration_ms)
            || pwm == 0
            || id.is_nil()
            || !self.ready()
            || !(1..=6).contains(&target)
        {
            return Err(Error::Safety("controller is not ready"));
        }
        self.active = Some(Execution {
            id,
            target,
            duration_ms,
            ack_deadline: now + 2000,
            move_deadline: now + 15000,
            acked: false,
            moving: false,
        });
        self.state = ConveyorState::Moving;
        self.safe = false;
        self.forget_position();
        Ok(Frame::MoveTo {
            v: 1,
            command_id: id,
            station: target,
            duration_ms,
            pwm,
        })
    }
    pub fn uncertain(&mut self, reason: &str) -> Option<CommandExecutionResult> {
        self.inspection = true;
        self.safe = false;
        self.forget_position();
        self.state = ConveyorState::NeedsInspection;
        self.fault = Some(reason.into());
        self.active
            .take()
            .map(|a| CommandExecutionResult::new(a.id, "NEEDS_INSPECTION"))
    }
    pub fn disconnected(&mut self) -> Option<CommandExecutionResult> {
        if self.active.is_some() {
            return self.uncertain("USB_LOST_DURING_MOTION");
        }
        self.safe = false;
        self.forget_position();
        self.state = if self.inspection {
            ConveyorState::NeedsInspection
        } else {
            ConveyorState::Disconnected
        };
        None
    }
    pub fn frame(&mut self, frame: &Frame) -> Option<CommandExecutionResult> {
        match frame {
            Frame::Ack { command_id, .. } => {
                if let Some(a) = &mut self.active {
                    if a.id == *command_id && !a.acked {
                        a.acked = true;
                        return Some(CommandExecutionResult::new(a.id, "ACKNOWLEDGED"));
                    }
                }
            }
            Frame::Moving { command_id, .. } => {
                if let Some(a) = &mut self.active {
                    if a.id == *command_id && a.acked {
                        if a.moving {
                            return None;
                        }
                        a.moving = true;
                        return Some(CommandExecutionResult::new(a.id, "MOVING"));
                    }
                }
                return self.uncertain("UNEXPECTED_MOVING");
            }
            Frame::TimedDone {
                elapsed_ms,
                command_id,
                station,
                ..
            } => {
                if !self.timed
                    || !self.active.as_ref().is_some_and(|a| {
                        a.id == *command_id
                            && a.target == *station
                            && a.moving
                            && *elapsed_ms >= a.duration_ms
                            && *elapsed_ms < 14000
                    })
                {
                    return self.uncertain("TIMED_DONE_MISMATCH");
                }
                self.active = None;
                self.estimated_position = Some(*station);
                self.state = ConveyorState::TimedDone;
                let mut event = CommandExecutionResult::new(*command_id, "TIMED_DONE");
                event.station = Some(*station);
                return Some(event);
            }
            Frame::Arrived { .. } if self.timed => return self.uncertain("UNEXPECTED_ARRIVAL"),
            Frame::Arrived {
                command_id,
                station,
                ..
            } => {
                if let Some(a) = &self.active {
                    if a.id == *command_id && a.target == *station {
                        self.active = None;
                        self.position = Some(*station);
                        self.safe = true;
                        self.state = ConveyorState::Arrived;
                        return Some(CommandExecutionResult::new(*command_id, "ARRIVED"));
                    }
                    return self.uncertain("ARRIVAL_MISMATCH");
                }
            }
            Frame::Fault { code, .. } => {
                let result = self.uncertain(code);
                self.state = if code == "E_STOP" {
                    ConveyorState::EStop
                } else {
                    ConveyorState::Fault
                };
                return result;
            }
            Frame::State {
                state,
                station,
                safe,
                command_id,
                ..
            } => {
                if let Some(a) = &self.active {
                    if *state == ConveyorState::Moving && *command_id == Some(a.id) {
                        return None;
                    }
                    // STATUS alone cannot complete a movement: require correlated completion.
                    return self.uncertain("STATUS_DURING_UNRESOLVED_MOTION");
                }
                if self.timed {
                    let confirmed = self.home_requested || self.home_confirmed;
                    self.forget_position();
                    self.safe = *safe;
                    if command_id.is_some() {
                        return self.uncertain("UNOWNED_MOTION");
                    }
                    match state {
                        ConveyorState::Ready if confirmed && *safe && station.is_none() => {
                            self.home_confirmed = true;
                            self.stationary_verified = true;
                        }
                        ConveyorState::AwaitingHome if station.is_none() => {
                            self.stationary_verified = *safe
                        }
                        ConveyorState::TimedDone if station.is_some() => {
                            self.estimated_position = *station;
                            self.stationary_verified = *safe;
                        }
                        ConveyorState::Fault | ConveyorState::EStop => {
                            self.inspection = true;
                            self.state = *state;
                            return None;
                        }
                        _ => return self.uncertain("INVALID_TIMED_STATE"),
                    }
                    self.state = if self.inspection {
                        ConveyorState::NeedsInspection
                    } else {
                        *state
                    };
                    return None;
                }
                self.position = *station;
                self.safe = *safe;
                if matches!(state, ConveyorState::Ready | ConveyorState::Arrived)
                    && (!safe || station.is_none())
                {
                    return self.uncertain("POSITION_OR_SAFETY_UNVERIFIED");
                }
                if matches!(state, ConveyorState::Fault | ConveyorState::EStop) {
                    self.inspection = true;
                }
                self.stationary_verified = *safe
                    && station.is_some()
                    && matches!(state, ConveyorState::Ready | ConveyorState::Arrived);
                self.state = if matches!(state, ConveyorState::EStop | ConveyorState::Fault) {
                    *state
                } else if self.inspection {
                    ConveyorState::NeedsInspection
                } else {
                    *state
                };
                if *state == ConveyorState::Moving {
                    return self.uncertain("UNOWNED_MOTION");
                }
            }
            _ => {}
        }
        None
    }
    pub fn tick(&mut self, now: u64) -> Option<CommandExecutionResult> {
        if let Some(a) = &self.active {
            if !a.acked && now >= a.ack_deadline {
                return self.uncertain("ACK_TIMEOUT");
            }
            if now >= a.move_deadline {
                return self.uncertain("POSITION_TIMEOUT");
            }
        }
        None
    }
    pub fn clear_inspection(&mut self) -> Result<()> {
        if self.active.is_some()
            || !self.safe
            || !self.stationary_verified
            || !self.known_start()
            || matches!(self.state, ConveyorState::EStop | ConveyorState::Moving)
        {
            return Err(Error::Safety(
                "fresh safe STATUS and verified start required",
            ));
        }
        self.inspection = false;
        self.fault = None;
        self.state = ConveyorState::Ready;
        Ok(())
    }
}
