export function getConnectionIcon(connectionType?: string): string {
  switch (connectionType) {
    case "2.4 GHz Wireless":
      return "wifi_tethering";
    case "Bluetooth":
      return "bluetooth";
    case "USB":
      return "usb";
    case "HDMI / DP":
      return "settings_input_hdmi";
    case "3.5mm / Analog":
      return "cable";
    case "Virtual":
      return "graphic_eq";
    default:
      return "sensors";
  }
}
