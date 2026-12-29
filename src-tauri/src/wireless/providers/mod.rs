use std::sync::Arc;

use super::provider::WirelessHeadsetProvider;

pub mod hyperx_cloud3s;

/// Returns all built-in wireless headset providers.
///
/// Add new headset providers here (1 line each).
pub fn default_providers() -> Vec<Arc<dyn WirelessHeadsetProvider>> {
    vec![Arc::new(hyperx_cloud3s::Cloud3SWirelessProvider)]
}
