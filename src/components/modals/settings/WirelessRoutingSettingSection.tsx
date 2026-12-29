import React, { useEffect, useState } from "react";
import { toast } from "sonner";
import { AudioDevice, WirelessRoutingConfig } from "../../../types/audio";
import { getWirelessConfig, saveWirelessConfig } from "../../../services/audioApi";
import { ToggleSwitch } from "../../ui/ToggleSwitch";

interface WirelessRoutingSettingSectionProps {
  outputDevices: AudioDevice[];
}

export const WirelessRoutingSettingSection: React.FC<WirelessRoutingSettingSectionProps> = ({
  outputDevices,
}) => {
  const [config, setConfig] = useState<WirelessRoutingConfig>({
    autoRerouteOnPowerOff: true,
    autoRestoreOnPowerOn: true,
    preferredFallbackDeviceId: null,
  });

  useEffect(() => {
    getWirelessConfig()
      .then((loaded) => setConfig(loaded))
      .catch(() => {});
  }, []);

  const updateConfig = async (next: WirelessRoutingConfig) => {
    setConfig(next);
    try {
      await saveWirelessConfig(next);
    } catch (err) {
      toast.error(`Failed to save wireless settings: ${String(err)}`);
    }
  };

  const activeOutputs = outputDevices.filter(
    (d) => d.deviceType === "render" && d.state === "Active"
  );

  return (
    <div className="wireless-settings-group">
      <div className="settings-row">
        <div>
          <div className="settings-row-title">Auto-reroute on Headset Power Off</div>
          <div className="settings-row-sub">
            Switch default output and routed apps when a wireless or Bluetooth headset powers off
          </div>
        </div>
        <ToggleSwitch
          checked={config.autoRerouteOnPowerOff}
          onChange={(checked) =>
            updateConfig({ ...config, autoRerouteOnPowerOff: checked })
          }
          ariaLabel="Auto-reroute on headset power off"
        />
      </div>

      <div className="settings-row">
        <div>
          <div className="settings-row-title">Auto-restore on Headset Power On</div>
          <div className="settings-row-sub">
            Restore previous routing when the headset turns back on
          </div>
        </div>
        <ToggleSwitch
          checked={config.autoRestoreOnPowerOn}
          onChange={(checked) =>
            updateConfig({ ...config, autoRestoreOnPowerOn: checked })
          }
          ariaLabel="Auto-restore on headset power on"
        />
      </div>

      <div className="settings-row">
        <div>
          <div className="settings-row-title">Preferred Fallback Output</div>
          <div className="settings-row-sub">
            Device to switch to when a wireless or Bluetooth headset turns off
          </div>
        </div>
        <select
          className="wireless-fallback-select"
          value={config.preferredFallbackDeviceId ?? ""}
          onChange={(e) =>
            updateConfig({
              ...config,
              preferredFallbackDeviceId: e.target.value || null,
            })
          }
          aria-label="Preferred fallback output device"
        >
          <option value="">Auto (next active output)</option>
          {activeOutputs.map((d) => (
            <option key={d.id} value={d.id}>
              {d.name}
            </option>
          ))}
        </select>
      </div>
    </div>
  );
};
