//! LaraNative Dev's own screens, as a LaraNative app: the phone shell in `native/` runs it, and
//! connects to `laranative dev` on a laptop when one of its screens asks ([`connection`]).

mod app;
pub mod connection;
pub mod demo;
pub mod http;
pub mod listeners;
pub mod models;
pub mod routes;
pub mod testing;

pub use app::{configure, create};
