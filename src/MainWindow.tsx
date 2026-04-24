import { useEffect, useState } from "react";

import { HomeView } from "./components/HomeView";
import { SettingsPanel } from "./components/SettingsPanel";
import { settingsStore, useSettings } from "./lib/store";

/**
 * Dashboard window — stays in the taskbar so the user can toggle
 * scanning and install / verify the addon without having to find the
 * transparent overlay. Settings live behind the ⚙ in the top bar so the
 * idle window stays compact.
 */
export default function MainWindow() {
  const settings = useSettings();
  const [showSettings, setShowSettings] = useState(false);

  useEffect(() => {
    settingsStore.init();
  }, []);

  return (
    <div className="fixed inset-0 bg-wcl-bg font-ui text-white
                    flex flex-col overflow-hidden">
      <header className="flex items-center justify-between px-4 py-2
                         border-b border-wcl-border flex-none">
        <div className="text-q-gold font-bold text-[14px]">Controls</div>
        <button
          type="button"
          onClick={() => setShowSettings((v) => !v)}
          title="Settings"
          className={`text-[20px] font-bold cursor-pointer px-2
                      hover:text-q-gold transition-colors
                      ${showSettings ? "text-q-gold" : "text-white"}`}
        >
          ⚙
        </button>
      </header>
      <div className="flex-1 overflow-y-auto wcl-scroll">
        {showSettings ? (
          <SettingsPanel settings={settings} />
        ) : (
          <HomeView />
        )}
      </div>
    </div>
  );
}
