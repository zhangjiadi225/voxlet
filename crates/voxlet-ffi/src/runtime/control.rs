//! A trusted host owns the controller, scene and clock. A batch never advances
//! time, drains events or changes membership. An observation is not a draw.
use super::{HostPacket, VoxletEngineRuntime};
use serde_json::json;

impl VoxletEngineRuntime {
    /// A cursor is consumed by the first successful write. Validate every
    /// packet before applying any. Keep the per-target execution receipts:
    /// lower-priority actions, for example, may be deliberately skipped.
    pub(super) fn act(
        &mut self,
        cursor: &str,
        packets: Vec<HostPacket>,
        check_only: bool,
    ) -> Result<String, String> {
        let sim = self.sim.as_ref().ok_or("noScene")?;
        if cursor != sim.control_cursor(self.control_epoch) {
            return Err("staleState".into());
        }
        for (index, packet) in packets.iter().enumerate() {
            if let Err(reason) = sim.validate_agent_packet(packet) {
                return Ok(json!({
                    "ok": false, "reason": reason, "failedIndex": index,
                    "receipts": [], "accepted": 0, "applied": 0,
                })
                .to_string());
            }
        }
        if check_only {
            return Ok(json!({"ok": true, "cursor": cursor}).to_string());
        }
        if packets.is_empty() {
            self.sim.as_mut().ok_or("noScene")?.pass_turn();
        }
        let mut receipts = Vec::with_capacity(packets.len());
        let mut accepted = 0;
        let mut applied = 0;
        for (index, packet) in packets.into_iter().enumerate() {
            let targets = match self.apply_host_packet(packet, true) {
                Ok(targets) => targets,
                Err(reason) => {
                    return Ok(json!({
                        "ok": false, "reason": reason, "failedIndex": index,
                        "receipts": receipts, "accepted": accepted, "applied": applied,
                    })
                    .to_string())
                }
            };
            accepted += usize::from(targets.iter().all(|r| r.effect.accepted()));
            applied += usize::from(targets.iter().any(|r| r.effect.applied()));
            receipts.push(json!({ "index": index, "targets": targets }));
        }
        let sim = self.sim.as_ref().ok_or("noScene")?;
        Ok(json!({
            "ok": true, "cursor": sim.control_cursor(self.control_epoch),
            "complete": accepted == receipts.len(),
            "receipts": receipts, "accepted": accepted, "applied": applied,
        })
        .to_string())
    }
}
