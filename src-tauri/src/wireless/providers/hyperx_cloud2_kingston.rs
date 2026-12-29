//! HID protocol provider for Kingston HyperX Cloud II Wireless.
//!
//! Protocol verified against `omarafifi-1/Ungenuity` (`Cloud2WirelessKingstonProtocol.cs`):
//! - VID `0x0951`, PID `0x1718`
//! - Usage Page `0xFF13`, Usage `0x0001`
//! - Exact 62-byte Input/Output reports, 0-byte Feature report
//! - Output Report `0x06` prefix -> Input Report `0x0B 0x00 0xBB <subcmd>`

use crate::wireless::provider::{
    HidMatchCriteria, HidTransportKind, WirelessEvent, WirelessHeadsetProvider,
};

pub const VENDOR_ID: u16 = 0x0951;
pub const PRODUCT_ID: u16 = 0x1718;
pub const PRODUCT_IDS: &[u16] = &[PRODUCT_ID];

pub const TARGET_USAGE_PAGE: u16 = 0xFF13;
pub const TARGET_USAGE: u16 = 0x0001;
pub const REPORT_LEN: usize = 62;
pub const EXPECTED_FEATURE_LEN: usize = 0;

const INPUT_REPORT_EVENT: u8 = 0x0B;
const EVENT_HEADER: u8 = 0xBB;

const SUBCMD_CONNECTION: u8 = 0x01;
const SUBCMD_BATTERY: u8 = 0x02;
const SUBCMD_CHARGING: u8 = 0x03;

const CONN_AWAKE: u8 = 0x01;
const CONN_STANDBY: u8 = 0x03;
const CONN_CONNECTED_ALT: u8 = 0x04;

const CHARGING_UNPLUGGED: u8 = 0x00;
const CHARGING_ACTIVE: u8 = 0x01;
const CHARGING_FULL: u8 = 0x02;

const BOOT_DEBOUNCE_VOLTAGE_MV: u16 = 3500;

const QUERY_PREFIX: &[u8] = &[
    0x06, 0x00, 0x02, 0x00, 0x9A, 0x00, 0x00, 0x68, 0x4A, 0x8E, 0x0A, 0x00, 0x00, 0x00, 0xBB,
];

const ENDPOINT_PATTERNS: &[&str] = &["hyperx cloud ii wireless", "cloud ii wireless"];

pub struct Cloud2WirelessKingstonProvider;

impl Cloud2WirelessKingstonProvider {
    fn build_query(subcmd: u8, out_len: usize) -> Vec<u8> {
        let len = out_len.max(REPORT_LEN);
        let mut frame = vec![0u8; len];
        frame[..QUERY_PREFIX.len()].copy_from_slice(QUERY_PREFIX);
        frame[QUERY_PREFIX.len()] = subcmd;
        frame
    }

    fn has_event_header(report: &[u8]) -> bool {
        report.len() >= 5
            && report[0] == INPUT_REPORT_EVENT
            && report[1] == 0x00
            && report[2] == EVENT_HEADER
    }

    /// Parses battery percentage, returning `Some(None)` on asleep/invalid readings (`voltage == 0`)
    /// and ignoring transient boot `0%` readings when voltage is healthy (`>= 3500 mV`).
    fn decode_battery(report: &[u8]) -> Option<Option<u8>> {
        if !Self::has_event_header(report)
            || report[3] != SUBCMD_BATTERY
            || report.len() < 8
            || report[4] != 0x00
        {
            return None;
        }

        let voltage_mv = u16::from_be_bytes([report[5], report[6]]);
        let percent = report[7];

        if voltage_mv == 0 || percent > 100 {
            return Some(None);
        }

        // Ignore transient 0% reported during boot while battery voltage is healthy.
        if percent == 0 && voltage_mv >= BOOT_DEBOUNCE_VOLTAGE_MV {
            return None;
        }

        Some(Some(percent))
    }
}

