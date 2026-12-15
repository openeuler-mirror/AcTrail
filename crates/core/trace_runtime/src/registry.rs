//! Active-trace registry ownership and indexing boundaries.

#[path = "admission.rs"]
mod admission;
#[path = "entry.rs"]
mod entry;

use std::collections::BTreeMap;
use std::time::SystemTime;

use collector_capability::CollectorDescriptor;
use model_core::capability::Capability;
use model_core::ids::{TraceId, TraceName};
use model_core::process::{ExitStatus, MembershipState, ProcessIdentity, ProcessMembership};
use model_core::trace::{TlsEventToken, TraceLifecycleState, TraceRecord};

use crate::commands::{RootRemovalRequest, TrackTraceRequest};
use crate::membership::MembershipIndex;
use crate::sensor_plan::{NegotiationFailure, SensorPlan};
use crate::state_machine;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TraceOwnerPrincipal {
    pub uid: u32,
    pub pid_namespace: String,
    pub mount_namespace: String,
    pub host_pid_namespace: bool,
    pub host_mount_namespace: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TraceEntry {
    pub trace: TraceRecord,
    pub launch_mode: bool,
    pub profile_snapshot: config_core::trace_snapshot::CaptureProfileSnapshot,
    pub sensor_plan: SensorPlan,
    pub memberships: MembershipIndex,
    pub owner: Option<TraceOwnerPrincipal>,
    pub tls_event_token: TlsEventToken,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum RegistryError {
    TraceNotFound(TraceId),
    NegotiationFailed(Vec<NegotiationFailure>),
    RootMembershipMissing(TraceId),
    OwnerAlreadyBound(TraceId),
    ParentMembershipMissing(ProcessIdentity),
    PropagationDisabled(ProcessIdentity),
    InvalidStateTransition(state_machine::StateTransitionError),
    TraceIdentityGenerationFailed(String),
}

pub struct TraceRuntime {
    next_trace_id: u64,
    collectors: Vec<CollectorDescriptor>,
    traces: BTreeMap<TraceId, TraceEntry>,
}

impl TraceRuntime {
    pub fn new(collectors: Vec<CollectorDescriptor>, initial_trace_id: u64) -> Self {
        Self {
            next_trace_id: initial_trace_id,
            collectors,
            traces: BTreeMap::new(),
        }
    }

    /// Advances allocation past IDs retained by another persistent store.
    pub fn advance_trace_id_seed(&mut self, minimum: u64) {
        self.next_trace_id = self.next_trace_id.max(minimum);
    }

    pub fn reserve_trace_id(&mut self) -> TraceId {
        let trace_id = TraceId::new(self.next_trace_id);
        self.next_trace_id += 1;
        trace_id
    }

    pub fn negotiate(
        &self,
        snapshot: &config_core::trace_snapshot::CaptureProfileSnapshot,
    ) -> Result<SensorPlan, RegistryError> {
        SensorPlan::negotiate(snapshot, &self.collectors).map_err(RegistryError::NegotiationFailed)
    }

    pub fn create_starting_trace(
        &mut self,
        trace_id: TraceId,
        request: TrackTraceRequest,
        sensor_plan: SensorPlan,
    ) -> Result<(), RegistryError> {
        let entry = TraceEntry::create(trace_id, request, sensor_plan)?;
        self.traces.insert(trace_id, entry);
        Ok(())
    }

    pub fn bind_trace_owner(
        &mut self,
        trace_id: TraceId,
        owner: TraceOwnerPrincipal,
    ) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        if entry.owner.is_some() {
            return Err(RegistryError::OwnerAlreadyBound(trace_id));
        }
        entry.owner = Some(owner);
        Ok(())
    }

    pub fn activate_trace(
        &mut self,
        trace_id: TraceId,
        started_at: SystemTime,
    ) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        entry.memberships.activate_all();
        state_machine::start_trace(&mut entry.trace, started_at)
            .map_err(RegistryError::InvalidStateTransition)
    }

    pub fn insert_membership(
        &mut self,
        trace_id: TraceId,
        membership: ProcessMembership,
    ) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        entry.memberships.insert(membership);
        Ok(())
    }

    /// Registers a child under an existing parent that permits capture and
    /// propagation. Missing or ineligible parents return an error without
    /// changing membership state. The caller delivers the resulting record to storage.
    pub fn inherit_process(
        &mut self,
        trace_id: TraceId,
        parent_identity: &ProcessIdentity,
        child_identity: ProcessIdentity,
        observed_at: SystemTime,
    ) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        let parent = entry
            .memberships
            .get(parent_identity)
            .cloned()
            .ok_or_else(|| RegistryError::ParentMembershipMissing(parent_identity.clone()))?;
        if !parent.can_inherit() {
            return Err(RegistryError::PropagationDisabled(parent.identity));
        }

        let membership = ProcessMembership::inherited(
            trace_id,
            child_identity,
            parent.identity.clone(),
            observed_at,
        );
        entry.memberships.insert(membership);
        Ok(())
    }

    pub fn insert_observed_child(
        &mut self,
        trace_id: TraceId,
        parent_identity: &ProcessIdentity,
        child_identity: ProcessIdentity,
        observed_at: SystemTime,
    ) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        let parent = entry
            .memberships
            .get(parent_identity)
            .cloned()
            .ok_or_else(|| RegistryError::ParentMembershipMissing(parent_identity.clone()))?;
        // An observed fork records an existing relationship. Later capture or
        // propagation changes must not reject an event already collected.
        let membership = ProcessMembership::inherited(
            trace_id,
            child_identity,
            parent.identity.clone(),
            observed_at,
        );
        entry.memberships.insert(membership);
        Ok(())
    }

    pub fn track_remove_root(&mut self, request: RootRemovalRequest) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&request.trace_id)
            .ok_or(RegistryError::TraceNotFound(request.trace_id))?;
        let root_identity = entry.trace.root_process_identity.clone();
        let root = entry
            .memberships
            .get_mut(&root_identity)
            .ok_or(RegistryError::RootMembershipMissing(request.trace_id))?;
        root.disable_capture();
        root.disable_propagation();
        self.reconcile_lifecycle(request.trace_id, request.removed_at)
    }

    pub fn mark_process_exited(
        &mut self,
        trace_id: TraceId,
        identity: &ProcessIdentity,
        status: ExitStatus,
    ) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        let membership = entry
            .memberships
            .get_mut(identity)
            .ok_or_else(|| RegistryError::ParentMembershipMissing(identity.clone()))?;
        let observed_at = status.observed_at;
        membership.mark_exited(status);
        self.reconcile_lifecycle(trace_id, observed_at)
    }

    pub fn mark_degraded(&mut self, trace_id: TraceId) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        state_machine::degrade_trace(&mut entry.trace);
        Ok(())
    }

    pub fn fail_trace(
        &mut self,
        trace_id: TraceId,
        failed_at: SystemTime,
    ) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        state_machine::fail_trace(&mut entry.trace, failed_at)
            .map_err(RegistryError::InvalidStateTransition)
    }

    /// Completes a draining trace only after its managed resource boundary has
    /// been durably finalized. Open memberships remain intact as evidence and
    /// degrade trace health instead of blocking the transition indefinitely.
    pub fn complete_after_resource_barrier(
        &mut self,
        trace_id: TraceId,
        completed_at: SystemTime,
    ) -> Result<bool, RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        let has_open_memberships = entry.memberships.has_capturable_members();
        if has_open_memberships {
            state_machine::degrade_trace(&mut entry.trace);
        }
        if entry.trace.lifecycle_state == TraceLifecycleState::Draining {
            state_machine::complete_trace(&mut entry.trace, completed_at)
                .map_err(RegistryError::InvalidStateTransition)?;
        } else if !entry.trace.lifecycle_state.is_terminal() {
            return Err(RegistryError::InvalidStateTransition(
                state_machine::StateTransitionError {
                    from: entry.trace.lifecycle_state,
                    to: TraceLifecycleState::Completed,
                },
            ));
        }
        Ok(has_open_memberships)
    }

    pub fn get_trace(&self, trace_id: TraceId) -> Option<&TraceEntry> {
        self.traces.get(&trace_id)
    }

    /// Returns the public trace metadata and lifecycle, or None after forgetting it.
    pub fn trace_record(&self, trace_id: TraceId) -> Option<&TraceRecord> {
        self.traces.get(&trace_id).map(|entry| &entry.trace)
    }

    /// Whether the negotiated collector plan includes this capability.
    /// This describes the plan, not collector health; unknown traces return false.
    pub fn has_capability(&self, trace_id: TraceId, capability: &Capability) -> bool {
        self.traces.get(&trace_id).is_some_and(|entry| {
            entry
                .sensor_plan
                .collectors
                .iter()
                .any(|collector| collector.capabilities.contains(capability))
        })
    }

    /// Returns capture-enabled Starting or Active members, including the root
    /// when eligible. Exited/disabled members and unknown traces yield no items.
    /// These are trace identities; callers resolve current host coordinates separately.
    pub fn capturable_processes(
        &self,
        trace_id: TraceId,
    ) -> impl Iterator<Item = ProcessIdentity> + '_ {
        self.traces
            .get(&trace_id)
            .into_iter()
            .flat_map(|entry| entry.memberships.capturable_processes())
    }

    pub fn forget_trace(&mut self, trace_id: TraceId) -> Option<TraceEntry> {
        self.traces.remove(&trace_id)
    }

    pub fn find_membership(
        &self,
        identity: &ProcessIdentity,
    ) -> Option<(TraceId, ProcessMembership)> {
        self.traces.iter().find_map(|(trace_id, entry)| {
            entry
                .memberships
                .get(identity)
                .cloned()
                .map(|membership| (*trace_id, membership))
        })
    }

    pub fn find_membership_in_trace(
        &self,
        trace_id: TraceId,
        identity: &ProcessIdentity,
    ) -> Option<ProcessMembership> {
        self.traces
            .get(&trace_id)?
            .memberships
            .get(identity)
            .cloned()
    }

    pub fn list_trace_records(&self) -> Vec<&TraceRecord> {
        self.traces.values().map(|entry| &entry.trace).collect()
    }

    pub fn find_trace_by_name(&self, name: &TraceName) -> Option<&TraceEntry> {
        self.traces
            .values()
            .find(|entry| entry.trace.display_name == *name)
    }

    fn reconcile_lifecycle(
        &mut self,
        trace_id: TraceId,
        observed_at: SystemTime,
    ) -> Result<(), RegistryError> {
        let entry = self
            .traces
            .get_mut(&trace_id)
            .ok_or(RegistryError::TraceNotFound(trace_id))?;
        if entry.trace.lifecycle_state.is_terminal() {
            return Ok(());
        }

        let root = entry
            .memberships
            .get(&entry.trace.root_process_identity)
            .ok_or(RegistryError::RootMembershipMissing(trace_id))?;
        let root_exited = matches!(root.state, MembershipState::Exited);
        if root.capture_enabled && !root_exited {
            return Ok(());
        }

        // The root is no longer capturable, so any capturable member is a
        // descendant that still needs observation before the trace can end.
        if entry.memberships.has_capturable_members() {
            if entry.trace.lifecycle_state == TraceLifecycleState::Active {
                state_machine::begin_draining(&mut entry.trace, observed_at)
                    .map_err(RegistryError::InvalidStateTransition)?;
            }
        } else if root_exited {
            state_machine::exit_trace(&mut entry.trace, observed_at)
                .map_err(RegistryError::InvalidStateTransition)?;
        } else {
            state_machine::complete_trace(&mut entry.trace, observed_at)
                .map_err(RegistryError::InvalidStateTransition)?;
        }

        Ok(())
    }
}
