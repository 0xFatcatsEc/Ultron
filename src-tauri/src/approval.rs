use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MAX_ARGUMENTS_BYTES: usize = 64 * 1024;
pub const MAX_CALL_ID_CHARS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ToolRisk {
    ReadOnly,
    LocalWrite,
    ExternalSend,
    Destructive,
}

impl ToolRisk {
    pub fn requires_approval(self) -> bool {
        !matches!(self, ToolRisk::ReadOnly)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    pub risk: ToolRisk,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolCall {
    pub id: String,
    pub tool: String,
    pub arguments: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApprovalTicket {
    pub ticket_id: String,
    pub call_id: String,
    pub tool: String,
    pub arguments_hash: String,
    pub issued_at_ms: u64,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum PolicyDecision {
    AutoApproved,
    NeedsApproval,
    Denied { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalOutcome {
    Approved,
    Denied,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalError {
    UnknownTicket,
    AlreadyUsed,
    CallMismatch,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuditEntry {
    pub at_ms: u64,
    pub ticket_id: Option<String>,
    pub call_id: Option<String>,
    pub tool: Option<String>,
    pub outcome: String,
}

#[derive(Debug, Clone, Default)]
pub struct ToolRegistry {
    tools: HashMap<String, ToolSpec>,
}

impl ToolRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, spec: ToolSpec) -> Result<(), String> {
        let valid_name = !spec.name.is_empty()
            && spec.name.len() <= 48
            && spec
                .name
                .chars()
                .all(|character| character.is_ascii_lowercase() || character.is_ascii_digit() || matches!(character, '_' | '-' | '.'))
            && spec.name.starts_with(|character: char| character.is_ascii_lowercase());
        if !valid_name {
            return Err("tool names must be 1–48 lowercase letters, digits, dots, dashes or underscores".to_owned());
        }
        if self.tools.contains_key(&spec.name) {
            return Err(format!("tool '{}' is already registered", spec.name));
        }
        self.tools.insert(spec.name.clone(), spec);
        Ok(())
    }

    pub fn get(&self, name: &str) -> Option<&ToolSpec> {
        self.tools.get(name)
    }

    pub fn len(&self) -> usize {
        self.tools.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

fn valid_call_id(id: &str) -> bool {
    !id.is_empty()
        && id.chars().count() <= MAX_CALL_ID_CHARS
        && id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.'))
}

pub fn canonical_arguments(arguments: &Value) -> Result<String, String> {
    let valid = arguments.is_object();
    if !valid {
        return Err("tool arguments must be a JSON object".to_owned());
    }
    let encoded = serde_json::to_string(arguments).map_err(|error| error.to_string())?;
    if encoded.len() > MAX_ARGUMENTS_BYTES {
        return Err("tool arguments exceed 64 KB".to_owned());
    }
    Ok(encoded)
}

pub fn arguments_hash(arguments: &Value) -> Result<String, String> {
    let canonical = canonical_arguments(arguments)?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in canonical.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    Ok(format!("{hash:016x}"))
}

pub struct ApprovalPolicy {
    registry: ToolRegistry,
    ttl_ms: u64,
}

impl ApprovalPolicy {
    pub fn new(registry: ToolRegistry, ttl_ms: u64) -> Self {
        Self { registry, ttl_ms }
    }

    pub fn evaluate(&self, call: &ToolCall) -> PolicyDecision {
        if !valid_call_id(&call.id) {
            return PolicyDecision::Denied {
                reason: "Tool call id is missing or invalid.".to_owned(),
            };
        }
        let Some(spec) = self.registry.get(&call.tool) else {
            return PolicyDecision::Denied {
                reason: format!("Tool '{}' is not on the allowlist.", call.tool),
            };
        };
        if let Err(reason) = canonical_arguments(&call.arguments) {
            return PolicyDecision::Denied { reason };
        }
        if spec.risk.requires_approval() {
            PolicyDecision::NeedsApproval
        } else {
            PolicyDecision::AutoApproved
        }
    }

    pub fn ttl_ms(&self) -> u64 {
        self.ttl_ms
    }
}

pub struct ApprovalLedger {
    policy: ApprovalPolicy,
    pending: HashMap<String, ApprovalTicket>,
    consumed: HashSet<String>,
    audit: Vec<AuditEntry>,
    next_ticket: u64,
}

impl ApprovalLedger {
    pub fn new(policy: ApprovalPolicy) -> Self {
        Self {
            policy,
            pending: HashMap::new(),
            consumed: HashSet::new(),
            audit: Vec::new(),
            next_ticket: 1,
        }
    }

    pub fn audit(&self) -> &[AuditEntry] {
        &self.audit
    }

    pub fn request(&mut self, call: &ToolCall, now_ms: u64) -> Result<(PolicyDecision, Option<ApprovalTicket>), ApprovalError> {
        match self.policy.evaluate(call) {
            PolicyDecision::AutoApproved => {
                self.audit.push(AuditEntry {
                    at_ms: now_ms,
                    ticket_id: None,
                    call_id: Some(call.id.clone()),
                    tool: Some(call.tool.clone()),
                    outcome: "auto-approved".to_owned(),
                });
                Ok((PolicyDecision::AutoApproved, None))
            }
            PolicyDecision::Denied { reason } => {
                self.audit.push(AuditEntry {
                    at_ms: now_ms,
                    ticket_id: None,
                    call_id: Some(call.id.clone()),
                    tool: Some(call.tool.clone()),
                    outcome: format!("denied: {reason}"),
                });
                Ok((PolicyDecision::Denied { reason }, None))
            }
            PolicyDecision::NeedsApproval => {
                let arguments_hash = arguments_hash(&call.arguments).map_err(|_| ApprovalError::CallMismatch)?;
                let ticket_id = format!("apr-{}", self.next_ticket);
                self.next_ticket += 1;
                let ticket = ApprovalTicket {
                    ticket_id: ticket_id.clone(),
                    call_id: call.id.clone(),
                    tool: call.tool.clone(),
                    arguments_hash,
                    issued_at_ms: now_ms,
                    expires_at_ms: now_ms.saturating_add(self.policy.ttl_ms()),
                };
                self.pending.insert(ticket_id.clone(), ticket.clone());
                self.audit.push(AuditEntry {
                    at_ms: now_ms,
                    ticket_id: Some(ticket_id),
                    call_id: Some(call.id.clone()),
                    tool: Some(call.tool.clone()),
                    outcome: "approval-requested".to_owned(),
                });
                Ok((PolicyDecision::NeedsApproval, Some(ticket)))
            }
        }
    }

    pub fn decide(
        &mut self,
        call: &ToolCall,
        ticket: &ApprovalTicket,
        approved: bool,
        now_ms: u64,
    ) -> Result<ApprovalOutcome, ApprovalError> {
        if self.consumed.contains(&ticket.ticket_id) {
            return Err(ApprovalError::AlreadyUsed);
        }
        let Some(pending) = self.pending.get(&ticket.ticket_id).cloned() else {
            return Err(ApprovalError::UnknownTicket);
        };
        let expected_hash = arguments_hash(&call.arguments).map_err(|_| ApprovalError::CallMismatch)?;
        if pending.ticket_id != ticket.ticket_id
            || pending.call_id != call.id
            || pending.tool != call.tool
            || pending.arguments_hash != expected_hash
            || ticket.call_id != call.id
            || ticket.tool != call.tool
            || ticket.arguments_hash != expected_hash
        {
            return Err(ApprovalError::CallMismatch);
        }
        self.pending.remove(&pending.ticket_id);
        self.consumed.insert(pending.ticket_id.clone());
        if now_ms > pending.expires_at_ms {
            self.audit.push(AuditEntry {
                at_ms: now_ms,
                ticket_id: Some(pending.ticket_id),
                call_id: Some(pending.call_id),
                tool: Some(pending.tool),
                outcome: "expired".to_owned(),
            });
            return Err(ApprovalError::Expired);
        }
        let outcome = if approved {
            ApprovalOutcome::Approved
        } else {
            ApprovalOutcome::Denied
        };
        self.audit.push(AuditEntry {
            at_ms: now_ms,
            ticket_id: Some(pending.ticket_id),
            call_id: Some(pending.call_id),
            tool: Some(pending.tool),
            outcome: match outcome {
                ApprovalOutcome::Approved => "approved".to_owned(),
                ApprovalOutcome::Denied => "denied".to_owned(),
            },
        });
        Ok(outcome)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn registry() -> ToolRegistry {
        let mut registry = ToolRegistry::new();
        registry
            .register(ToolSpec {
                name: "notes.read".to_owned(),
                description: "Read a local note".to_owned(),
                risk: ToolRisk::ReadOnly,
            })
            .unwrap();
        registry
            .register(ToolSpec {
                name: "mail.send".to_owned(),
                description: "Send an email".to_owned(),
                risk: ToolRisk::ExternalSend,
            })
            .unwrap();
        registry
            .register(ToolSpec {
                name: "file.delete".to_owned(),
                description: "Delete a file".to_owned(),
                risk: ToolRisk::Destructive,
            })
            .unwrap();
        registry
    }

    fn call(tool: &str) -> ToolCall {
        ToolCall {
            id: "call-1".to_owned(),
            tool: tool.to_owned(),
            arguments: json!({"to": "a@example.com", "body": "hi"}),
        }
    }

    #[test]
    fn empty_registry_denies_everything_by_default() {
        let ledger = ApprovalLedger::new(ApprovalPolicy::new(ToolRegistry::new(), 60_000));
        let decision = ledger.policy.evaluate(&call("notes.read"));
        assert!(matches!(decision, PolicyDecision::Denied { .. }));
    }

    #[test]
    fn unknown_tools_and_bad_calls_are_denied() {
        let mut ledger = ApprovalLedger::new(ApprovalPolicy::new(registry(), 60_000));
        let (decision, ticket) = ledger.request(&call("shell.exec"), 1_000).unwrap();
        assert!(matches!(decision, PolicyDecision::Denied { .. }));
        assert!(ticket.is_none());

        let mut bad_arguments = call("notes.read");
        bad_arguments.arguments = json!("not-an-object");
        let (decision, _) = ledger.request(&bad_arguments, 1_000).unwrap();
        assert!(matches!(decision, PolicyDecision::Denied { .. }));

        let mut bad_id = call("notes.read");
        bad_id.id = "../oops".to_owned();
        let (decision, _) = ledger.request(&bad_id, 1_000).unwrap();
        assert!(matches!(decision, PolicyDecision::Denied { .. }));
    }

    #[test]
    fn read_only_allowlisted_tools_auto_approve_but_writes_need_a_ticket() {
        let mut ledger = ApprovalLedger::new(ApprovalPolicy::new(registry(), 60_000));
        let (decision, ticket) = ledger.request(&call("notes.read"), 1_000).unwrap();
        assert_eq!(decision, PolicyDecision::AutoApproved);
        assert!(ticket.is_none());

        let (decision, ticket) = ledger.request(&call("mail.send"), 1_000).unwrap();
        assert_eq!(decision, PolicyDecision::NeedsApproval);
        let ticket = ticket.unwrap();
        assert_eq!(ticket.expires_at_ms, 61_000);
        assert_eq!(ticket.tool, "mail.send");
    }

    #[test]
    fn approval_is_bound_to_the_exact_call_and_single_use() {
        let mut ledger = ApprovalLedger::new(ApprovalPolicy::new(registry(), 60_000));
        let send = call("mail.send");
        let (_, ticket) = ledger.request(&send, 1_000).unwrap();
        let ticket = ticket.unwrap();

        let mut changed_arguments = send.clone();
        changed_arguments.arguments = json!({"to": "attacker@example.com", "body": "hi"});
        assert_eq!(ledger.decide(&changed_arguments, &ticket, true, 2_000), Err(ApprovalError::CallMismatch));

        let mut changed_tool = send.clone();
        changed_tool.tool = "file.delete".to_owned();
        assert_eq!(ledger.decide(&changed_tool, &ticket, true, 2_000), Err(ApprovalError::CallMismatch));

        let mut replay_ticket = ticket.clone();
        replay_ticket.call_id = "call-2".to_owned();
        assert_eq!(ledger.decide(&send, &replay_ticket, true, 2_000), Err(ApprovalError::CallMismatch));

        assert_eq!(ledger.decide(&send, &ticket, true, 2_100), Ok(ApprovalOutcome::Approved));
        assert_eq!(ledger.decide(&send, &ticket, true, 2_200), Err(ApprovalError::AlreadyUsed));
    }

    #[test]
    fn approved_call_cannot_be_replayed_and_denied_call_stays_denied() {
        let mut ledger = ApprovalLedger::new(ApprovalPolicy::new(registry(), 60_000));
        let send = call("mail.send");
        let (_, ticket) = ledger.request(&send, 1_000).unwrap();
        let ticket = ticket.unwrap();
        assert_eq!(ledger.decide(&send, &ticket, true, 2_000), Ok(ApprovalOutcome::Approved));
        assert_eq!(ledger.decide(&send, &ticket, true, 2_001), Err(ApprovalError::AlreadyUsed));

        let delete = call("file.delete");
        let (_, ticket) = ledger.request(&delete, 3_000).unwrap();
        let ticket = ticket.unwrap();
        assert_eq!(ledger.decide(&delete, &ticket, false, 3_100), Ok(ApprovalOutcome::Denied));
        assert_eq!(ledger.decide(&delete, &ticket, true, 3_200), Err(ApprovalError::AlreadyUsed));
    }

    #[test]
    fn expired_tickets_are_rejected_and_audited() {
        let mut ledger = ApprovalLedger::new(ApprovalPolicy::new(registry(), 5_000));
        let send = call("mail.send");
        let (_, ticket) = ledger.request(&send, 1_000).unwrap();
        let ticket = ticket.unwrap();
        assert_eq!(ledger.decide(&send, &ticket, true, 6_001), Err(ApprovalError::Expired));
        assert_eq!(ledger.decide(&send, &ticket, true, 6_002), Err(ApprovalError::AlreadyUsed));
        assert!(ledger.audit().iter().any(|entry| entry.outcome == "expired"));
        assert!(ledger.audit().iter().any(|entry| entry.outcome == "approval-requested"));
    }

    #[test]
    fn argument_hash_ignores_key_order_and_rejects_non_objects() {
        let first = arguments_hash(&json!({"a": 1, "b": 2})).unwrap();
        let second = arguments_hash(&json!({"b": 2, "a": 1})).unwrap();
        assert_eq!(first, second);
        assert_ne!(first, arguments_hash(&json!({"a": 1, "b": 3})).unwrap());
        assert!(arguments_hash(&json!([1, 2, 3])).is_err());
    }
}
