import React, { useState } from "react";
import { AudioDevice } from "../../../types/audio";
import { WirelessRoutingModal } from "../WirelessRoutingModal";

interface WirelessRoutingSettingSectionProps {
  outputDevices: AudioDevice[];
  onOpen?: () => void;
}

export const WirelessRoutingSettingSection: React.FC<
  WirelessRoutingSettingSectionProps
> = ({ outputDevices, onOpen }) => {
  const [showModal, setShowModal] = useState(false);

  const handleOpen = () => {
    if (onOpen) onOpen();
    else setShowModal(true);
  };

  return (
    <>
      <div
        className="settings-row"
        style={{ marginTop: 12, cursor: "pointer" }}
        onClick={handleOpen}
        role="button"
        tabIndex={0}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            handleOpen();
          }
        }}
      >
        <div>
          <div className="settings-row-title">Wireless &amp; Bluetooth Routing</div>
          <div className="settings-row-sub">
            Configure headset power-off rerouting and fallback output
          </div>
        </div>
        <span
          className="material-symbols-outlined"
          style={{
            color: "var(--text-muted, var(--text))",
            fontSize: 20,
          }}
        >
          open_in_new
        </span>
      </div>

      {showModal && (
        <WirelessRoutingModal
          outputDevices={outputDevices}
          onClose={() => setShowModal(false)}
        />
      )}
    </>
  );
};
