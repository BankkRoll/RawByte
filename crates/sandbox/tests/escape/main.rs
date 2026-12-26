//! Tries to get out of the sandbox.
//!
//! Where it is harmless, each attempt first runs outside and must work there. Otherwise a refusal
//! inside would prove nothing. Everything that is attacked is a marker made by the test: no file,
//! registry entry, clipboard or server of the person who runs the tests is used.

#[cfg(test)]
mod files;
#[cfg(test)]
#[cfg(not(target_env = "musl"))]
mod gate;
#[cfg(test)]
mod limits;
#[cfg(test)]
#[cfg(target_os = "linux")]
mod linux;
#[cfg(test)]
mod network;
#[cfg(test)]
mod processes;
#[cfg(test)]
mod starting;
#[cfg(test)]
mod support;
#[cfg(test)]
#[cfg(windows)]
mod windows;
