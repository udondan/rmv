//! Client for the HAFAS ReST public transport API.
//!
//! Neutral towards the operator: no base URL default and no policy for the
//! access key. Reads the dialect versions 2.39 and 2.52.

#[cfg(test)]
mod tests {
    // Placeholder until the client lands: `cargo llvm-cov` needs some
    // instrumented code to produce a report at all.
    #[test]
    fn crate_builds() {
        assert_eq!(env!("CARGO_PKG_NAME"), "hafas");
    }
}
