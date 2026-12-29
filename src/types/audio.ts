export type DeviceType = "render" | "capture";
export type DeviceState = "Active" | "Disabled" | "NotPresent" | "Unplugged";
export type PowerState = "On" | "Off" | "Unknown";

export interface AudioDevice {
  id: string;
  name: string;
  isDefault: boolean;
  deviceType: DeviceType;
  state: DeviceState;
  icon?: string;
  volume?: number; // 0.0 to 1.0 (device master volume)
  isMuted?: boolean;
  batteryLevel?: number; // 0 to 100, if device runs on battery
  isCharging?: boolean;
  powerState?: PowerState; // "On" | "Off" | "Unknown" for tracked wireless headsets
  isWirelessDongle?: boolean;
  connectionType?: string; // "2.4 GHz Wireless" | "Bluetooth" | "USB" | "HDMI / DP" | "3.5mm / Analog" | "Virtual"
}

export interface WirelessRoutingConfig {
  autoRerouteOnPowerOff: boolean;
  autoRestoreOnPowerOn: boolean;
  preferredFallbackDeviceId: string | null;
}

export interface WirelessRoutingEvent {
  kind: "auto-rerouted" | "auto-restored" | "suggestion" | "powered-on" | "powered-off";
  message: string;
  headsetDeviceId?: string | null;
  headsetName: string;
  fallbackDeviceId?: string | null;
  fallbackDeviceName?: string | null;
  wasDefault: boolean;
  reroutedCount: number;
}

export interface AppSession {
  pid: number;
  appName: string;
  processName: string;
  icon?: string;
  volume: number; // 0.0 to 1.0
  isMuted: boolean;
  currentDeviceId?: string;
  state: "Active" | "Inactive" | "Expired";
}
