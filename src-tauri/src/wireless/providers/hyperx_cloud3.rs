//! HID protocol provider for HyperX Cloud III Wireless.
//!
//! Protocol verified against `omarafifi-1/Ungenuity` (`Cloud3WirelessPacketBuilder.cs`):
//! - VID `0x03F0`, PID `0x05B7` (primary) / `0x0C9D` (secondary)
//! - Usage Page `0xFF13`, Usage `0x0001`
//! - Interrupt Report ID `0x66`, default length 62 bytes

use crate::wireless::provider::{
    HidMatchCriteria, HidTransportKind, WirelessEvent, WirelessHeadsetProvider,
};

pub const VENDOR_ID: u16 = 0x03F0;
pub const PRODUCT_ID_PRIMARY: u16 = 0x05B7;
pub const PRODUCT_ID_SECONDARY: u16 = 0x0C9D;
pub const PRODUCT_IDS: &[u16] = &[PRODUCT_ID_PRIMARY, PRODUCT_ID_SECONDARY];

pub const TARGET_USAGE_PAGE: u16 = 0xFF13;
pub const TARGET_USAGE: u16 = 0x0001;
pub const MIN_FRAME_LEN: usize = 5;

const REPORT_ID: u8 = 0x66;

const CMD_GET_WIRELESS_STATUS: u8 = 0x82;
const CMD_GET_BATTERY: u8 = 0x89;
const CMD_GET_CHARGING: u8 = 0x8A;

const EVENT_WIRELESS_STATUS: u8 = 0x0B;
const EVENT_CHARGING: u8 = 0x0C;
const EVENT_BATTERY: u8 = 0x0D;

const CHARGING_STATE_CHARGING: u8 = 0x01;
const CHARGING_STATE_FULL: u8 = 0x02;

const ENDPOINT_PATTERNS: &[&str] = &["hyperx cloud iii wireless", "cloud iii wireless"];

pub struct Cloud3WirelessProvider;

impl Cloud3WirelessProvider {
    fn build_get_frame(opcode: u8, out_len: usize) -> Vec<u8> {
        let len = out_len.max(MIN_FRAME_LEN);
        let mut frame = vec![0u8; len];
        frame[0] = REPORT_ID;
        frame[1] = opcode;
        frame[2] = 0x00;
        frame
    }
}

