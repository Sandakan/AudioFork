//! HID protocol provider for HyperX Cloud III S Wireless.
//!
//! Protocol verified against `omarafifi-1/Ungenuity` (`Cloud3SWirelessPacketBuilder.cs`):
//! - VID `0x03F0`, PID `0x06BE` (Rev 1) / `0x02CC` (Rev 2)
//! - Usage Page `0x01C0`, Usage `0x0001`
//! - Interrupt Output/Input Report `0x0C` (commands) and `0x0D` (unsolicited notifications)

use crate::wireless::provider::{
    HidMatchCriteria, HidTransportKind, WirelessEvent, WirelessHeadsetProvider,
};

pub const VENDOR_ID: u16 = 0x03F0;
pub const PRODUCT_ID_REV1: u16 = 0x06BE;
pub const PRODUCT_ID_REV2: u16 = 0x02CC;
pub const PRODUCT_IDS: &[u16] = &[PRODUCT_ID_REV1, PRODUCT_ID_REV2];

pub const TARGET_USAGE_PAGE: u16 = 0x01C0;
pub const TARGET_USAGE: u16 = 0x0001;
pub const MIN_FRAME_LEN: usize = 10;
pub const DEFAULT_REPORT_LEN: usize = 64;

const COMMAND_REPORT_ID: u8 = 0x0C;
const NOTIFICATION_REPORT_ID: u8 = 0x0D;
const HEADER_BYTE_1: u8 = 0x02;
const HEADER_BYTE_2: u8 = 0x03;
const RW_GET: u8 = 0x01;
const NO_VALUE_SENTINEL: u8 = 0xFF;

const CMD_GET_LINK: u8 = 0x02;
const CMD_GET_BATTERY: u8 = 0x06;
const CMD_GET_CHARGING: u8 = 0x48;

const LINK_CONNECTED_VALUE: u8 = 0x02;
const CHARGING_STATE_CHARGING: u8 = 0x01;
const CHARGING_STATE_FULL: u8 = 0x02;

const NOTIFY_TYPE_BATTERY: u8 = 1;
const NOTIFY_TYPE_CHARGING: u8 = 10;
const NOTIFY_TYPE_HEADSET_LINK: u8 = 12;

const ENDPOINT_PATTERNS: &[&str] = &["hyperx cloud iii s", "cloud iii s"];

pub struct Cloud3SWirelessProvider;

impl Cloud3SWirelessProvider {
    fn build_get_frame(opcode: u8, out_len: usize) -> Vec<u8> {
        let len = out_len.max(MIN_FRAME_LEN);
        let mut frame = vec![0u8; len];
        frame[0] = COMMAND_REPORT_ID;
        frame[1] = HEADER_BYTE_1;
        frame[2] = HEADER_BYTE_2;
        frame[3] = RW_GET;
        frame[4] = 0x00;
        frame[5] = opcode;
        frame
    }

    fn is_get_reply(report: &[u8], expected_opcode: u8) -> bool {
        report.len() >= 7
            && report[0] == COMMAND_REPORT_ID
            && report[1] == HEADER_BYTE_1
            && report[2] == HEADER_BYTE_2
            && report[3] == RW_GET
            && report[5] == expected_opcode
    }
}

