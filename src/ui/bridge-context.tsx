import { createContext, useContext, type ReactNode } from "react";
import { realBridge, type TauriBridge } from "./tauri-bridge";

const BridgeContext = createContext<TauriBridge>(realBridge);

/** Provide a different bridge (tests). Defaults to the real Tauri bridge. */
export function BridgeProvider({ bridge, children }: { bridge: TauriBridge; children: ReactNode }) {
  return <BridgeContext.Provider value={bridge}>{children}</BridgeContext.Provider>;
}

export const useBridge = () => useContext(BridgeContext);
