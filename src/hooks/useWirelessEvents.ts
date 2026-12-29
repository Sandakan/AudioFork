import { useEffect } from "react";
import { listen } from "@tauri-apps/api/event";
import { toast } from "sonner";
import { WirelessRoutingEvent } from "../types/audio";
import { switchRoutedAppsToDevice } from "../services/audioApi";

export function useWirelessEvents(onRefresh?: () => void) {
  useEffect(() => {
    let unlistenState: (() => void) | undefined;
    let unlistenRouting: (() => void) | undefined;

    listen("wireless-state-changed", () => {
      onRefresh?.();
    }).then((fn) => {
      unlistenState = fn;
    });

    listen<WirelessRoutingEvent>("wireless-routing-event", (event) => {
      const payload = event.payload;
      onRefresh?.();

      if (payload.kind === "suggestion" && payload.headsetDeviceId && payload.fallbackDeviceId) {
        const fromId = payload.headsetDeviceId;
        const toId = payload.fallbackDeviceId;
        const switchDefault = payload.wasDefault;
        const fallbackLabel = payload.fallbackDeviceName || "fallback device";

        toast.warning(payload.message, {
          duration: 8000,
          action: {
            label: `Switch to ${fallbackLabel}`,
            onClick: () => {
              switchRoutedAppsToDevice(fromId, toId, switchDefault)
                .then(() => {
                  toast.success(`Switched audio to ${fallbackLabel}`);
                  onRefresh?.();
                })
                .catch((err) => {
                  toast.error(`Failed to switch audio: ${String(err)}`);
                });
            },
          },
        });
        return;
      }

      if (payload.kind === "auto-rerouted") {
        toast.info(payload.message, { duration: 4000 });
      } else if (payload.kind === "auto-restored") {
        toast.success(payload.message, { duration: 3500 });
      } else if (payload.kind === "powered-on") {
        toast.success(payload.message, { duration: 2500 });
      } else if (payload.kind === "powered-off") {
        toast.warning(payload.message, { duration: 3500 });
      }
    }).then((fn) => {
      unlistenRouting = fn;
    });

    return () => {
      unlistenState?.();
      unlistenRouting?.();
    };
  }, [onRefresh]);
}