impl WirelessHeadsetProvider for Cloud3WirelessProvider {
    fn id(&self) -> &'static str {
        "hyperx-cloud3-wireless"
    }

    fn model_name(&self) -> &'static str {
        "HyperX Cloud III Wireless"
    }

    fn match_criteria(&self) -> HidMatchCriteria {
        HidMatchCriteria {
            vendor_id: VENDOR_ID,
            product_ids: PRODUCT_IDS,
            usage_page: TARGET_USAGE_PAGE,
            usage: TARGET_USAGE,
            min_input_len: MIN_FRAME_LEN,
            min_output_len: MIN_FRAME_LEN,
            exact_input_len: None,
            exact_output_len: None,
            exact_feature_len: None,
            transport: HidTransportKind::Interrupt,
        }
    }

    fn endpoint_name_patterns(&self) -> &'static [&'static str] {
        ENDPOINT_PATTERNS
    }

    fn build_link_query(&self, out_len: usize) -> Vec<u8> {
        Self::build_get_frame(CMD_GET_WIRELESS_STATUS, out_len)
    }

    fn parse_link_reply(&self, report: &[u8]) -> Option<Option<bool>> {
        if report.len() < 3 || report[0] != REPORT_ID || report[1] != CMD_GET_WIRELESS_STATUS {
            return None;
        }
        Some(Some(report[2] == 0x01))
    }

    fn build_battery_query(&self, out_len: usize) -> Option<Vec<u8>> {
        Some(Self::build_get_frame(CMD_GET_BATTERY, out_len))
    }

    fn parse_battery_reply(&self, report: &[u8]) -> Option<Option<u8>> {
        if report.len() < 5 || report[0] != REPORT_ID || report[1] != CMD_GET_BATTERY {
            return None;
        }
        if (report[2] == 0x00 && report[3] == 0x00) || report[4] > 100 {
            return Some(None);
        }
        Some(Some(report[4]))
    }

    fn build_charging_query(&self, out_len: usize) -> Option<Vec<u8>> {
        Some(Self::build_get_frame(CMD_GET_CHARGING, out_len))
    }

    fn parse_charging_reply(&self, report: &[u8]) -> Option<Option<bool>> {
        if report.len() < 3 || report[0] != REPORT_ID || report[1] != CMD_GET_CHARGING {
            return None;
        }
        if report[2] > CHARGING_STATE_FULL {
            return Some(None);
        }
        Some(Some(report[2] == CHARGING_STATE_CHARGING))
    }

    fn parse_notification(&self, report: &[u8]) -> Option<WirelessEvent> {
        if report.len() < 3 || report[0] != REPORT_ID {
            return None;
        }

        match report[1] {
            EVENT_WIRELESS_STATUS => Some(WirelessEvent::LinkChanged(report[2] == 0x01)),
            EVENT_BATTERY
                if report.len() >= 5
                    && (report[2] != 0x00 || report[3] != 0x00)
                    && report[4] <= 100 =>
            {
                Some(WirelessEvent::BatteryChanged(report[4]))
            }
            EVENT_CHARGING if report[2] <= CHARGING_STATE_FULL => Some(
                WirelessEvent::ChargingChanged(report[2] == CHARGING_STATE_CHARGING),
            ),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_expected_get_frames() {
        let p = Cloud3WirelessProvider;
        let link = p.build_link_query(62);
        assert_eq!(link.len(), 62);
        assert_eq!(&link[..3], &[0x66, 0x82, 0x00]);

        let bat = p.build_battery_query(62).unwrap();
        assert_eq!(&bat[..3], &[0x66, 0x89, 0x00]);

        let chg = p.build_charging_query(3).unwrap();
        assert_eq!(chg.len(), MIN_FRAME_LEN);
        assert_eq!(&chg[..3], &[0x66, 0x8A, 0x00]);
    }

    #[test]
    fn parses_link_battery_and_charging_replies() {
        let p = Cloud3WirelessProvider;

        assert_eq!(p.parse_link_reply(&[0x66, 0x82, 0x01]), Some(Some(true)));
        assert_eq!(p.parse_link_reply(&[0x66, 0x82, 0x00]), Some(Some(false)));
        assert_eq!(p.parse_link_reply(&[0x66, 0x89, 0x01]), None);

        assert_eq!(
            p.parse_battery_reply(&[0x66, 0x89, 0x01, 0x00, 78]),
            Some(Some(78))
        );
        // Zero state1 & state2 indicates standby / invalid reading.
        assert_eq!(
            p.parse_battery_reply(&[0x66, 0x89, 0x00, 0x00, 78]),
            Some(None)
        );
        assert_eq!(
            p.parse_battery_reply(&[0x66, 0x89, 0x01, 0x00, 101]),
            Some(None)
        );

        assert_eq!(
            p.parse_charging_reply(&[0x66, 0x8A, 0x01]),
            Some(Some(true))
        );
        assert_eq!(
            p.parse_charging_reply(&[0x66, 0x8A, 0x02]),
            Some(Some(false))
        );
        assert_eq!(p.parse_charging_reply(&[0x66, 0x8A, 0x05]), Some(None));
    }

    #[test]
    fn parses_unsolicited_events() {
        let p = Cloud3WirelessProvider;

        assert_eq!(
            p.parse_notification(&[0x66, 0x0B, 0x01]),
            Some(WirelessEvent::LinkChanged(true))
        );
        assert_eq!(
            p.parse_notification(&[0x66, 0x0B, 0x00]),
            Some(WirelessEvent::LinkChanged(false))
        );
        assert_eq!(
            p.parse_notification(&[0x66, 0x0D, 0x00, 0x01, 64]),
            Some(WirelessEvent::BatteryChanged(64))
        );
        assert_eq!(p.parse_notification(&[0x66, 0x0D, 0x00, 0x00, 64]), None);
        assert_eq!(
            p.parse_notification(&[0x66, 0x0C, 0x01]),
            Some(WirelessEvent::ChargingChanged(true))
        );
        assert_eq!(p.parse_notification(&[0x66, 0x0C, 0x09]), None);
    }
}
