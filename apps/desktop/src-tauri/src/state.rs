//! State owned by the Tauri core and shared by all commands.

use crate::auth::Auth;
use crate::connection::ConnectionMonitor;
use crate::prefs::Prefs;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::Mutex;

pub struct DesktopState {
    pub prefs: Mutex<Prefs>,
    pub prefs_path: PathBuf,
    pub monitor: Arc<ConnectionMonitor>,
    pub auth: Arc<Auth>,
}
