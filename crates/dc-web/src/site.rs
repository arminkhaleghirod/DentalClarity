//! Where the app is hosted, and whether it runs without a server.
//!
//! The practice server serves the app at the root of its address. The static
//! demo (docs/STATIC_DEMO.md) lives under a sub-path such as
//! `/DentalClarity` and answers API calls from recordings, so every absolute
//! path in the app is built with [`path`], router links included: the router
//! uses absolute links as they are.

/// True in the static demo, where nothing is generated live.
pub const RECORDED: bool = cfg!(feature = "static-demo");

/// The sub-path the app is hosted under, without a trailing slash; empty at
/// the root. Set by `DC_WEB_BASE` at build time.
pub const BASE: &str = match option_env!("DC_WEB_BASE") {
    Some(base) => base,
    None => "",
};

/// `path`, which starts with `/`, as an address on this site.
pub fn path(path: &str) -> String {
    format!("{BASE}{path}")
}

/// The part of a page address below [`BASE`], or `None` outside it.
pub fn local(pathname: &str) -> Option<&str> {
    pathname.strip_prefix(BASE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_round_trip() {
        assert_eq!(local(&path("/present")), Some("/present"));
        assert_eq!(path("/favicon.svg"), format!("{BASE}/favicon.svg"));
    }
}
