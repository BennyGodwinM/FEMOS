//! IGES import is not implemented. CAD systems that write IGES also write
//! STEP, which carries the topology a solid needs; IGES 5.3 trimmed surfaces
//! (entity 144) often do not. A reader would go here, returning the same
//! [`crate::Import`] as the STEP reader.

/// Always an error saying what to do instead.
pub fn import_iges(_bytes: &[u8]) -> Result<crate::Import, crate::StepError> {
    Err(crate::StepError {
        line: 0,
        message:
            "IGES files are not supported yet; export the part as STEP (AP203, AP214 or AP242)"
                .into(),
    })
}
