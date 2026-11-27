import { createSignal, onMount, type Component } from "solid-js";
import { BrandMark } from "./components/BrandMark";
import { GlidingSegmented } from "./components/GlidingSegmented";
import { ScrollMaskArea } from "./components/ScrollMaskArea";
import { getConfig, saveConfig } from "./lib/ipc";
import { createDefaultConfig, type AppConfig, type ThemeMode } from "./lib/types";

export const App: Component = () => {
  const [config, setConfig] = createSignal<AppConfig>(createDefaultConfig());
  const [statusMessage, setStatusMessage] = createSignal<string>("Ready");

  const applyDocumentTheme = (theme: ThemeMode): void => {
    document.documentElement.setAttribute("data-theme", theme);
  };

  onMount(() => {
    applyDocumentTheme(config().theme);
    void getConfig()
      .then((loaded) => {
        setConfig(loaded);
        applyDocumentTheme(loaded.theme);
      })
      .catch((err: unknown) => {
        console.error("Failed to load Glossa config:", err);
        setStatusMessage("Using default preferences");
      });
  });

  const handleThemeChange = (nextTheme: ThemeMode): void => {
    const nextConfig: AppConfig = {
      ...config(),
      theme: nextTheme,
    };
    setConfig(nextConfig);
    applyDocumentTheme(nextTheme);
    setStatusMessage(nextTheme === "dark" ? "Smoked Glass active" : "Daylight Glass active");
    void saveConfig(nextConfig).catch((err: unknown) => {
      console.error("Failed to save theme preference:", err);
      setStatusMessage("Could not persist theme");
    });
  };

  return (
    <div
      data-theme={config().theme}
      class="raycast-shell min-h-screen flex items-center justify-center p-2"
    >
      <div class="raycast-window max-w-[720px] flex flex-col">
        <header
          class="flex items-center justify-between px-5 py-3 border-b"
          style={{ "border-color": "var(--divider)" }}
        >
          <div class="flex items-center gap-2.5 min-w-0">
            <BrandMark size={22} withTile title="Glossa" />
            <h1
              class="text-[13.5px] font-semibold tracking-[-0.005em] truncate"
              style={{ color: "var(--text-primary)" }}
            >
              Glossa
            </h1>
            <span class="text-xs truncate" style={{ color: "var(--text-muted)" }}>
              Foundation Shell
            </span>
          </div>

          <GlidingSegmented<ThemeMode>
            id="shell-theme-toggle"
            ariaLabel="Appearance theme"
            value={config().theme}
            onChange={handleThemeChange}
            options={[
              { value: "dark", label: "Dark" },
              { value: "light", label: "Light" },
            ]}
          />
        </header>

        <main class="p-4">
          <div class="raycast-split-pane p-4">
            <ScrollMaskArea
              role="region"
              tabIndex={0}
              ariaLabel="Registered workspace shortcuts"
              class="max-h-[196px] space-y-2"
            >
              <div class="flex items-center justify-between py-1.5">
                <span class="text-[13.5px] font-medium" style={{ color: "var(--text-primary)" }}>
                  Translate Selection
                </span>
                <span class="raycast-keycap">{config().shortcuts.translateSelection}</span>
              </div>
              <div class="flex items-center justify-between py-1.5">
                <span class="text-[13.5px] font-medium" style={{ color: "var(--text-primary)" }}>
                  Open Wordbook
                </span>
                <span class="raycast-keycap">{config().shortcuts.openWordbook}</span>
              </div>
              <div class="flex items-center justify-between py-1.5">
                <span class="text-[13.5px] font-medium" style={{ color: "var(--text-primary)" }}>
                  Snap OCR
                </span>
                <span class="raycast-keycap">{config().shortcuts.snapOcr}</span>
              </div>
            </ScrollMaskArea>
          </div>
        </main>

        <footer
          class="flex items-center justify-between px-5 py-3 border-t text-xs"
          style={{
            "border-color": "var(--divider)",
            color: "var(--text-muted)",
          }}
        >
          <span role="status" aria-live="polite">
            {statusMessage()}
          </span>
          <span>
            Edge Dock: {config().edgeDock.side === "right" ? "Right" : "Left"}
          </span>
        </footer>
      </div>
    </div>
  );
};

export default App;
