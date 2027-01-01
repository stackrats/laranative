//! The app behind the demo code on laranative.com. `server/` runs a copy of it for each phone that
//! scans the code, with a database of its own that's deleted when the phone leaves.
//!
//! Nothing here takes typed text, or asks for photos, a location, contacts or the camera, and the
//! server leaves out the phone's name. The website's privacy policy says so: keep it true.

mod app;
pub mod http;
pub mod models;
pub mod routes;
pub mod testing;

pub use app::{configure, create};
