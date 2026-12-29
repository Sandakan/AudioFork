/// HID transport mechanism used to communicate with a wireless headset dongle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HidTransportKind {
    /// Interrupt Output/Input reports via `WriteFile` / `ReadFile`.
    Interrupt,
    /// Future: Feature reports via `HidD_SetFeature` / `HidD_GetFeature`.
    Feature,
}

/// Criteria used to match a plugged-in USB HID interface to a provider.
#[derive(Debug, Clone, Copy)]
pub struct HidMatchCriteria {
    pub vendor_id: u16,
    pub product_ids: &'static [u16],
    pub usage_page: u16,
    pub usage: u16,
    pub min_input_len: usize,
    pub min_output_len: usize,
    pub exact_input_len: Option<usize>,
    pub exact_output_len: Option<usize>,
    pub exact_feature_len: Option<usize>,
    pub transport: HidTransportKind,
}

/// Unsolicited telemetry/state event pushed by a wireless headset dongle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WirelessEvent {
    LinkChanged(bool),
    BatteryChanged(u8),
    ChargingChanged(bool),
}

/// Extensible contract for a 2.4 GHz wireless headset USB dongle protocol.
///
/// Adding a new headset model requires implementing this trait in a new file under
/// `wireless/providers/` and registering it in `providers::default_providers()`.
pub trait WirelessHeadsetProvider: Send + Sync {
    /// Stable unique identifier (e.g. `"hyperx-cloud3s-wireless"`).
    fn id(&self) -> &'static str;

    /// Human-readable headset model name.
    fn model_name(&self) -> &'static str;

    /// USB HID matching criteria for the dongle's control interface.
    fn match_criteria(&self) -> HidMatchCriteria;

    /// Lowercase substrings used as a fallback when `PKEY_Device_ContainerId` is unavailable
    /// or does not match the HID interface directly.
    fn endpoint_name_patterns(&self) -> &'static [&'static str];

    /// Timeout for request/response HID queries in milliseconds.
    fn query_timeout_ms(&self) -> u32 {
        900
    }

    /// Interval between fallback telemetry polls while connected, in seconds.
    fn fallback_poll_interval_secs(&self) -> u64 {
        60
    }

    /// Delay after waking from standby before refreshing battery/charging telemetry.
    fn wake_refresh_delay_ms(&self) -> u64 {
        400
    }

    /// Builds the outgoing report used to probe whether the headset is currently linked (powered on).
    fn build_link_query(&self, out_len: usize) -> Vec<u8>;

    /// Parses a response to `build_link_query`.
    ///
    /// - `None`: report is not a reply to the link query.
    /// - `Some(Some(true))`: headset is linked (powered on).
    /// - `Some(Some(false))`: headset is not linked (powered off / out of range).
    /// - `Some(None)`: dongle replied with a standby / no-value sentinel (treat as off).
    fn parse_link_reply(&self, report: &[u8]) -> Option<Option<bool>>;

    /// Builds the outgoing report used to query battery percentage (0–100), if supported.
    fn build_battery_query(&self, _out_len: usize) -> Option<Vec<u8>> {
        None
    }

    /// Parses a response to `build_battery_query`.
    ///
    /// - `None`: report is not a battery reply.
    /// - `Some(Some(pct))`: valid battery percentage `0..=100`.
    /// - `Some(None)`: standby / no-value sentinel (treat as off).
    fn parse_battery_reply(&self, _report: &[u8]) -> Option<Option<u8>> {
        None
    }

    /// Builds the outgoing report used to query charging state, if supported.
    fn build_charging_query(&self, _out_len: usize) -> Option<Vec<u8>> {
        None
    }

    /// Parses a response to `build_charging_query`.
    ///
    /// - `None`: report is not a charging reply.
    /// - `Some(Some(charging))`: charging status (`true` = charging, `false` = not charging/full).
    /// - `Some(None)`: standby / no-value sentinel (treat as off).
    fn parse_charging_reply(&self, _report: &[u8]) -> Option<Option<bool>> {
        None
    }

    /// Parses an unsolicited HID input report pushed by the dongle.
    fn parse_notification(&self, _report: &[u8]) -> Option<WirelessEvent> {
        None
    }
}
