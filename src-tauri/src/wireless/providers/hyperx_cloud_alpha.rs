//! HID protocol provider for HyperX Cloud Alpha Wireless.
//!
//! Protocol verified against `omarafifi-1/Ungenuity` (`CloudAlphaWirelessProtocol.cs`):
//! - VID `0x03F0`, PID `0x098D`
//! - Usage Page `0xFF43`, Usage `0x0202`
//! - Interrupt Report ID `0x21`, Header `0xBB`, exact length 31 bytes

use crate::wireless::provider::{
    HidMatchCriteria, HidTransportKind, WirelessEvent, WirelessHeadsetProvider,
};

pub const VENDOR_ID: u16 = 0x03F0;
pub const PRODUCT_ID: u16 = 0x098D;
pub const PRODUCT_IDS: &[u16] = &[PRODUCT_ID];

pub const TARGET_USAGE_PAGE: u16 = 0xFF43;
pub const TARGET_USAGE: u16 = 0x0202;
pub const REPORT_LEN: usize = 31;
const MIN_FRAME_LEN: usize = 4;

const REPORT_ID: u8 = 0x21;
const HEADER_BYTE: u8 = 0xBB;

const CMD_GET_CONNECTION: u8 = 0x03;
const CMD_GET_BATTERY: u8 = 0x0B;
const CMD_GET_CHARGING: u8 = 0x0C;

const EVENT_POWER_STATE: u8 = 0x24;
const EVENT_CHARGING: u8 = 0x26;

const POWER_DISCONNECTED: u8 = 0x01;
const POWER_CONNECTED: u8 = 0x02;

const ENDPOINT_PATTERNS: &[&str] = &["hyperx cloud alpha wireless", "cloud alpha wireless"];

pub struct CloudAlphaWirelessProvider;

impl CloudAlphaWirelessProvider {
    fn build_get_frame(opcode: u8, out_len: usize) -> Vec<u8> {
        let len = out_len.max(REPORT_LEN);
        let mut frame = vec![0u8; len];
        frame[0] = REPORT_ID;
        frame[1] = HEADER_BYTE;
        frame[2] = opcode;
        frame[3] = 0x00;
        frame
    }

    fn has_valid_header(report: &[u8]) -> bool {
        report.len() >= MIN_FRAME_LEN && report[0] == REPORT_ID && report[1] == HEADER_BYTE
    }
}

