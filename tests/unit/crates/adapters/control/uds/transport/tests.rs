// Tests for the corresponding production module.
use super::*;
use control_contract::reply::{ControlReply, FsmRebuildReply, FsmRebuildState};

#[test]
fn fsm_rebuild_round_trip() {
    let command = ControlCommand::FsmRebuild(FsmRebuildCommand {
        request_id: RequestId::new(7),
    });
    let encoded = encode_command(&command);
    assert_eq!(decode_command(&encoded).unwrap(), command);

    let reply = Ok(ControlReply::FsmRebuild(FsmRebuildReply {
        state: FsmRebuildState::AlreadyBuilding,
    }));
    let encoded = encode_reply(&reply);
    assert_eq!(decode_reply(&encoded).unwrap(), reply);
}