impl WirelessHeadsetProvider for Cloud2WirelessKingstonProvider {
    fn id(&self) -> &'static str {
        "hyperx-cloud2-wireless-kingston"
    }

    fn model_name(&self) -> &'static str {
        "HyperX Cloud II Wireless"
    }

    fn match_criteria(&self) -> HidMatchCriteria {
        HidMatchCriteria {
            vendor_id: VENDOR_ID,
            product_ids: PRODUCT_IDS,
            usage_page: TARGET_USAGE_PAGE,
            usage: TARGET_USAGE,
            min_input_len: REPORT_LEN,
            min_output_len: REPORT_LEN,
            exact_input_len: Some(REPORT_LEN),
            exact_output_len: Some(REPORT_LEN),
            exact_feature_len: Some(EXPECTED_FEATURE_LEN),
            transport: HidTransportKind::Interrupt,
        }
    }

    fn endpoint_name_patterns(&self) -> &'static [&'static str] {
        ENDPOINT_PATTERNS
    }

    fn wake_refresh_delay_ms(&self) -> u64 {
        500
    }

    fn build_link_query(&self, out_len: usize) -> Vec<u8> {
        Self::build_query(SUBCMD_CONNECTION, out_len)
    }

    fn parse_link_reply(&self, report: &[u8]) -> Option<Option<bool>> {
        if !Self::has_event_header(report) || report[3] != SUBCMD_CONNECTION {
            return None;
        }
        match report[4] {
            CONN_AWAKE | CONN_CONNECTED_ALT => Some(Some(true)),
            CONN_STANDBY => Some(Some(false)),
            _ => None,
        }
    }

    fn build_battery_query(&self, out_len: usize) -> Option<Vec<u8>> {
        Some(Self::build_query(SUBCMD_BATTERY, out_len))
    }

    fn parse_battery_reply(&self, report: &[u8]) -> Option<Option<u8>> {
        Self::decode_battery(report)
    }

    fn build_charging_query(&self, out_len: usize) -> Option<Vec<u8>> {
        Some(Self::build_query(SUBCMD_CHARGING, out_len))
    }

    fn parse_charging_reply(&self, report: &[u8]) -> Option<Option<bool>> {
        if !Self::has_event_header(report) || report[3] != SUBCMD_CHARGING {
            return None;
        }
        match report[4] {
            CHARGING_ACTIVE => Some(Some(true)),
            CHARGING_UNPLUGGED | CHARGING_FULL => Some(Some(false)),
            _ => Some(None),
        }
    }

    fn parse_notification(&self, report: &[u8]) -> Option<WirelessEvent> {
        if !Self::has_event_header(report) {
            return None;
        }

        match report[3] {
            SUBCMD_CONNECTION => match report[4] {
                CONN_AWAKE | CONN_CONNECTED_ALT => Some(WirelessEvent::LinkChanged(true)),
                CONN_STANDBY => Some(WirelessEvent::LinkChanged(false)),
                _ => None,
            },
            SUBCMD_BATTERY => match Self::decode_battery(report) {
                Some(Some(pct)) => Some(WirelessEvent::BatteryChanged(pct)),
                _ => None,
            },
            SUBCMD_CHARGING => match report[4] {
                CHARGING_ACTIVE => Some(WirelessEvent::ChargingChanged(true)),
                CHARGING_UNPLUGGED | CHARGING_FULL => Some(WirelessEvent::ChargingChanged(false)),
                _ => None,
            },
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_expected_kingston_query_frames() {
        let p = Cloud2WirelessKingstonProvider;
        let conn = p.build_link_query(62);
        assert_eq!(conn.len(), 62);
        assert_eq!(&conn[..QUERY_PREFIX.len()], QUERY_PREFIX);
        assert_eq!(conn[QUERY_PREFIX.len()], SUBCMD_CONNECTION);

        let bat = p.build_battery_query(62).unwrap();
        assert_eq!(bat[QUERY_PREFIX.len()], SUBCMD_BATTERY);

        let chg = p.build_charging_query(62).unwrap();
        assert_eq!(chg[QUERY_PREFIX.len()], SUBCMD_CHARGING);
    }

    #[test]
    fn parses_connection_charging_and_battery_with_boot_debounce() {
        let p = Cloud2WirelessKingstonProvider;

        assert_eq!(
            p.parse_link_reply(&[0x0B, 0x00, 0xBB, 0x01, 0x01]),
            Some(Some(true))
        );
        assert_eq!(
            p.parse_link_reply(&[0x0B, 0x00, 0xBB, 0x01, 0x04]),
            Some(Some(true))
        );
        assert_eq!(
            p.parse_link_reply(&[0x0B, 0x00, 0xBB, 0x01, 0x03]),
            Some(Some(false))
        );

        // Normal reading: 3850 mV (0x0F0A), 65%
        assert_eq!(
            p.parse_battery_reply(&[0x0B, 0x00, 0xBB, 0x02, 0x00, 0x0F, 0x0A, 65]),
            Some(Some(65))
        );
        // Asleep sentinel: 0 mV
        assert_eq!(
            p.parse_battery_reply(&[0x0B, 0x00, 0xBB, 0x02, 0x00, 0x00, 0x00, 0]),
            Some(None)
        );
        // Transient boot 0% at healthy voltage (3850 mV >= 3500 mV) is ignored
        assert_eq!(
            p.parse_battery_reply(&[0x0B, 0x00, 0xBB, 0x02, 0x00, 0x0F, 0x0A, 0]),
            None
        );
        // True 0% at low voltage (3200 mV = 0x0C80) is reported
        assert_eq!(
            p.parse_battery_reply(&[0x0B, 0x00, 0xBB, 0x02, 0x00, 0x0C, 0x80, 0]),
            Some(Some(0))
        );

        assert_eq!(
            p.parse_charging_reply(&[0x0B, 0x00, 0xBB, 0x03, 0x01]),
            Some(Some(true))
        );
        assert_eq!(
            p.parse_charging_reply(&[0x0B, 0x00, 0xBB, 0x03, 0x02]),
            Some(Some(false))
        );
        assert_eq!(
            p.parse_charging_reply(&[0x0B, 0x00, 0xBB, 0x03, 0x00]),
            Some(Some(false))
        );
    }

    #[test]
    fn parses_unsolicited_notifications() {
        let p = Cloud2WirelessKingstonProvider;

        assert_eq!(
            p.parse_notification(&[0x0B, 0x00, 0xBB, 0x01, 0x01]),
            Some(WirelessEvent::LinkChanged(true))
        );
        assert_eq!(
            p.parse_notification(&[0x0B, 0x00, 0xBB, 0x01, 0x03]),
            Some(WirelessEvent::LinkChanged(false))
        );
        assert_eq!(
            p.parse_notification(&[0x0B, 0x00, 0xBB, 0x02, 0x00, 0x0F, 0x0A, 55]),
            Some(WirelessEvent::BatteryChanged(55))
        );
        assert_eq!(
            p.parse_notification(&[0x0B, 0x00, 0xBB, 0x03, 0x01]),
            Some(WirelessEvent::ChargingChanged(true))
        );
        // Pairing state (0x02) does not emit LinkChanged
        assert_eq!(p.parse_notification(&[0x0B, 0x00, 0xBB, 0x01, 0x02]), None);
    }
}
