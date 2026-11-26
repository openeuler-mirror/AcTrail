//! User-space process membership truth and inheritance rules.

use std::collections::BTreeMap;

use model_core::process::{ProcessIdentity, ProcessMembership};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct MembershipIndex {
    by_identity: BTreeMap<ProcessIdentity, ProcessMembership>,
}

impl MembershipIndex {
    pub fn new(root: ProcessMembership) -> Self {
        let mut by_identity = BTreeMap::new();
        by_identity.insert(root.identity.clone(), root);
        Self { by_identity }
    }

    pub fn insert(&mut self, membership: ProcessMembership) {
        self.by_identity
            .insert(membership.identity.clone(), membership);
    }

    pub fn get(&self, identity: &ProcessIdentity) -> Option<&ProcessMembership> {
        self.by_identity.get(identity)
    }

    pub fn get_mut(&mut self, identity: &ProcessIdentity) -> Option<&mut ProcessMembership> {
        self.by_identity.get_mut(identity)
    }

    pub fn activate_all(&mut self) {
        for membership in self.by_identity.values_mut() {
            membership.activate();
        }
    }

    pub(super) fn has_capturable_members(&self) -> bool {
        self.capturable_processes().next().is_some()
    }

    pub(super) fn capturable_processes(&self) -> impl Iterator<Item = ProcessIdentity> + '_ {
        self.by_identity
            .values()
            .filter(|membership| membership.is_capturable())
            .map(|membership| membership.identity)
    }

    pub fn memberships(&self) -> impl Iterator<Item = &ProcessMembership> {
        self.by_identity.values()
    }
}