impl WirelessHeadsetProvider for CloudAlphaWirelessProvider {
    fn id(&self) -> &'static str {
        "hyperx-cloud-alpha-wireless"
    }

    fn model_name(&self) -> &'static str {
        "HyperX Cloud Alpha Wireless"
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
            exact_feature_len: None,
            transport: HidTransportKind::Interrupt,
        }
    }

    fn endpoint_name_patterns(&self) -> &'static [&'static str] {
        ENDPOINT_PATTERNS
    }

    fn build_link_query(&self, out_len: usize) -> Vec<u8> {
        Self::build_get_frame(CMD_GET_CONNECTION, out_len)
    }

    fn parse_link_reply(&self, report: &[u8]) -> Option<Option<bool>> {
        if !Self::has_valid_header(report) || report[2] != CMD_GET_CONNECTION {
            return None;
        }
        match report[3] {
            POWER_CONNECTED => Some(Some(true)),
            POWER_DISCONNECTED => Some(Some(false)),
            _ => Some(None),
        }
    }

    fn build_battery_query(&self, out_len: usize) -> Option<Vec<u8>> {
        Some(Self::build_get_frame(CMD_GET_BATTERY, out_len))
    }

    fn parse_battery_reply(&self, report: &[u8]) -> Option<Option<u8>> {
        if !Self::has_valid_header(report) || report[2] != CMD_GET_BATTERY {
            return None;
        }
        // Trailing bytes (report[4..30]) may carry voltage/telemetry on firmware v41.8+.
        if report[3] > 100 {
            return Some(None);
        }
        Some(Some(report[3]))
    }

    fn build_charging_query(&self, out_len: usize) -> Option<Vec<u8>> {
        Some(Self::build_get_frame(CMD_GET_CHARGING, out_len))
    }

    fn parse_charging_reply(&self, report: &[u8]) -> Option<Option<bool>> {
        if !Self::has_valid_header(report) || report[2] != CMD_GET_CHARGING {
            return None;
        }
        match report[3] {
            0x01 => Some(Some(true)),
            0x00 => Some(Some(false)),
            _ => Some(None),
        }
    }

    fn parse_notification(&self, report: &[u8]) -> Option<WirelessEvent> {
        if !Self::has_valid_header(report) {
            return None;
        }

        match report[2] {
            EVENT_POWER_STATE => match report[3] {
                POWER_CONNECTED => Some(WirelessEvent::LinkChanged(true)),
                POWER_DISCONNECTED => Some(WirelessEvent::LinkChanged(false)),
                _ => None,
            },
            EVENT_CHARGING => match report[3] {
                0x01 => Some(WirelessEvent::ChargingChanged(true)),
                0x00 => Some(WirelessEvent::ChargingChanged(false)),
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
    fn builds_expected_31_byte_frames() {
        let p = CloudAlphaWirelessProvider;

        let link = p.build_link_query(31);
        assert_eq!(link.len(), 31);
        assert_eq!(&link[..4], &[0x21, 0xBB, 0x03, 0x00]);

        let bat = p.build_battery_query(31).unwrap();
        assert_eq!(&bat[..4], &[0x21, 0xBB, 0x0B, 0x00]);

        let chg = p.build_charging_query(31).unwrap();
        assert_eq!(&chg[..4], &[0x21, 0xBB, 0x0C, 0x00]);
    }

    #[test]
    fn parses_link_battery_and_charging_replies() {
        let p = CloudAlphaWirelessProvider;

        assert_eq!(
            p.parse_link_reply(&[0x21, 0xBB, 0x03, 0x02]),
            Some(Some(true))
        );
        assert_eq!(
            p.parse_link_reply(&[0x21, 0xBB, 0x03, 0x01]),
            Some(Some(false))
        );
        assert_eq!(p.parse_link_reply(&[0x21, 0xBB, 0x03, 0xFF]), Some(None));

        // Allows non-zero trailing telemetry bytes (e.g. v41.8 firmware).
        assert_eq!(
            p.parse_battery_reply(&[0x21, 0xBB, 0x0B, 0x2C, 0x0E, 0xF4, 0x01]),
            Some(Some(44))
        );
        assert_eq!(p.parse_battery_reply(&[0x21, 0xBB, 0x0B, 101]), Some(None));

        assert_eq!(
            p.parse_charging_reply(&[0x21, 0xBB, 0x0C, 0x01]),
            Some(Some(true))
        );
        assert_eq!(
            p.parse_charging_reply(&[0x21, 0xBB, 0x0C, 0x00]),
            Some(Some(false))
        );
        assert_eq!(
            p.parse_charging_reply(&[0x21, 0xBB, 0x0C, 0x02]),
            Some(None)
        );
    }

    #[test]
    fn parses_unsolicited_events_and_rejects_solicited_opcodes() {
        let p = CloudAlphaWirelessProvider;

        assert_eq!(
            p.parse_notification(&[0x21, 0xBB, 0x24, 0x02]),
            Some(WirelessEvent::LinkChanged(true))
        );
        assert_eq!(
            p.parse_notification(&[0x21, 0xBB, 0x24, 0x01]),
            Some(WirelessEvent::LinkChanged(false))
        );
        assert_eq!(
            p.parse_notification(&[0x21, 0xBB, 0x26, 0x01]),
            Some(WirelessEvent::ChargingChanged(true))
        );
        // Solicited opcode 0x05 must not be parsed as unsolicited event.
        assert_eq!(p.parse_notification(&[0x21, 0xBB, 0x05, 0x01]), None);
    }
}
