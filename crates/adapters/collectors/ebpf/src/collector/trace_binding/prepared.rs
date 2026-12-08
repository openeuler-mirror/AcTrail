//! Binds one prepared trace and owns cleanup of incomplete collector setup.

use collector_binding::{PreparedTraceBinding, TraceBindingHandle, TraceBindingTarget};
use collector_instance::{CollectorError, CollectorInstance};

use crate::EbpfCollector;

impl collector_instance::PreparedTraceCollector for EbpfCollector {
    /// Binds a target, installs prepared TLS probes, and seeds its initial members.
    /// After a successful bind, later failure attempts to unbind both running and launch
    /// targets. Cleanup failure is appended to the original error. A bind rejection does
    /// not unbind a pre-existing target. Shared TLS probes remain attached to the runtime;
    /// final trace events remain available through the collector's normal polling path.
    fn bind_prepared_trace(
        &mut self,
        request: PreparedTraceBinding<'_>,
    ) -> Result<TraceBindingHandle, CollectorError> {
        let PreparedTraceBinding {
            binding,
            target,
            tls_plans,
            members,
        } = request;
        let handle = match target {
            TraceBindingTarget::Existing => self.bind_trace(binding)?,
            TraceBindingTarget::Launch(pidfd) => self.bind_launch_trace(binding, pidfd)?,
        };
        let result = (|| {
            for plan in tls_plans {
                self.attach_dynamic_tls_plan(plan)?;
            }
            self.seed_trace_memberships(binding.trace_id, members)
        })();
        if let Err(mut error) = result {
            if let Err(cleanup) = CollectorInstance::unbind_trace(self, binding.trace_id) {
                error.message.push_str(&format!(
                    "; unbind cleanup failed at {}: {}",
                    cleanup.stage, cleanup.message
                ));
            }
            return Err(error);
        }
        Ok(handle)
    }
}
