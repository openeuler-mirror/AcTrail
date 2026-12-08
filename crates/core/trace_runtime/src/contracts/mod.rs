//! Public requests, results, and persistence capabilities for trace operations.

mod admission;

pub use admission::{
    AdmittedTrace, BeginTraceAdmission, TraceAdmission, TraceAdmissionError, TraceAdmissionRecords,
    TraceAdmissionRepository,
};
