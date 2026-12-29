import React, { useEffect, useState } from "react";
import { toast } from "sonner";
import { AudioDevice, WirelessRoutingConfig } from "../../../types/audio";
import { getWirelessConfig, saveWirelessConfig } from "../../../services/audioApi";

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

  const activeOutputs = outputDevices.filter((d) => d.deviceType === "render" && d.state === "Active");

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 10, paddingTop: 4 }}>
      <div className="settings-row">
        <div>
          <div className="settings-row-title">Auto-reroute on Headset Power Off</div>
          <div className="settings-row-sub">
            Switch default output and routed apps when a 2.4 GHz headset powers off
          </div>
        </div>
        <input
          type="checkbox"
          checked={config.autoRerouteOnPowerOff}
          onChange={(e) =>
            updateConfig({ ...config, autoRerouteOnPowerOff: e.target.checked })
          }
          aria-label="Auto-reroute on headset power off"
          style={{ width: 16, height: 16, cursor: "pointer", accentColor: "var(--primary)" }}
        />
      </div>

      <div className="settings-row">
        <div>
          <div className="settings-row-title">Auto-restore on Headset Power On</div>
          <div className="settings-row-sub">
            Restore previous routing when the headset turns back on
          </div>
        </div>
        <input
          type="checkbox"
          checked={config.autoRestoreOnPowerOn}
          onChange={(e) =>
            updateConfig({ ...config, autoRestoreOnPowerOn: e.target.checked })
          }
          aria-label="Auto-restore on headset power on"
          style={{ width: 16, height: 16, cursor: "pointer", accentColor: "var(--primary)" }}
        />
      </div>

      <div className="settings-row">
        <div>
          <div className="settings-row-title">Preferred Fallback Output</div>
          <div className="settings-row-sub">
            Device to switch to when a wireless headset turns off
          </div>
        </div>
        <select
          value={config.preferredFallbackDeviceId ?? ""}
          onChange={(e) =>
            updateConfig({
              ...config,
              preferredFallbackDeviceId: e.target.value || null,
            })
          }
          aria-label="Preferred fallback output device"
          style={{
            maxWidth: 190,
            padding: "5px 8px",
            borderRadius: "var(--radius-sm)",
            border: "1px solid var(--outline)",
            background: "var(--surface)",
            color: "var(--text)",
            fontSize: 12,
          }}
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