impl WirelessHeadsetProvider for Cloud3SWirelessProvider {
    fn id(&self) -> &'static str {
        "hyperx-cloud3s-wireless"
    }

    fn model_name(&self) -> &'static str {
        "HyperX Cloud III S Wireless"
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
        Self::build_get_frame(CMD_GET_LINK, out_len)
    }

    fn parse_link_reply(&self, report: &[u8]) -> Option<Option<bool>> {
        if !Self::is_get_reply(report, CMD_GET_LINK) {
            return None;
        }
        let val = report[6];
        if val == NO_VALUE_SENTINEL {
            return Some(None);
        }
        Some(Some(val == LINK_CONNECTED_VALUE))
    }

    fn build_battery_query(&self, out_len: usize) -> Option<Vec<u8>> {
        Some(Self::build_get_frame(CMD_GET_BATTERY, out_len))
    }

    fn parse_battery_reply(&self, report: &[u8]) -> Option<Option<u8>> {
        if !Self::is_get_reply(report, CMD_GET_BATTERY) {
            return None;
        }
        let val = report[6];
        if val > 100 {
            return Some(None);
        }
        Some(Some(val))
    }

    fn build_charging_query(&self, out_len: usize) -> Option<Vec<u8>> {
        Some(Self::build_get_frame(CMD_GET_CHARGING, out_len))
    }

    fn parse_charging_reply(&self, report: &[u8]) -> Option<Option<bool>> {
        if !Self::is_get_reply(report, CMD_GET_CHARGING) {
            return None;
        }
        let val = report[6];
        if val == NO_VALUE_SENTINEL || val > CHARGING_STATE_FULL {
            return Some(None);
        }
        Some(Some(val == CHARGING_STATE_CHARGING))
    }

    fn parse_notification(&self, report: &[u8]) -> Option<WirelessEvent> {
        if report.len() < 6
            || report[0] != NOTIFICATION_REPORT_ID
            || report[1] != HEADER_BYTE_1
            || report[2] != HEADER_BYTE_2
        {
            return None;
        }

        let notify_type = report[4];
        let value = report[5];

        match notify_type {
            NOTIFY_TYPE_BATTERY if value <= 100 => Some(WirelessEvent::BatteryChanged(value)),
            NOTIFY_TYPE_CHARGING if value <= CHARGING_STATE_FULL => {
                Some(WirelessEvent::ChargingChanged(value == CHARGING_STATE_CHARGING))
            }
            NOTIFY_TYPE_HEADSET_LINK if value != NO_VALUE_SENTINEL => {
                Some(WirelessEvent::LinkChanged(value == 0x01))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_expected_get_frames() {
        let p = Cloud3SWirelessProvider;

        let link = p.build_link_query(64);
        assert_eq!(link.len(), 64);
        assert_eq!(&link[..6], &[0x0C, 0x02, 0x03, 0x01, 0x00, 0x02]);
        assert!(link[6..].iter().all(|&b| b == 0));

        let bat = p.build_battery_query(12).unwrap();
        assert_eq!(bat.len(), 12);
        assert_eq!(&bat[..6], &[0x0C, 0x02, 0x03, 0x01, 0x00, 0x06]);

        let chg = p.build_charging_query(4).unwrap();
        assert_eq!(chg.len(), MIN_FRAME_LEN);
        assert_eq!(&chg[..6], &[0x0C, 0x02, 0x03, 0x01, 0x00, 0x48]);
    }

    #[test]
    fn parses_link_replies_and_standby_sentinel() {
        let p = Cloud3SWirelessProvider;

        assert_eq!(
            p.parse_link_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x02, 0x02]),
            Some(Some(true))
        );
        assert_eq!(
            p.parse_link_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x02, 0x00]),
            Some(Some(false))
        );
        assert_eq!(
            p.parse_link_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x02, 0xFF]),
            Some(None)
        );
        // Different opcode must not match.
        assert_eq!(
            p.parse_link_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x06, 0x02]),
            None
        );
        // Short frame must not match.
        assert_eq!(p.parse_link_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00]), None);
    }

    #[test]
    fn parses_battery_replies() {
        let p = Cloud3SWirelessProvider;

        assert_eq!(
            p.parse_battery_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x06, 84]),
            Some(Some(84))
        );
        assert_eq!(
            p.parse_battery_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x06, 100]),
            Some(Some(100))
        );
        assert_eq!(
            p.parse_battery_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x06, 0xFF]),
            Some(None)
        );
        assert_eq!(
            p.parse_battery_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x06, 101]),
            Some(None)
        );
    }

    #[test]
    fn parses_charging_replies() {
        let p = Cloud3SWirelessProvider;

        assert_eq!(
            p.parse_charging_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x48, 0x00]),
            Some(Some(false))
        );
        assert_eq!(
            p.parse_charging_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x48, 0x01]),
            Some(Some(true))
        );
        assert_eq!(
            p.parse_charging_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x48, 0x02]),
            Some(Some(false))
        );
        assert_eq!(
            p.parse_charging_reply(&[0x0C, 0x02, 0x03, 0x01, 0x00, 0x48, 0xFF]),
            Some(None)
        );
    }

    #[test]
    fn parses_unsolicited_notifications() {
        let p = Cloud3SWirelessProvider;

        assert_eq!(
            p.parse_notification(&[0x0D, 0x02, 0x03, 0x00, 12, 0x01]),
            Some(WirelessEvent::LinkChanged(true))
        );
        assert_eq!(
            p.parse_notification(&[0x0D, 0x02, 0x03, 0x00, 12, 0x00]),
            Some(WirelessEvent::LinkChanged(false))
        );
        assert_eq!(
            p.parse_notification(&[0x0D, 0x02, 0x03, 0x00, 12, 0xFF]),
            None
        );
        assert_eq!(
            p.parse_notification(&[0x0D, 0x02, 0x03, 0x00, 1, 72]),
            Some(WirelessEvent::BatteryChanged(72))
        );
        assert_eq!(
            p.parse_notification(&[0x0D, 0x02, 0x03, 0x00, 1, 101]),
            None
        );
        assert_eq!(
            p.parse_notification(&[0x0D, 0x02, 0x03, 0x00, 10, 1]),
            Some(WirelessEvent::ChargingChanged(true))
        );
        assert_eq!(
            p.parse_notification(&[0x0D, 0x02, 0x03, 0x00, 10, 2]),
            Some(WirelessEvent::ChargingChanged(false))
        );
        // Malformed / unrelated reports
        assert_eq!(
            p.parse_notification(&[0x0C, 0x02, 0x03, 0x00, 12, 0x01]),
            None
        );
        assert_eq!(p.parse_notification(&[0x0D, 0x02, 0x03]), None);
    }
}
