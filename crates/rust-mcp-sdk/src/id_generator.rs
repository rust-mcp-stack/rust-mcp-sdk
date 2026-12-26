mod fast_id_generator;
#[cfg(not(target_arch = "wasm32"))]
mod uuid_generator;
pub use crate::mcp_traits::IdGenerator;
pub use fast_id_generator::*;
#[cfg(not(target_arch = "wasm32"))]
pub use uuid_generator::*;
