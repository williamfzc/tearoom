// Theme and appearance controls for Workspace Settings.
// Persists preset and appearance selections to `$TEAROOM_HOME/theme.toml`.
import { useState } from "react";
import {
  saveThemeConfig,
  THEMES,
  useThemeConfig,
  type Appearance,
  type ThemeName,
} from "../../state/appearance";

export function ThemeSettings() {
  const config = useThemeConfig();
  const [feedback, setFeedback] = useState("");
  const [saveError, setSaveError] = useState("");

  async function update(patch: { appearance?: Appearance; theme?: ThemeName }) {
    setSaveError("");
    setFeedback("");
    const result = await saveThemeConfig(patch);
    if (!result.ok) {
      setSaveError(result.error || "Could not save theme.toml.");
    }
  }

  return (
    <>
      <label className="settings-row">
        <span className="settings-label">Appearance</span>
        <select
          className="text-input"
          name="appearance"
          value={config.appearance}
          onChange={(event) => {
            const value = event.currentTarget.value as Appearance;
            void update({ appearance: value });
          }}
        >
          <option value="system">System</option>
          <option value="light">Light</option>
          <option value="dark">Dark</option>
        </select>
      </label>
      <label className="settings-row">
        <span className="settings-label">Theme</span>
        <select
          className="text-input"
          name="theme"
          value={config.theme}
          onChange={(event) => {
            const value = event.currentTarget.value as ThemeName;
            void update({ theme: value });
          }}
        >
          {THEMES.map((item) => (
            <option key={item.id} value={item.id}>{item.label}</option>
          ))}
        </select>
      </label>
      <p className="helper-text settings-feedback" role="status">
        {feedback || "Saved in theme.toml; optional [dark] and [light] overrides apply on top."}
      </p>
      {(saveError || config.error) && (
        <p className="error settings-feedback" role="alert">{saveError || config.error}</p>
      )}
    </>
  );
}
